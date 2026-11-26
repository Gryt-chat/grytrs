//! The two listeners from `cmd/sfu/main.go`: the public port (health, the client WebSocket) and
//! the control port, where Gryt servers register. shortcut: the WebSocket upgrades come with the
//! signalling slice; until then an upgrade gets the plain-HTTP answer.

use std::convert::Infallible;
use std::sync::Arc;

use bytes::Bytes;
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::header::{HeaderValue, CONTENT_TYPE};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;

use crate::config::Config;

pub type Res = Response<Full<Bytes>>;

fn text(status: StatusCode, content_type: &'static str, body: String) -> Res {
    let mut res = Response::new(Full::new(Bytes::from(body)));
    *res.status_mut() = status;
    res.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    res
}

/// `time.Now().Format(time.RFC3339)`. shortcut: in UTC, where Go writes the machine's zone.
fn rfc3339_now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem / 60 % 60, rem % 60)
}

fn health() -> Res {
    let ts = rfc3339_now();
    let (status, body) = if crate::readiness::is_ready() {
        (StatusCode::OK, format!(r#"{{"status":"healthy","service":"sfu","version":"{}","timestamp":"{ts}"}}"#, crate::VERSION))
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, format!(r#"{{"status":"starting","detail":"verifying UDP connectivity","service":"sfu","version":"{}","timestamp":"{ts}"}}"#, crate::VERSION))
    };
    let mut res = text(status, "application/json", body);
    res.headers_mut().insert("access-control-allow-origin", HeaderValue::from_static("*"));
    res
}

async fn public(cfg: Arc<Config>, req: Request<Incoming>) -> Res {
    match req.uri().path() {
        "/health" => health(),
        // Registration is the control port's; this port is published.
        "/server" => {
            eprintln!("🚫 Refused server registration on the public port — pointed it at {}", cfg.control_port);
            let mut res = text(StatusCode::FORBIDDEN, "text/plain", format!("Server registration is not served on this port. Point SFU_WS_HOST at port {}.\n", cfg.control_port));
            res.headers_mut().insert("x-gryt-control-port", HeaderValue::from(cfg.control_port));
            res
        }
        _ => text(StatusCode::BAD_REQUEST, "text/plain", "This endpoint only accepts WebSocket connections. Use /health for health checks.".into()),
    }
}

async fn control(req: Request<Incoming>) -> Res {
    match req.uri().path() {
        "/server" => text(StatusCode::BAD_REQUEST, "text/plain", "This endpoint only accepts WebSocket connections.".into()),
        // Go's default mux.
        _ => {
            let mut res = text(StatusCode::NOT_FOUND, "text/plain; charset=utf-8", "404 page not found\n".into());
            res.headers_mut().insert("x-content-type-options", HeaderValue::from_static("nosniff"));
            res
        }
    }
}

async fn serve<F, Fut>(listener: tokio::net::TcpListener, handler: F)
where
    F: Fn(Request<Incoming>) -> Fut + Clone + Send + 'static,
    Fut: std::future::Future<Output = Res> + Send,
{
    while let Ok((stream, _)) = listener.accept().await {
        let handler = handler.clone();
        tokio::spawn(async move {
            let svc = service_fn(move |req| {
                let handler = handler.clone();
                async move { Ok::<_, Infallible>(handler(req).await) }
            });
            let _ = http1::Builder::new().serve_connection(TokioIo::new(stream), svc).with_upgrades().await;
        });
    }
}

/// Binds both ports; a control port that can't be taken is fatal, as in Go.
pub async fn run(cfg: Config) -> std::io::Result<()> {
    let cfg = Arc::new(cfg);
    let control_addr = if cfg.control_host.is_empty() { format!("0.0.0.0:{}", cfg.control_port) } else { format!("{}:{}", cfg.control_host, cfg.control_port) };
    let control_listener = tokio::net::TcpListener::bind(&control_addr).await.map_err(|e| {
        let hint = if cfg.control_host.is_empty() { "Set SFU_CONTROL_PORT to a free port".to_string() } else { "Set SFU_CONTROL_PORT to a free port, or SFU_CONTROL_HOST to an address this machine has".into() };
        std::io::Error::new(e.kind(), format!("❌ Cannot take server registration on {control_addr}: {e}. {hint}"))
    })?;
    crate::readiness::verify(&cfg.stun_servers, cfg.disable_stun);
    eprintln!("🔐 Server registration on {control_addr} (container-only; do not publish this port)");
    tokio::spawn(serve(control_listener, control));
    let public_listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{}", cfg.port)).await?;
    eprintln!("🚀 SFU listening on port {}", cfg.port);
    let c = cfg.clone();
    serve(public_listener, move |req| public(c.clone(), req)).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn timestamps_are_rfc3339() {
        let t = super::rfc3339_now();
        assert_eq!((t.len(), &t[4..5], &t[10..11], &t[19..]), (20, "-", "T", "Z"));
    }
}
