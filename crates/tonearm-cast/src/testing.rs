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

#[derive(Debug, Default)]
struct Playback {
    uri: String,
    state: String,
    time: String,
    loads: u32,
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
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let device = Device {
            id: "upnp:uuid:tonearm-test".into(),
            name: "Test speaker".into(),
            protocol: Protocol::Upnp,
            audio_only: false,
            address: format!("http://{addr}/device.xml"),
        };
        let renderer = Self {
            device,
            inner: Arc::default(),
        };
        let description = "<root><device>
          <friendlyName>Test speaker</friendlyName><UDN>uuid:tonearm-test</UDN>
          <serviceList>
            <service><serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType>
                     <controlURL>/transport</controlURL></service>
            <service><serviceType>urn:schemas-upnp-org:service:RenderingControl:1</serviceType>
                     <controlURL>/transport</controlURL></service>
          </serviceList></device></root>";
        let app = Router::new()
            .route("/device.xml", get(move || async move { description }))
            .route("/transport", post(soap))
            .with_state(renderer.clone());
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        renderer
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
    let response = match action {
        "SetAVTransportURI" => {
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
        "Seek" => {
            s.time = value("Target").into();
            String::new()
        }
        "SetVolume" => String::new(),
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
