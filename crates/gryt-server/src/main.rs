use gryt_server::{Config, serve};

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let cfg = Config::from_env();
    let listener = tokio::net::TcpListener::bind((cfg.host.as_str(), cfg.port)).await?;
    eprintln!("gryt-server listening on {}", listener.local_addr()?);
    tokio::select! {
        r = serve(listener, cfg) => r,
        _ = tokio::signal::ctrl_c() => Ok(()),
    }
}
