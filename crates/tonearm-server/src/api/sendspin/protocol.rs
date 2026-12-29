//! Sendspin v1, Noise transport. A browser joins via a separate, capability-
//! authenticated endpoint and receives the same clock and PCM envelopes.
mod discovery;
mod publish;
use super::{Service, api, digest};
use crate::{AppState, error::ApiError};
use anyhow::{Context, Result, bail, ensure};
use axum::{
    extract::{
        State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{HeaderMap, header},
    response::Response,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
pub(crate) use discovery::discover;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use syncspin_core::{
    framing::{self, Frame},
    messages::{ClientHello, Incoming, PROTOCOL_VERSION},
    noise::{Initiator, SENTINEL_PSK, TransportState, psk_id_for},
};
use tokio::time::timeout;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, tungstenite::Message as Ws};

pub(crate) async fn incoming(
    State(s): State<AppState>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    if headers.contains_key(header::ORIGIN) {
        return Err(ApiError::Forbidden);
    }
    upgrade(s.sendspin, ws, false)
}
pub(crate) async fn browser(
    State(s): State<AppState>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    upgrade(s.sendspin, ws, true)
}
fn upgrade(ss: Arc<Service>, ws: WebSocketUpgrade, browser: bool) -> Result<Response, ApiError> {
    let permit = ss
        .connections
        .clone()
        .try_acquire_owned()
        .map_err(|_| ApiError::TooManyRequests)?;
    Ok(ws
        .max_message_size(65535)
        .max_frame_size(65535)
        .on_upgrade(move |socket| async move {
            let _permit = permit;
            if let Err(e) = session(ss, Socket::Incoming(Box::new(socket)), browser).await {
                tracing::debug!(error=%e,"player disconnected");
            }
        }))
}

enum Socket {
    Incoming(Box<WebSocket>),
    Outgoing(Box<WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>>),
}
impl Socket {
    async fn read(&mut self) -> Result<Message> {
        loop {
            let frame = match self {
                Self::Incoming(ws) => ws.recv().await.context("socket closed")??,
                Self::Outgoing(ws) => match ws.next().await.context("socket closed")?? {
                    Ws::Text(s) => Message::Text(s.to_string().into()),
                    Ws::Binary(b) => Message::Binary(b),
                    Ws::Close(_) => bail!("closed"),
                    _ => continue,
                },
            };
            match frame {
                Message::Text(_) | Message::Binary(_) => return Ok(frame),
                Message::Close(_) => bail!("closed"),
                _ => (),
            }
        }
    }
    async fn send(&mut self, frame: Message) -> Result<()> {
        match self {
            Self::Incoming(ws) => ws.send(frame).await?,
            Self::Outgoing(ws) => {
                ws.send(match frame {
                    Message::Text(t) => Ws::Text(t.to_string().into()),
                    Message::Binary(b) => Ws::Binary(b),
                    _ => bail!("invalid outgoing message"),
                })
                .await?;
            }
        }
        Ok(())
    }
    async fn text(&mut self) -> Result<String> {
        let Message::Text(s) = self.read().await? else {
            bail!("expected text")
        };
        Ok(s.to_string())
    }
}
struct Wire {
    socket: Socket,
    transport: Option<TransportState>,
}
impl Wire {
    async fn json(&mut self, kind: &str, payload: Value) -> Result<()> {
        let text = json!({"type":kind,"payload":payload}).to_string();
        if self.transport.is_some() {
            self.binary(framing::encode_binary(0, text.as_bytes()))
                .await
        } else {
            self.socket.send(Message::Text(text.into())).await
        }
    }
    async fn binary(&mut self, mut data: Vec<u8>) -> Result<()> {
        if let Some(transport) = &mut self.transport {
            data = transport.encrypt(&data)?;
        }
        self.socket.send(Message::Binary(data.into())).await
    }
    async fn read(&mut self) -> Result<String> {
        if let Some(transport) = &mut self.transport {
            let Message::Binary(cipher) = self.socket.read().await? else {
                bail!("expected encrypted frame")
            };
            let plain = transport.decrypt(&cipher)?;
            let Frame::Json(text) = framing::decode_frame(&plain)? else {
                bail!("unexpected binary")
            };
            Ok(text.to_owned())
        } else {
            self.socket.text().await
        }
    }

    async fn handshake(&mut self, ss: &Service) -> Result<(String, ClientHello)> {
        let init = self.socket.text().await?;
        let Some(Incoming::ClientInit(client)) = Incoming::parse(&init)? else {
            bail!("expected client/init")
        };
        ensure!(
            client.version == PROTOCOL_VERSION,
            "unsupported Sendspin version"
        );
        let public: [u8; 32] = URL_SAFE_NO_PAD
            .decode(&client.client_id)?
            .try_into()
            .map_err(|_| anyhow::anyhow!("invalid player key"))?;
        let reply = json!({
            "type": "server/init",
            "payload": {"server_id": ss.identity.public_base64(), "version": PROTOCOL_VERSION}
        })
        .to_string();
        let mut handshake = Initiator::with_announced_suite(
            &ss.identity,
            &public,
            format!("{init}{reply}").as_bytes(),
        )?;
        self.socket.send(Message::Text(reply.into())).await?;
        // Standard unpaired-access mode. Approval is bound to the peer's
        // authenticated static key. Never reuse the browser bearer here.
        handshake.set_psk(&SENTINEL_PSK)?;
        let payload = json!({"psk_id":psk_id_for(&SENTINEL_PSK),"psk_category":"sn"});
        let first = handshake.write_message(payload.to_string().as_bytes())?;
        self.json(
            "noise/handshake",
            json!({"data":URL_SAFE_NO_PAD.encode(first)}),
        )
        .await?;
        let Some(Incoming::NoiseHandshake(second)) = Incoming::parse(&self.socket.text().await?)?
        else {
            bail!("expected handshake")
        };
        ensure!(
            handshake.read_message(&URL_SAFE_NO_PAD.decode(second.data)?)? == b"{}",
            "invalid handshake"
        );
        self.transport = Some(handshake.into_transport()?);
        self.json("server/hello", json!({"name":"Tonearm"})).await?;
        let Some(Incoming::ClientHello(hello)) = Incoming::parse(&self.read().await?)? else {
            bail!("expected hello")
        };
        ensure!(hello.unpaired_access.enabled, "player requires PSK pairing");
        ensure!(
            hello.supported_roles.iter().any(|r| r == "player@v1")
                && hello
                    .player_support
                    .as_ref()
                    .is_some_and(|p| p.supported_formats.iter().any(|f| f.codec == "pcm"
                        && f.sample_rate == 48000
                        && f.bit_depth == 16
                        && f.channels == 2)),
            "player needs 48 kHz stereo PCM support"
        );
        Ok((client.client_id, hello))
    }
}
#[derive(Deserialize)]
struct Login {
    token: String,
    #[serde(default)]
    fallback: bool,
}

async fn session(ss: Arc<Service>, socket: Socket, browser: bool) -> Result<()> {
    let mut wire = Wire {
        socket,
        transport: None,
    };
    let (id, serial, mut state) = if browser {
        let login: Login =
            serde_json::from_str(&timeout(Duration::from_secs(8), wire.socket.text()).await??)?;
        let Ok((id, serial)) = ss
            .register(&digest(&login.token), "browser", login.fallback, false)
            .await
        else {
            wire.json("denied", json!({})).await?;
            return Ok(());
        };
        (id, serial, publish::Peer::browser())
    } else {
        let (key, hello) = timeout(Duration::from_secs(10), wire.handshake(&ss)).await??;
        let mut state = publish::Peer::new(&hello);
        let (id, serial) = admit(&ss, &mut wire, &key, &hello.name, &mut state).await?;
        (id, serial, state)
    };
    let result = run(&ss, &id, serial, &mut wire, &mut state).await;
    let mut net = ss.lock();
    if net.players.get(&id).is_some_and(|p| p.serial == serial) {
        net.detach(&ss, &id);
    }
    result
}

async fn admit(
    ss: &Arc<Service>,
    wire: &mut Wire,
    key: &str,
    name: &str,
    state: &mut publish::Peer,
) -> Result<(String, u64)> {
    let discovered = matches!(wire.socket, Socket::Outgoing(_));
    let started = Instant::now();
    let mut timer = tokio::time::interval(Duration::from_secs(1));
    let code = name
        .strip_prefix("ta-")
        .and_then(|n| n.split_once(' '))
        .filter(|(pin, _)| pin.len() == 12);
    loop {
        tokio::select! {
            _ = timer.tick() => {
                ensure!(started.elapsed() < Duration::from_secs(300), "approval timed out");
                match ss.register(key, "sendspin", false, discovered).await {
                    Ok(player) => return Ok(player),
                    Err(ApiError::Unauthorized) => (),
                    Err(e) => return Err(e.into()),
                }
                if let Some((pin, label)) = code {
                    api::enrol(ss, key, pin, label).await?;
                    return Ok(ss.register(key, "sendspin", false, discovered).await?);
                }
                ss.lock().pending.insert(key.into(), (name.chars().take(64).collect(), Instant::now()));
            }
            msg = wire.read() => handle(ss, wire, state, &msg?).await?,
        }
    }
}

async fn handle(ss: &Service, wire: &mut Wire, peer: &mut publish::Peer, msg: &str) -> Result<()> {
    let received = ss.now();
    match Incoming::parse(msg)? {
        Some(Incoming::ClientTime(t)) => {
            wire.json(
                "server/time",
                json!({
                    "client_transmitted": t.client_transmitted,
                    "server_received": received,
                    "server_transmitted": ss.now()
                }),
            )
            .await?;
        }
        Some(Incoming::ClientState(state)) => peer.update(state),
        Some(Incoming::ClientGoodbye(_)) => bail!("goodbye"),
        _ => (),
    }
    Ok(())
}
async fn run(
    ss: &Service,
    id: &str,
    serial: u64,
    wire: &mut Wire,
    peer: &mut publish::Peer,
) -> Result<()> {
    if wire.transport.is_some() {
        wire.json(
            "server/activate",
            json!({"activities":["playback"],"active_roles":peer.roles}),
        )
        .await?;
    }
    let mut tick = tokio::time::interval(Duration::from_millis(20));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last = Instant::now();
    loop {
        tokio::select! {
            _ = tick.tick() => {
                ensure!(last.elapsed() < Duration::from_secs(60), "lost player");
                let replaced = wire.transport.is_none()
                    && ss.lock().players.get(id).is_some_and(|p| p.serial != serial);
                if replaced {
                    wire.json("replaced", json!({})).await?;
                    return Ok(());
                }
                timeout(Duration::from_secs(5), peer.write(ss, id, serial, wire)).await??;
            }
            msg = wire.read() => {
                last = Instant::now();
                handle(ss, wire, peer, &msg?).await?;
            }
        }
    }
}
