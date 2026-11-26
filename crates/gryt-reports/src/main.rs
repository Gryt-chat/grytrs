//! `gryt-reports`: the reports binary, configured from the environment like the TS service.

async fn shutdown() {
    #[cfg(unix)]
    if let Ok(mut term) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => eprintln!("[reports] SIGINT, shutting down"),
            _ = term.recv() => eprintln!("[reports] SIGTERM, shutting down"),
        }
        return;
    }
    let _ = tokio::signal::ctrl_c().await;
    eprintln!("[reports] SIGINT, shutting down");
}

#[tokio::main]
async fn main() {
    let cfg = match gryt_reports::config::Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[reports] Failed to start {e}");
            std::process::exit(1);
        }
    };
    tokio::spawn(async {
        shutdown().await;
        std::process::exit(0);
    });
    if let Err(e) = gryt_reports::http::run(cfg).await {
        eprintln!("[reports] Failed to start {e}");
        std::process::exit(1);
    }
}
