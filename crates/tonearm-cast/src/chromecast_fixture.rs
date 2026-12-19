#[cfg(feature = "testing")]
use super::{APP, RECEIVER, SocketAddr, json};
use super::{Arc, Frame, Message, Read, StreamOwned, TIMEOUT, TcpStream, Value, Write};
use rcgen::generate_simple_self_signed;
use rustls::{ServerConfig, ServerConnection, pki_types::PrivatePkcs8KeyDer};
use std::net::TcpListener;

pub(super) fn frame(stream: &mut impl Read) -> (Frame, Value) {
    let mut len = [0; 4];
    stream.read_exact(&mut len).unwrap();
    let mut data = vec![0; u32::from_be_bytes(len) as usize];
    stream.read_exact(&mut data).unwrap();
    let f = Frame::decode(&*data).unwrap();
    let body = serde_json::from_str(f.payload.as_ref().unwrap()).unwrap();
    (f, body)
}
pub(super) fn reply(stream: &mut impl Write, request: &Frame, ns: &str, body: &Value) {
    let f = Frame {
        source: request.destination.clone(),
        destination: request.source.clone(),
        namespace: ns.into(),
        payload: Some(body.to_string()),
        ..Frame::default()
    }
    .encode_to_vec();
    stream
        .write_all(&u32::try_from(f.len()).unwrap().to_be_bytes())
        .unwrap();
    stream.write_all(&f).unwrap();
    stream.flush().unwrap();
}

#[allow(deprecated)] // Same ring provider as the native sender.
pub(super) fn accept_receiver(listener: &TcpListener) -> StreamOwned<ServerConnection, TcpStream> {
    let cert = generate_simple_self_signed(vec!["localhost".to_owned()]).unwrap();
    let config =
        ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![cert.cert.der().clone()],
                PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der()).into(),
            )
            .unwrap();
    let socket = listener.accept().unwrap().0;
    socket.set_read_timeout(Some(TIMEOUT)).unwrap();
    StreamOwned::new(ServerConnection::new(Arc::new(config)).unwrap(), socket)
}

/// A loopback TV that handles address verification and one playback session.
/// Returns the media payload of every LOAD for HTTP and lifecycle assertions.
///
/// # Panics
/// Panics if a local listener cannot be created.
#[cfg(feature = "testing")]
pub fn television() -> (SocketAddr, std::sync::mpsc::Receiver<Value>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut probe = accept_receiver(&listener);
        assert_eq!(frame(&mut probe).1["type"], "CONNECT");
        let (f, body) = frame(&mut probe);
        reply(
            &mut probe,
            &f,
            RECEIVER,
            &json!({"type":"RECEIVER_STATUS","requestId":body["requestId"],"status":{}}),
        );
        drop(probe);

        let mut stream = accept_receiver(&listener);
        let mut url = Value::Null;
        let mut session = 0;
        let mut position = json!(0.5);
        let mut state = "PLAYING";
        loop {
            let (f, body) = frame(&mut stream);
            let mut answer = match body["type"].as_str().unwrap() {
                "CONNECT" => continue,
                "GET_STATUS" if f.namespace == RECEIVER => {
                    json!({"type":"RECEIVER_STATUS","status":{"applications":[{"appId":APP,"transportId":"tv"}]}})
                }
                "LOAD" | "GET_STATUS" | "STOP" | "SEEK" | "PLAY" | "PAUSE" => {
                    match body["type"].as_str() {
                        Some("LOAD") => {
                            tx.send(body["media"].clone()).unwrap();
                            url = body["media"]["contentId"].clone();
                            session += 1;
                            position = json!(0.5);
                            state = "PLAYING";
                        }
                        Some("SEEK") => position = body["currentTime"].clone(),
                        Some("PAUSE") => state = "PAUSED",
                        Some("PLAY") => state = "PLAYING",
                        _ => {}
                    }
                    json!({"type":"MEDIA_STATUS","status":[{"mediaSessionId":session,"media":{"contentId":url},"playerState":state,"currentTime":position}]})
                }
                _ => panic!("unexpected message {body}"),
            };
            answer["requestId"] = body["requestId"].clone();
            reply(&mut stream, &f, &f.namespace, &answer);
            if body["type"] == "STOP" {
                break;
            }
        }
    });
    (addr, rx)
}
