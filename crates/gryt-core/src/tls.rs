use std::sync::{Arc, OnceLock};

use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest, handshake::client::Response};
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream};

pub type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub fn client_config() -> Arc<rustls::ClientConfig> {
    static CONFIG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    CONFIG.get_or_init(|| Arc::new(build())).clone()
}

pub async fn ws_connect<R: IntoClientRequest + Unpin>(request: R, nodelay: bool) -> tungstenite::Result<(Ws, Response)> {
    let request = request.into_client_request()?;
    let uri = request.uri();
    let host = uri.host().ok_or(tungstenite::Error::Url(tungstenite::error::UrlError::NoHostName))?;
    let port = uri.port_u16().unwrap_or(if uri.scheme_str() == Some("wss") { 443 } else { 80 });
    let socket = crate::dial::connect(host.trim_start_matches('[').trim_end_matches(']'), port).await?;
    socket.set_nodelay(nodelay)?;
    tokio_tungstenite::client_async_tls_with_config(request, socket, None, Some(Connector::Rustls(client_config()))).await
}

#[cfg(not(target_os = "android"))]
fn build() -> rustls::ClientConfig {
    use rustls_platform_verifier::BuilderVerifierExt;
    // Fails only on a Linux box with no CA store at all.
    match rustls::ClientConfig::builder().with_platform_verifier() {
        Ok(b) => b.with_no_client_auth(),
        Err(_) => bundled(),
    }
}

// Android's verifier needs a JNI init that the C shim in android/core doesn't do.
#[cfg(target_os = "android")]
fn build() -> rustls::ClientConfig {
    bundled()
}

fn bundled() -> rustls::ClientConfig {
    let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    rustls::ClientConfig::builder().with_root_certificates(roots).with_no_client_auth()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_client_shares_one_config() {
        assert!(Arc::ptr_eq(&client_config(), &client_config()));
        assert!(client_config().alpn_protocols.is_empty());
        assert!(bundled().alpn_protocols.is_empty());
    }

    #[tokio::test]
    async fn plain_ws_still_connects_through_the_connector() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let _ = tokio_tungstenite::accept_async(tcp).await;
        });
        assert!(ws_connect(format!("ws://127.0.0.1:{port}/"), true).await.is_ok());
    }

    // A throwaway self-signed localhost cert, made for this test only.
    const CERT: &str = "MIIBczCCARqgAwIBAgIUNv/vPpl9JHwBiW+TNh8NXzgUdVUwCgYIKoZIzj0EAwIwFDESMBAGA1UEAwwJbG9jYWxob3N0MCAXDTI2MTIyMDIyMDc1M1oYDzIxMjYxMTI2MjIwNzUzWjAUMRIwEAYDVQQDDAlsb2NhbGhvc3QwWTATBgcqhkjOPQIBBggqhkjOPQMBBwNCAAR3QMObHeXBh79Zwv2/mcp9fBmeVHu6tOvuqBzrjYYNWBQdaoqmDlbwTawrTNgLF7G1N8zVmX/htc3jtTsBVzDyo0gwRjAdBgNVHQ4EFgQUl9GgXgNqYhLDM2TWUs1DfqHu4PEwDwYDVR0TAQH/BAUwAwEB/zAUBgNVHREEDTALgglsb2NhbGhvc3QwCgYIKoZIzj0EAwIDRwAwRAIgA3mBeAqLWEpdaVOcUSHDFzIh0zjswcEYS2PghQ+9mdgCIEsDLlKm5Gjb+UCwmD9lEPZ1iEnH4F4NBPEO/IXnRCzL";
    const KEY: &str = "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgAeO6vF1hVUaNd6rYgF8OY39WHDpTTeJz//PUhk7A8eGhRANCAAR3QMObHeXBh79Zwv2/mcp9fBmeVHu6tOvuqBzrjYYNWBQdaoqmDlbwTawrTNgLF7G1N8zVmX/htc3jtTsBVzDy";

    #[tokio::test]
    async fn wss_to_a_cert_nobody_trusts_fails_on_the_certificate() {
        use base64::Engine;
        let b64 = base64::engine::general_purpose::STANDARD;
        let cert = rustls::pki_types::CertificateDer::from(b64.decode(CERT).unwrap());
        let key = rustls::pki_types::PrivatePkcs8KeyDer::from(b64.decode(KEY).unwrap());
        let server = rustls::ServerConfig::builder().with_no_client_auth().with_single_cert(vec![cert], key.into()).unwrap();
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(server));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let _ = acceptor.accept(tcp).await;
        });
        let err = ws_connect(format!("wss://localhost:{port}/"), true).await.unwrap_err().to_string();
        assert!(err.contains("certificate"), "{err}");
    }
}
