use super::*;
use crate::Grants;
use rcgen::generate_simple_self_signed;
use rustls::{ServerConfig, ServerConnection, pki_types::PrivatePkcs8KeyDer};
use std::net::TcpListener;

fn frame(stream: &mut impl Read) -> (Frame, Value) {
    let mut len = [0; 4];
    stream.read_exact(&mut len).unwrap();
    let mut data = vec![0; u32::from_be_bytes(len) as usize];
    stream.read_exact(&mut data).unwrap();
    let f = Frame::decode(&*data).unwrap();
    let body = serde_json::from_str(f.payload.as_ref().unwrap()).unwrap();
    (f, body)
}
fn reply(stream: &mut impl Write, request: &Frame, ns: &str, body: &Value) {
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
fn accept_receiver(listener: &TcpListener) -> StreamOwned<ServerConnection, TcpStream> {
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

pub(crate) fn answer_status(kind: &'static str) -> (SocketAddr, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let mut stream = accept_receiver(&listener);
        assert_eq!(frame(&mut stream).1["type"], "CONNECT");
        let (f, body) = frame(&mut stream);
        assert_eq!(f.namespace, RECEIVER);
        assert_eq!(body["type"], "GET_STATUS");
        reply(
            &mut stream,
            &f,
            RECEIVER,
            &json!({"type":kind, "requestId":body["requestId"], "status":{}}),
        );
    });
    (addr, handle)
}

#[test]
fn default_receiver_tls_playback_and_finished_event() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let device = std::thread::spawn(move || {
        let mut stream = accept_receiver(&listener);
        let mut loaded = String::new();
        let mut app = false;
        for expected in [
            "CONNECT",
            "GET_STATUS",
            "LAUNCH",
            "CONNECT",
            "LOAD",
            "PAUSE",
            "SEEK",
            "PLAY",
            "SET_VOLUME",
            "GET_STATUS",
        ] {
            let (f, body) = frame(&mut stream);
            assert_eq!(body["type"], expected);
            if expected == "CONNECT" {
                continue;
            }
            if expected == "LAUNCH" {
                app = true;
            }
            let mut answer = if f.namespace == RECEIVER {
                json!({"type":"RECEIVER_STATUS","status":{"applications":if app{json!([{"appId":APP,"transportId":"receiver-app"}])}else{json!([])}}})
            } else {
                assert_eq!(f.destination, "receiver-app");
                if expected == "LOAD" {
                    loaded = body["media"]["contentId"].as_str().unwrap().to_owned();
                    assert_eq!(body["media"]["contentType"], "audio/flac");
                    reply(&mut stream, &f, HEARTBEAT, &json!({"type":"PING"}));
                    assert_eq!(frame(&mut stream).1["type"], "PONG");
                } else if expected == "GET_STATUS" {
                    reply(
                        &mut stream,
                        &f,
                        MEDIA,
                        &json!({"type":"MEDIA_STATUS","requestId":0,"status":[{"mediaSessionId":42,"playerState":"IDLE","idleReason":"FINISHED"}]}),
                    );
                } else {
                    assert_eq!(body["mediaSessionId"], 42);
                }
                if expected == "SEEK" {
                    assert_eq!(body["currentTime"], 2.5);
                }
                json!({"type":"MEDIA_STATUS","status":if expected=="GET_STATUS"{json!([])}else{json!([{"mediaSessionId":42,"media":{"contentId":loaded},"playerState":"PLAYING"}])}})
            };
            answer["requestId"] = body["requestId"].clone();
            reply(&mut stream, &f, &f.namespace, &answer);
        }
    });
    let grant = Arc::new(Grants::default()).issue(7).unwrap();
    let item = Media {
        url: grant.url("http://127.0.0.1"),
        grant,
        title: "Cast test".into(),
        mime: "audio/flac".into(),
        duration_ms: 12000,
    };
    let mut sender = Connection::connect(addr).unwrap();
    sender.load(&item).unwrap();
    sender.control("PAUSE", None).unwrap();
    sender.control("SEEK", Some(2500)).unwrap();
    sender.control("PLAY", None).unwrap();
    sender.set_volume(40).unwrap();
    assert!(matches!(
        sender.observe(&item.url).unwrap(),
        Observation::Finished
    ));
    device.join().unwrap();
}
