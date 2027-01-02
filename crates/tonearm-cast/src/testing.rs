//! Loopback AVTransport renderer used by native relay and shared-session tests.
pub use super::chromecast::fixture::television;
use super::{Device, Protocol};
use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use roxmltree::Document;
use std::sync::{Arc, Mutex, PoisonError};

#[derive(Debug, PartialEq)]
enum Reject {
    Video,
    Metadata,
}

#[derive(Debug, Default)]
struct Playback {
    uri: String,
    state: String,
    time: String,
    loads: u32,
    metadata: String,
    next: String,
    sinks: String,
    zone: String,
    volume: u8,
    group_volume: u8,
    muted: bool,
    group_muted: bool,
    reject: Option<Reject>,
    unreachable: bool,
}

#[derive(Debug, Clone)]
pub struct Renderer {
    pub device: Device,
    inner: Arc<Mutex<Playback>>,
}
impl Renderer {
    /// Start a simulated receiver on a fresh loopback port.
    /// # Panics
    /// Panics if the test cannot bind a local socket.
    pub async fn start() -> Self {
        Self::configured("", "", "").await
    }

    pub async fn with_formats(sinks: &str) -> Self {
        Self::configured(sinks, "", "").await
    }

    pub async fn sonos(uid: &str, topology: &str) -> Self {
        Self::configured("http-get:*:audio/flac:*", uid, topology).await
    }

    async fn configured(sinks: &str, uid: &str, topology: &str) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let id = if uid.is_empty() {
            "tonearm-test".to_string()
        } else {
            format!("{uid}_MR")
        };
        let device = Device {
            id: format!("upnp:uuid:{id}"),
            name: "Test speaker".into(),
            protocol: Protocol::Upnp,
            audio_only: false,
            address: format!("http://{addr}/device.xml"),
        };
        let renderer = Self {
            device,
            inner: Arc::new(Mutex::new(Playback {
                state: "STOPPED".into(),
                sinks: sinks.into(),
                zone: topology.into(),
                volume: 37,
                group_volume: 45,
                ..Playback::default()
            })),
        };
        let service = |name| {
            format!(
                "<service><serviceType>urn:schemas-upnp-org:service:{name}:1</serviceType><controlURL>/transport</controlURL><SCPDURL>/service.xml</SCPDURL></service>"
            )
        };
        let mut services = service("AVTransport") + &service("RenderingControl");
        if !sinks.is_empty() {
            services += &service("ConnectionManager");
        }
        if !uid.is_empty() {
            services += &service("GroupRenderingControl");
        }
        let mut device = format!(
            "<device><friendlyName>Test speaker</friendlyName><UDN>uuid:{id}</UDN><serviceList>{services}</serviceList></device>"
        );
        if !uid.is_empty() {
            let zone = service("ZoneGroupTopology");
            device = format!(
                "<device><UDN>uuid:{uid}</UDN><modelName>SYMFONISK</modelName><serviceList>{zone}</serviceList><deviceList>{device}</deviceList></device>"
            );
        }
        let description = format!("<root>{device}</root>");
        let next = if sinks.is_empty() {
            "<scpd/>"
        } else {
            "<scpd><actionList><action><name>SetNextAVTransportURI</name></action></actionList></scpd>"
        };
        let app = Router::new()
            .route("/device.xml", get(move || async move { description }))
            .route("/service.xml", get(move || async move { next }))
            .route("/transport", post(soap))
            .with_state(renderer.clone());
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        renderer
    }
    fn state(&self) -> std::sync::MutexGuard<'_, Playback> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
    pub fn next_url(&self) -> String {
        self.state().next.clone()
    }
    pub fn metadata(&self) -> String {
        self.state().metadata.clone()
    }
    pub fn advance(&self) {
        let mut state = self.state();
        state.uri = std::mem::take(&mut state.next);
        state.time = "0:00:00".into();
    }
    pub fn reject_video(&self) {
        self.state().reject = Some(Reject::Video);
    }
    pub fn reject_metadata(&self) {
        self.state().reject = Some(Reject::Metadata);
    }
    pub fn set_topology(&self, zone: &str) {
        self.state().zone = zone.into();
    }
    pub fn url(&self) -> String {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .uri
            .clone()
    }
    pub fn loads(&self) -> u32 {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .loads
    }
    /// Sets the transport state reported by `GetTransportInfo`.
    pub fn set_state(&self, state: &str) {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .state = state.into();
    }
    pub fn finish(&self) {
        let mut s = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        s.state = "STOPPED".into();
        s.time = "12:00:00".into();
    }
}

fn fault(code: u16) -> Response {
    let body = format!("<Fault><errorCode>{code}</errorCode></Fault>");
    (StatusCode::INTERNAL_SERVER_ERROR, body).into_response()
}

async fn soap(State(r): State<Renderer>, headers: HeaderMap, body: String) -> Response {
    let Some(action) = headers
        .get("soapaction")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim_matches('"').split('#').nth(1))
    else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Ok(doc) = Document::parse(&body) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let value = |name: &str| {
        doc.descendants()
            .find(|n| n.tag_name().name() == name)
            .and_then(|n| n.text())
            .unwrap_or_default()
    };
    let mut s = r.inner.lock().unwrap_or_else(PoisonError::into_inner);
    if matches!(action, "GetProtocolInfo" | "GetZoneGroupState") != value("InstanceID").is_empty() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if s.unreachable {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let response = match action {
        "GetProtocolInfo" => format!("<Sink>{}</Sink>", s.sinks),
        "GetZoneGroupState" => format!("<ZoneGroupState><![CDATA[{}]]></ZoneGroupState>", s.zone),
        "SetNextAVTransportURI" => {
            s.next = value("NextURI").into();
            String::new()
        }
        "BecomeCoordinatorOfStandaloneGroup" => {
            s.uri.clear();
            String::new()
        }
        "SnapshotGroupVolume" => String::new(),
        "SetAVTransportURI" => {
            if (s.reject == Some(Reject::Video) && value("CurrentURI").contains("/video/"))
                || (s.reject == Some(Reject::Metadata) && !value("CurrentURIMetaData").is_empty())
            {
                return fault(714);
            }
            s.metadata = value("CurrentURIMetaData").into();
            s.uri = value("CurrentURI").into();
            s.loads += 1;
            s.time = "0:00:00".into();
            String::new()
        }
        "Play" | "Pause" | "Stop" => {
            s.state = match action {
                "Play" => "PLAYING",
                "Pause" => "PAUSED_PLAYBACK",
                _ => "STOPPED",
            }
            .into();
            String::new()
        }
        "Seek" if s.state == "TRANSITIONING" => {
            return fault(701);
        }
        "Seek" => {
            s.time = value("Target").into();
            String::new()
        }
        "GetVolume" => format!("<CurrentVolume>{}</CurrentVolume>", s.volume),
        "GetMute" => format!("<CurrentMute>{}</CurrentMute>", u8::from(s.muted)),
        "GetGroupVolume" => format!("<CurrentVolume>{}</CurrentVolume>", s.group_volume),
        "GetGroupMute" => format!("<CurrentMute>{}</CurrentMute>", u8::from(s.group_muted)),
        "SetVolume" | "SetGroupVolume" => {
            let Ok(level) = value("DesiredVolume").parse() else {
                return StatusCode::BAD_REQUEST.into_response();
            };
            if action == "SetVolume" {
                s.volume = level;
            } else {
                s.group_volume = level;
            }
            String::new()
        }
        "SetMute" | "SetGroupMute" => {
            let muted = value("DesiredMute") == "1";
            if action == "SetMute" {
                s.muted = muted;
            } else {
                s.group_muted = muted;
            }
            String::new()
        }
        "GetTransportInfo" => format!("<CurrentTransportState>{}</CurrentTransportState>", s.state),
        "GetPositionInfo" => format!(
            "<TrackURI>{}</TrackURI><RelTime>{}</RelTime>",
            s.uri, s.time
        ),
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    format!("<Envelope><Body><{action}Response>{response}</{action}Response></Body></Envelope>")
        .into_response()
}

#[cfg(test)]
mod mixes;
