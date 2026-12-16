//! `CASTv2` over the receiver's local TLS socket. Only the Default Media Receiver
//! gets the currently playing track's revocable URL.
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use prost::Message;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    ClientConfig, ClientConnection, DigitallySignedStruct, Error, SignatureScheme, StreamOwned,
};
use serde_json::{Value, json};

use super::{Media, Observation, Result, TIMEOUT};

const PLATFORM: &str = "receiver-0";
const RECEIVER: &str = "urn:x-cast:com.google.cast.receiver";
const CHANNEL: &str = "urn:x-cast:com.google.cast.tp.connection";
const HEARTBEAT: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
const MEDIA: &str = "urn:x-cast:com.google.cast.media";
const APP: &str = "CC1AD845";
const MAX_FRAME: usize = 256 * 1024;

fn load_message(item: &Media) -> Value {
    let output = item.grant.video().as_ref().map(|video| video.output());
    let video = output.is_some();
    let mut metadata = json!({"metadataType":if video {0} else {3}, "title": item.title});
    let base = item.url.split('?').next().unwrap_or(&item.url);
    if let Some(info) = &item.grant.display {
        metadata["artist"] = json!(info.artist);
        metadata["albumName"] = json!(info.album);
        if info.artwork_id.is_some() {
            metadata["images"] = json!([{"url":format!("{base}/cover")}]);
        }
    }
    let mut media = json!({"contentId":item.cast_url(),"contentType":item.mime,"streamType":"BUFFERED","metadata":metadata});
    if item.live {
        media["streamType"] = json!("LIVE");
    } else if item.duration_ms > 0 {
        media["duration"] = Duration::from_millis(item.duration_ms).as_secs_f64().into();
    }
    if let Some(output) = output {
        if output.dash {
            media["contentType"] = json!("application/dash+xml");
        } else {
            media["contentType"] = json!("application/x-mpegURL");
            let (audio, video) = if output.hls_fmp4 {
                ("fmp4", "fmp4")
            } else {
                ("ts", "mpeg2_ts")
            };
            media["hlsSegmentFormat"] = json!(audio);
            media["hlsVideoSegmentFormat"] = json!(video);
        }
        media["metadata"]["subtitle"] = media["metadata"]["artist"].clone();
    }
    json!({"type":"LOAD","autoplay":true,"currentTime":0,"media":media})
}

#[derive(Clone, PartialEq, Message)]
struct Frame {
    #[prost(int32, required, tag = "1")]
    version: i32,
    #[prost(string, required, tag = "2")]
    source: String,
    #[prost(string, required, tag = "3")]
    destination: String,
    #[prost(string, required, tag = "4")]
    namespace: String,
    #[prost(int32, required, tag = "5")]
    payload_type: i32,
    #[prost(string, optional, tag = "6")]
    payload: Option<String>,
}

// Cast devices use device certificates outside the web PKI. Still verify the TLS
// handshake signature. This verifier is confined to the Cast control socket.
#[derive(Debug)]
struct ReceiverCertificate(rustls::crypto::WebPkiSupportedAlgorithms);
impl ServerCertVerifier for ReceiverCertificate {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> std::result::Result<ServerCertVerified, Error> {
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, Error> {
        rustls::crypto::verify_tls12_signature(m, c, d, &self.0)
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, Error> {
        rustls::crypto::verify_tls13_signature(m, c, d, &self.0)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.supported_schemes()
    }
}

pub(super) struct Connection {
    stream: StreamOwned<ClientConnection, TcpStream>,
    timeout: Duration,
    request_id: u32,
    destination: String,
    media_id: Option<i64>,
    terminal: Option<Observation>,
    /// Receiver gain from `RECEIVER_STATUS`, independent of the media stream.
    pub(super) volume: (Option<u8>, Option<bool>),
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn receiver_volume(value: &Value) -> (Option<u8>, Option<bool>) {
    if value["controlType"] == "fixed" {
        return (None, None);
    }
    let level = value["level"]
        .as_f64()
        .filter(|v| (0.0..=1.0).contains(v))
        .map(|v| (v * 100.0).round() as u8);
    (level, value["muted"].as_bool())
}

impl Connection {
    pub(super) fn connect(addr: SocketAddr) -> Result<Self> {
        Self::connect_timeout(addr, TIMEOUT)
    }

    pub(super) fn connect_timeout(addr: SocketAddr, timeout: Duration) -> Result<Self> {
        let socket = TcpStream::connect_timeout(&addr, timeout).map_err(|e| e.to_string())?;
        socket
            .set_read_timeout(Some(timeout))
            .and_then(|()| socket.set_write_timeout(Some(timeout)))
            .map_err(|e| e.to_string())?;
        #[allow(deprecated)] // The workspace uses the ring provider on every native target.
        let provider = rustls::crypto::ring::default_provider();
        let verifier = ReceiverCertificate(provider.signature_verification_algorithms);
        let config = ClientConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(verifier))
            .with_no_client_auth();
        let tls =
            ClientConnection::new(Arc::new(config), addr.ip().into()).map_err(|e| e.to_string())?;
        let mut connection = Self {
            stream: StreamOwned::new(tls, socket),
            timeout,
            request_id: 0,
            destination: String::new(),
            media_id: None,
            terminal: None,
            volume: (None, None),
        };
        connection.send(PLATFORM, CHANNEL, &json!({"type":"CONNECT","origin":{}}))?;
        Ok(connection)
    }

    fn send(&mut self, to: &str, ns: &str, body: &Value) -> Result<()> {
        let frame = Frame {
            version: 0,
            source: "sender-0".into(),
            destination: to.into(),
            namespace: ns.into(),
            payload_type: 0,
            payload: Some(body.to_string()),
        }
        .encode_to_vec();
        let size = u32::try_from(frame.len()).map_err(|_| "Cast message is too large.")?;
        self.stream
            .write_all(&size.to_be_bytes())
            .and_then(|()| self.stream.write_all(&frame))
            .and_then(|()| self.stream.flush())
            .map_err(|e| e.to_string())
    }

    fn receive(&mut self) -> Result<(Frame, Value)> {
        let mut length = [0; 4];
        self.stream
            .read_exact(&mut length)
            .map_err(|e| e.to_string())?;
        let size = u32::from_be_bytes(length) as usize;
        if size > MAX_FRAME {
            return Err("Oversized Cast frame.".into());
        }
        let mut buf = vec![0; size];
        self.stream
            .read_exact(&mut buf)
            .map_err(|e| e.to_string())?;
        let frame = Frame::decode(&*buf).map_err(|e| e.to_string())?;
        let body = frame
            .payload
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default();
        Ok((frame, body))
    }

    fn request(&mut self, to: &str, ns: &str, mut body: Value, expected: &str) -> Result<Value> {
        self.request_id = self.request_id.wrapping_add(1).max(1);
        body["requestId"] = self.request_id.into();
        self.send(to, ns, &body)?;
        let deadline = Instant::now() + self.timeout * 2;
        while Instant::now() < deadline {
            let (frame, body) = self.receive()?;
            // External changes arrive unsolicited, including while waiting for media status.
            if frame.source == PLATFORM
                && frame.namespace == RECEIVER
                && body["type"] == "RECEIVER_STATUS"
                && body["status"]["volume"].is_object()
            {
                self.volume = receiver_volume(&body["status"]["volume"]);
            }
            if frame.namespace == HEARTBEAT && body["type"] == "PING" {
                self.send(&frame.source, HEARTBEAT, &json!({"type":"PONG"}))?;
            }
            if frame.namespace == MEDIA && body["type"] == "MEDIA_STATUS" {
                for status in body["status"].as_array().into_iter().flatten() {
                    if self.media_id.is_some()
                        && self.media_id == status["mediaSessionId"].as_i64()
                        && status["playerState"] == "IDLE"
                    {
                        self.terminal = Some(idle(&status["idleReason"]));
                    }
                }
            }
            if frame.source == to
                && frame.namespace == ns
                && body["requestId"].as_u64() == Some(u64::from(self.request_id))
            {
                if body["type"] == expected {
                    return Ok(body);
                }
                return Err(format!(
                    "Chromecast rejected {} ({}).",
                    body["type"].as_str().unwrap_or("request"),
                    body["reason"].as_str().unwrap_or("receiver error")
                ));
            }
        }
        Err("Chromecast did not respond in time.".into())
    }

    pub(super) fn receiver_status(&mut self) -> Result<Value> {
        self.request(
            PLATFORM,
            RECEIVER,
            json!({"type":"GET_STATUS"}),
            "RECEIVER_STATUS",
        )
    }

    fn attach(&mut self, launch: bool) -> Result<bool> {
        fn destination(status: &Value) -> Option<&str> {
            status["status"]["applications"]
                .as_array()?
                .iter()
                .find(|app| app["appId"] == APP)?["transportId"]
                .as_str()
        }
        let mut status = self.receiver_status()?;
        if destination(&status).is_none() && launch {
            status = self.request(
                PLATFORM,
                RECEIVER,
                json!({"type":"LAUNCH","appId":APP}),
                "RECEIVER_STATUS",
            )?;
        }
        let Some(dest) = destination(&status) else {
            return Ok(false);
        };
        if self.destination != dest {
            self.send(dest, CHANNEL, &json!({"type":"CONNECT","origin":{}}))?;
            self.destination = dest.into();
        }
        Ok(true)
    }

    fn media(&mut self, body: Value) -> Result<Value> {
        self.request(&self.destination.clone(), MEDIA, body, "MEDIA_STATUS")
    }

    pub(super) fn load(&mut self, item: &Media) -> Result<()> {
        if !self.attach(true)? {
            return Err("Chromecast could not launch the media receiver.".into());
        }
        self.load_media(item).or_else(|error| {
            if item.grant.video_mode().is_some() {
                item.grant.video_failure("failed to load");
                self.retry(item)
            } else {
                Err(error)
            }
        })
    }

    /// An initial LOAD can fail immediately or later while buffering. Never
    /// hold the grant lock across LOAD: the receiver fetches media before
    /// acknowledging it. Each retry uses a distinct URL on the same grant.
    pub(super) fn retry(&mut self, item: &Media) -> Result<()> {
        let current = item.grant.video().take().ok_or("No video to retry.")?;
        let alternative = current.fallback();
        drop(current);
        if let Some(video) = alternative {
            *item.grant.video() = Some(video);
            if self.load_media(item).is_ok() {
                return Ok(());
            }
            item.grant.video().take();
        }
        self.load_media(item)
    }

    fn load_media(&mut self, item: &Media) -> Result<()> {
        let res = self.media(load_message(item))?;
        let status = &res["status"][0];
        let id = status["mediaSessionId"]
            .as_i64()
            .ok_or("Chromecast did not load the track.")?;
        if status["idleReason"] == "ERROR" {
            return Err("Chromecast could not play this format or reach the audio stream.".into());
        }
        self.media_id = Some(id);
        self.terminal = None;
        Ok(())
    }

    pub(super) fn control(&mut self, kind: &str, time: Option<u64>) -> Result<()> {
        let id = self
            .media_id
            .ok_or("Chromecast has no active media session.")?;
        let mut msg = json!({"type":kind,"mediaSessionId":id});
        if let Some(ms) = time {
            msg["currentTime"] = Duration::from_millis(ms).as_secs_f64().into();
        }
        self.media(msg)?;
        Ok(())
    }

    pub(super) fn set_volume(&mut self, level: u8) -> Result<()> {
        self.set_receiver_volume(&json!({"level":f64::from(level)/100.0}))
    }

    pub(super) fn set_mute(&mut self, muted: bool) -> Result<()> {
        self.set_receiver_volume(&json!({"muted":muted}))
    }

    fn set_receiver_volume(&mut self, volume: &Value) -> Result<()> {
        let response = self.request(
            PLATFORM,
            RECEIVER,
            json!({"type":"SET_VOLUME","volume":volume}),
            "RECEIVER_STATUS",
        )?;
        if response["status"]["volume"]["controlType"] == "fixed" {
            return Err("This Chromecast has fixed volume.".into());
        }
        Ok(())
    }

    pub(super) fn observe(&mut self, url: &str) -> Result<Observation> {
        if self.destination.is_empty() && !self.attach(false)? {
            return Ok(Observation::Stopped);
        }
        let reply = self.media(json!({"type":"GET_STATUS"}))?;
        let Some(status) = reply["status"].as_array().and_then(|a| a.first()) else {
            return Ok(self.terminal.take().unwrap_or(Observation::Stopped));
        };
        let id = status["mediaSessionId"].as_i64();
        if self.media_id.is_some() && self.media_id != id
            || status["media"]["contentId"]
                .as_str()
                .is_some_and(|s| s != url)
        {
            return Ok(Observation::Stopped);
        }
        if self.media_id.is_none() && status["media"]["contentId"] != url {
            return Ok(Observation::Stopped);
        }
        self.media_id = id;
        let pos = status["currentTime"]
            .as_f64()
            .and_then(|s| Duration::try_from_secs_f64(s).ok())
            .and_then(|d| u64::try_from(d.as_millis()).ok())
            .unwrap_or(0);
        Ok(match status["playerState"].as_str() {
            Some("PLAYING") => Observation::Playing(pos),
            Some("PAUSED") => Observation::Paused(pos),
            Some("BUFFERING" | "LOADING") => Observation::Loading,
            Some("IDLE") => idle(&status["idleReason"]),
            _ => Observation::Stopped,
        })
    }
}

#[cfg(any(test, feature = "testing"))]
#[path = "chromecast_fixture.rs"]
pub(super) mod fixture;

#[cfg(test)]
#[path = "chromecast_tests.rs"]
pub(super) mod tests;

fn idle(reason: &Value) -> Observation {
    match reason.as_str() {
        Some("FINISHED") => Observation::Finished,
        Some("ERROR") => Observation::Failed,
        _ => Observation::Stopped,
    }
}
