//! HTTPS against a server with a self-signed certificate (`openssl s_server`):
//! refused by default, accepted when certificate checks are off.

use std::process::{Child, Command, Stdio};
use std::time::Duration;

use tonearm_client::{Client, ClientError};

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
    }
}

fn openssl() -> bool {
    let ok = Command::new("openssl").arg("version").output().is_ok();
    assert!(
        ok || std::env::var_os("CI").is_none(),
        "openssl is required in CI"
    );
    if !ok {
        eprintln!("skipped: openssl is not installed");
    }
    ok
}

#[test]
fn self_signed_certificates_need_opting_in() {
    if !openssl() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (key, cert) = (dir.path().join("key.pem"), dir.path().join("cert.pem"));
    let made = Command::new("openssl")
        .args([
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-days",
            "1",
            "-subj",
            "/CN=localhost",
            "-keyout",
        ])
        .arg(&key)
        .arg("-out")
        .arg(&cert)
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(made.success());
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    // -www answers every request with an HTML status page.
    let _server = Server(
        Command::new("openssl")
            .args(["s_server", "-www", "-quiet", "-accept"])
            .arg(port.to_string())
            .arg("-key")
            .arg(&key)
            .arg("-cert")
            .arg(&cert)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let url = format!("https://localhost:{port}");
    for _ in 0..100 {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    let strict = Client::new(&url).unwrap();
    assert!(strict.checks_certificate());
    match strict.health() {
        Err(ClientError::Network(m)) => assert!(m.to_lowercase().contains("cert"), "{m}"),
        other => panic!("expected a certificate error, got {other:?}"),
    }

    // With checks off the TLS connection succeeds; the reply is openssl's
    // status page, not a Tonearm server, which proves the request got through.
    let relaxed = Client::with_options(&url, false).unwrap();
    assert!(!relaxed.checks_certificate());
    assert!(
        matches!(relaxed.health(), Err(ClientError::Decode(_))),
        "{:?}",
        relaxed.health()
    );
}
