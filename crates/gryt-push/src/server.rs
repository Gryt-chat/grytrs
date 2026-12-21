use std::convert::Infallible;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::Instant;

use crate::app::{App, REQUEST_TIMEOUT};

const DAY: i64 = 86_400_000;

fn builder() -> http1::Builder {
    let mut b = http1::Builder::new();
    b.timer(TokioTimer::new()).header_read_timeout(REQUEST_TIMEOUT).max_buf_size(16 * 1024).max_headers(2000).half_close(true);
    b
}

#[derive(Default)]
struct Started {
    at: Option<Instant>,
    busy: bool,
}

struct Clocked<S> {
    io: S,
    started: Arc<Mutex<Started>>,
}

impl<S: AsyncRead + Unpin> AsyncRead for Clocked<S> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let r = Pin::new(&mut self.io).poll_read(cx, buf);
        if buf.filled().len() > before {
            let mut s = self.started.lock().unwrap_or_else(|p| p.into_inner());
            if !s.busy && s.at.is_none() {
                s.at = Some(Instant::now());
            }
        }
        r
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Clocked<S> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.io).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

fn idle_cutoff(now: i64, idle_days: u64) -> i64 {
    // IDLE_DAYS=0 means never prune; as a cutoff it would forget every device.
    if idle_days == 0 {
        return i64::MIN;
    }
    now.saturating_sub(i64::try_from(idle_days).unwrap_or(i64::MAX).saturating_mul(DAY))
}

pub fn housekeeping(app: &App) {
    app.prune();
    let before = idle_cutoff(crate::now_ms(), app.cfg.idle_days);
    match app.store.prune_idle(before) {
        Ok(0) => {}
        Ok(n) => crate::log::info(&format!("forgot {n} idle devices")),
        Err(e) => crate::log::warn(&format!("pruning idle devices failed {e}")),
    }
}

pub async fn serve(listener: tokio::net::TcpListener, app: Arc<App>, metrics: bool) {
    let mut delay = Duration::from_millis(50);
    loop {
        let (stream, peer) = match listener.accept().await {
            Ok(connection) => connection,
            Err(error) => {
                crate::log::warn(&format!("accept failed: {error}"));
                tokio::time::sleep(delay).await;
                delay = (delay * 2).min(Duration::from_secs(5));
                continue;
            }
        };
        delay = Duration::from_millis(50);
        let app = app.clone();
        let started = Arc::new(Mutex::new(Started::default()));
        let io = Clocked { io: stream, started: started.clone() };
        tokio::spawn(async move {
            let svc = service_fn(move |req| {
                let (app, started) = (app.clone(), started.clone());
                async move {
                    if metrics {
                        return Ok::<_, Infallible>(crate::metrics::handle(&app.store, &req, crate::now_ms()));
                    }
                    let at = {
                        let mut s = started.lock().unwrap_or_else(|p| p.into_inner());
                        s.busy = true;
                        s.at.take().unwrap_or_else(Instant::now)
                    };
                    let res = app.handle(req, peer, at + REQUEST_TIMEOUT).await;
                    *started.lock().unwrap_or_else(|p| p.into_inner()) = Started::default();
                    Ok::<_, Infallible>(res)
                }
            });
            let _ = builder().serve_connection(TokioIo::new(io), svc).await;
        });
    }
}

pub async fn run(app: Arc<App>) -> std::io::Result<()> {
    let cfg = &app.cfg;
    let listener = tokio::net::TcpListener::bind((cfg.host.as_str(), cfg.port)).await?;
    housekeeping(&app);
    let keeper = app.clone();
    tokio::spawn(async move {
        let mut every = tokio::time::interval(Duration::from_secs(600));
        every.tick().await;
        loop {
            every.tick().await;
            housekeeping(&keeper);
        }
    });
    let platforms = [app.has_ios().then_some("ios"), app.has_android().then_some("android")].into_iter().flatten().collect::<Vec<_>>().join(", ");
    let platforms = if platforms.is_empty() { "none".into() } else { platforms };
    let devices = app.store.count().unwrap_or(0);
    crate::log::info(&format!("push {} on {}:{}, platforms: {platforms}, devices: {devices}", cfg.version, cfg.host, cfg.port));
    #[cfg(unix)]
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    #[cfg(windows)]
    let mut term = tokio::signal::windows::ctrl_close()?;
    if cfg.metrics_port != 0 {
        let metrics = tokio::net::TcpListener::bind((cfg.host.as_str(), cfg.metrics_port)).await?;
        crate::log::info(&format!("metrics on {}:{}", cfg.host, cfg.metrics_port));
        tokio::spawn(serve(metrics, app.clone(), true));
    }
    tokio::select! {
        _ = serve(listener, app.clone(), false) => {}
        _ = tokio::signal::ctrl_c() => {}
        _ = term.recv() => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_huge_idle_days_prunes_nothing() {
        assert_eq!(super::idle_cutoff(1_000, 1), 1_000 - 86_400_000);
        assert_eq!(super::idle_cutoff(1_000, 0), i64::MIN);
        assert_eq!(super::idle_cutoff(1_000, 1_000_000_000_000), 1_000 - i64::MAX);
        assert_eq!(super::idle_cutoff(i64::MIN + 5, u64::MAX), i64::MIN);
    }
}
