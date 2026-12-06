// Loopback-only SOCKS5/TLS fixture: fixed external names are never resolved
// or forwarded. The ephemeral test CA is trusted only by the test client.
use super::*;
use std::{process::Command, sync::Arc};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tokio_rustls::TlsAcceptor;

struct Fixture {
    _dir: tempfile::TempDir,
    root: reqwest::Certificate,
    acceptor: TlsAcceptor,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let openssl = |args: &[&str]| {
            let output = Command::new("openssl")
                .current_dir(dir.path())
                .args(args)
                .output()
                .unwrap();
            assert!(output.status.success(), "test certificate generation failed");
        };
        openssl(&[
            "req",
            "-x509",
            "-newkey",
            "ec",
            "-pkeyopt",
            "ec_paramgen_curve:prime256v1",
            "-noenc",
            "-days",
            "2",
            "-subj",
            "/CN=RoxiFile ephemeral test CA",
            "-addext",
            "basicConstraints=critical,CA:TRUE",
            "-addext",
            "keyUsage=critical,keyCertSign,cRLSign",
            "-keyout",
            "ca.key",
            "-out",
            "ca.pem",
        ]);
        openssl(&[
            "req",
            "-new",
            "-newkey",
            "ec",
            "-pkeyopt",
            "ec_paramgen_curve:prime256v1",
            "-noenc",
            "-subj",
            "/CN=api.telegram.org",
            "-keyout",
            "leaf.key",
            "-out",
            "leaf.csr",
        ]);
        std::fs::write(
            dir.path().join("extensions"),
            concat!(
                "basicConstraints=critical,CA:FALSE\n",
                "keyUsage=critical,digitalSignature\n",
                "extendedKeyUsage=serverAuth\n",
                "subjectAltName=DNS:api.telegram.org,IP:1.1.1.1\n",
            ),
        )
        .unwrap();
        openssl(&[
            "x509",
            "-req",
            "-in",
            "leaf.csr",
            "-CA",
            "ca.pem",
            "-CAkey",
            "ca.key",
            "-CAcreateserial",
            "-days",
            "2",
            "-extfile",
            "extensions",
            "-outform",
            "DER",
            "-out",
            "leaf.der",
        ]);
        openssl(&[
            "pkcs8",
            "-topk8",
            "-nocrypt",
            "-in",
            "leaf.key",
            "-outform",
            "DER",
            "-out",
            "leaf-key.der",
        ]);
        let root = reqwest::Certificate::from_pem(&std::fs::read(dir.path().join("ca.pem")).unwrap()).unwrap();
        let cert = rustls::pki_types::CertificateDer::from(std::fs::read(dir.path().join("leaf.der")).unwrap());
        let key = rustls::pki_types::PrivatePkcs8KeyDer::from(std::fs::read(dir.path().join("leaf-key.der")).unwrap());
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert], key.into())
            .unwrap();
        Self {
            _dir: dir,
            root,
            acceptor: TlsAcceptor::from(Arc::new(config)),
        }
    }

    async fn exchange(
        &self,
        target: &'static str,
        request: Option<&str>,
        response: &str,
        trusted: bool,
        auth: bool,
    ) -> Sample {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let prefix = if auth { "fixture%40user:pass%25word@" } else { "" };
        let route = ProxyRoute::parse(&format!("socks5://{prefix}{}", listener.local_addr().unwrap())).unwrap();
        let builder = client_builder(&route).unwrap();
        let client = if trusted {
            builder.tls_certs_only([self.root.clone()])
        } else {
            builder
        }
        .build()
        .unwrap();
        let server = async {
            let (mut socket, _) = listener.accept().await.unwrap();
            let version = socket.read_u8().await.unwrap();
            let count = socket.read_u8().await.unwrap();
            assert_eq!(version, 5);
            let mut methods = vec![0; usize::from(count)];
            socket.read_exact(&mut methods).await.unwrap();
            let method = if auth { 2 } else { 0 };
            assert!(methods.contains(&method));
            socket.write_all(&[5, method]).await.unwrap();
            if auth {
                assert_eq!(socket.read_u8().await.unwrap(), 1);
                let len = socket.read_u8().await.unwrap();
                let mut user = vec![0; usize::from(len)];
                socket.read_exact(&mut user).await.unwrap();
                let len = socket.read_u8().await.unwrap();
                let mut pass = vec![0; usize::from(len)];
                socket.read_exact(&mut pass).await.unwrap();
                assert_eq!(user, b"fixture%40user");
                assert_eq!(pass, b"pass%25word");
                socket.write_all(&[1, 0]).await.unwrap();
            }
            let mut header = [0; 4];
            socket.read_exact(&mut header).await.unwrap();
            assert_eq!(&header[..3], &[5, 1, 0]);
            match header[3] {
                1 => {
                    let mut ip = [0; 4];
                    socket.read_exact(&mut ip).await.unwrap();
                    assert_eq!(target, "1.1.1.1");
                    assert_eq!(ip, [1, 1, 1, 1]);
                }
                3 => {
                    let len = socket.read_u8().await.unwrap();
                    let mut domain = vec![0; usize::from(len)];
                    socket.read_exact(&mut domain).await.unwrap();
                    assert_eq!(domain, target.as_bytes());
                }
                other => panic!("unexpected SOCKS address type: {other}"),
            }
            assert_eq!(socket.read_u16().await.unwrap(), 443);
            socket.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await.unwrap();
            let tls = self.acceptor.accept(socket).await;
            if request.is_none() {
                assert!(tls.is_err(), "unexpected successful TLS handshake");
                return;
            }
            let mut tls = tls.unwrap();
            let mut bytes = Vec::new();
            while !bytes.ends_with(b"\r\n\r\n") {
                assert!(bytes.len() < 8192);
                bytes.push(tls.read_u8().await.unwrap());
            }
            let headers = String::from_utf8(bytes).unwrap();
            assert!(headers.starts_with(request.unwrap()), "{headers}");
            if target == "1.1.1.1" {
                assert!(
                    headers
                        .to_ascii_lowercase()
                        .contains("accept: application/dns-json\r\n")
                );
            }
            tls.write_all(response.as_bytes()).await.unwrap();
            tls.shutdown().await.unwrap();
        };
        let probe = async {
            match target {
                "api.telegram.org" => https(&client, DESTINATIONS[0].0, DESTINATIONS[0].1).await,
                "web.telegram.org" => https(&client, DESTINATIONS[1].0, DESTINATIONS[1].1).await,
                "1.1.1.1" => doh(&client).await,
                _ => panic!("unexpected target"),
            }
        };
        let (sample, ()) = timeout(LIMIT + std::time::Duration::from_secs(2), async {
            tokio::join!(probe, server)
        })
        .await
        .expect("loopback TLS fixture exceeded deadline");
        sample
    }
}

const GOOD_DNS: &str = r#"{"Status":0,"TC":false,"Question":[{"name":"api.telegram.org.","type":1}],"Answer":[{"name":"api.telegram.org.","type":1,"data":"192.0.2.1"}]}"#;
const HEAD: &str = "HEAD / HTTP/1.1\r\n";
const GET: &str = "GET /dns-query?name=api.telegram.org&type=A HTTP/1.1\r\n";

fn dns_response(status: &str, content_type: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[tokio::test]
async fn trusted_https_and_raw_socks_credentials() {
    let fixture = Fixture::new();
    for (status, code, outcome) in [
        ("204 No Content", 204, "ok"),
        ("407 Proxy Authentication Required", 407, "failed"),
    ] {
        let response = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        let s = fixture
            .exchange("api.telegram.org", Some(HEAD), &response, true, true)
            .await;
        assert_eq!((s.outcome, s.http_status), (outcome, Some(code)));
    }
}

#[tokio::test]
async fn redirects_are_observed_but_never_followed() {
    let fixture = Fixture::new();
    let response =
        "HTTP/1.1 302 Found\r\nLocation: https://web.telegram.org/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let s = fixture
        .exchange("api.telegram.org", Some(HEAD), response, true, false)
        .await;
    assert_eq!((s.outcome, s.http_status), ("ok", Some(302)));
}

#[tokio::test]
async fn untrusted_ca_and_wrong_hostname_fail_closed() {
    let fixture = Fixture::new();
    for (target, trusted) in [("api.telegram.org", false), ("web.telegram.org", true)] {
        let s = fixture.exchange(target, None, "", trusted, false).await;
        assert_eq!((s.outcome, s.http_status), ("failed", None));
    }
}

#[tokio::test]
async fn doh_validates_ip_tls_http_and_streamed_body() {
    let fixture = Fixture::new();
    let good = dns_response("200 OK", "application/dns-json; charset=utf-8", GOOD_DNS);
    let s = fixture.exchange("1.1.1.1", Some(GET), &good, true, false).await;
    assert_eq!((s.outcome, s.http_status, s.answer_count), ("ok", Some(200), Some(1)));
    let large = " ".repeat(MAX_DNS_BODY + 1);
    let cases = [
        (
            dns_response("503 Service Unavailable", "application/dns-json", GOOD_DNS),
            503,
        ),
        (dns_response("200 OK", "text/plain", GOOD_DNS), 200),
        (
            dns_response("200 OK", "application/dns-json", &GOOD_DNS.replace("192.0.2.1", "::1")),
            200,
        ),
        (dns_response("200 OK", "application/dns-json", &large), 200),
        (
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/dns-json\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:x}\r\n{}\r\n0\r\n\r\n",
                large.len(),
                large
            ),
            200,
        ),
    ];
    for (response, status) in cases {
        let s = fixture.exchange("1.1.1.1", Some(GET), &response, true, false).await;
        assert_eq!(
            (s.outcome, s.http_status, s.answer_count),
            ("failed", Some(status), None)
        );
    }
}
