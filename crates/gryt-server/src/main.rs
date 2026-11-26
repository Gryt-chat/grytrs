use gryt_server::{Config, serve};

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let cfg = Config::from_env();
    if let Some(e) = cfg.startup_error() {
        eprintln!("{e}");
        std::process::exit(1);
    }
    let db = gryt_server::db::open(&cfg.data_dir).inspect_err(|e| eprintln!("SQLite initialization failed: {e}")).ok();
    let listener = tokio::net::TcpListener::bind((cfg.host.as_str(), cfg.port)).await?;
    eprintln!("gryt-server listening on {}", listener.local_addr()?);
    tokio::select! {
        r = serve(listener, cfg, db) => r,
        _ = tokio::signal::ctrl_c() => Ok(()),
    }
}
