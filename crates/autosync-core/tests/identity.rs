use std::sync::Arc;

use autosync_core::identity::{fingerprint, Identity};
use autosync_core::tls;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::{TlsAcceptor, TlsConnector};

#[test]
fn creates_identity_with_sha256_device_id() {
    let dir = tempfile::tempdir().unwrap();
    let id = Identity::load_or_create(dir.path()).unwrap();
    assert_eq!(id.device_id.len(), 64, "sha-256 hex");
    assert!(id.device_id.chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(id.device_id, fingerprint(&id.cert_der));
    assert!(dir.path().join("identity/cert.der").exists());
    assert!(dir.path().join("identity/key.der").exists());
}

#[test]
fn reloads_the_same_identity() {
    let dir = tempfile::tempdir().unwrap();
    let a = Identity::load_or_create(dir.path()).unwrap();
    let b = Identity::load_or_create(dir.path()).unwrap();
    assert_eq!(a.device_id, b.device_id);
    assert_eq!(a.cert_der, b.cert_der);
}

#[test]
fn different_installs_get_different_ids() {
    let d1 = tempfile::tempdir().unwrap();
    let d2 = tempfile::tempdir().unwrap();
    let a = Identity::load_or_create(d1.path()).unwrap();
    let b = Identity::load_or_create(d2.path()).unwrap();
    assert_ne!(a.device_id, b.device_id);
}

struct Outcome {
    client_ok: bool,
    server_saw: Option<String>,
    version_is_13: bool,
}

async fn handshake(server: &Identity, client: &Identity, expect: Option<String>) -> Outcome {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let scfg = tls::server_config(server).expect("server config");
    let ccfg = tls::client_config(client, expect).expect("client config");

    let srv = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let acceptor = TlsAcceptor::from(scfg);
        match acceptor.accept(tcp).await {
            Ok(mut s) => {
                let seen = tls::peer_device_id(s.get_ref().1.peer_certificates());
                let mut buf = [0u8; 4];
                let _ = s.read_exact(&mut buf).await;
                let _ = s.write_all(b"pong").await;
                seen
            }
            Err(_) => None,
        }
    });

    let tcp = TcpStream::connect(addr).await.unwrap();
    let connector = TlsConnector::from(ccfg);
    let mut version_is_13 = false;
    let client_ok = match connector.connect(tls::server_name(), tcp).await {
        Ok(mut s) => {
            version_is_13 = s.get_ref().1.protocol_version() == Some(rustls::ProtocolVersion::TLSv1_3);
            s.write_all(b"ping").await.unwrap();
            let mut buf = [0u8; 4];
            s.read_exact(&mut buf).await.is_ok() && &buf == b"pong"
        }
        Err(_) => false,
    };
    let server_saw = srv.await.unwrap();
    Outcome { client_ok, server_saw, version_is_13 }
}

#[tokio::test]
async fn mutual_tls_with_pinned_server_succeeds() {
    let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let server = Identity::load_or_create(d1.path()).unwrap();
    let client = Identity::load_or_create(d2.path()).unwrap();
    let out = handshake(&server, &client, Some(server.device_id.clone())).await;
    assert!(out.client_ok, "handshake with the right pin must work");
    assert!(out.version_is_13, "TLS 1.3 only");
    assert_eq!(out.server_saw.as_deref(), Some(client.device_id.as_str()), "server learns client fingerprint");
}

#[tokio::test]
async fn unpinned_client_can_reach_unknown_server() {
    let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let server = Identity::load_or_create(d1.path()).unwrap();
    let client = Identity::load_or_create(d2.path()).unwrap();
    let out = handshake(&server, &client, None).await;
    assert!(out.client_ok);
}

#[tokio::test]
async fn wrong_pin_is_rejected() {
    let (d1, d2, d3) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let server = Identity::load_or_create(d1.path()).unwrap();
    let client = Identity::load_or_create(d2.path()).unwrap();
    let other = Identity::load_or_create(d3.path()).unwrap();
    let out = handshake(&server, &client, Some(other.device_id.clone())).await;
    assert!(!out.client_ok, "certificate that does not match the stored one must be refused");
}

#[test]
fn peer_device_id_of_nothing_is_none() {
    assert_eq!(tls::peer_device_id(None), None);
    let _ = Arc::new(()); // keep Arc import used across platforms
}
