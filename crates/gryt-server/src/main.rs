use gryt_server::{Config, serve};

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = gryt_server::cli::run(&args) {
        std::process::exit(code);
    }
    if args.first().is_some_and(|a| a == "host") {
        let code = tokio::select! {
            code = tokio::task::spawn_blocking(move || gryt_server::host::main(&args[1..])) => code.unwrap_or(1),
            _ = tokio::signal::ctrl_c() => 0,
            _ = terminated() => 0,
        };
        gryt_server::host::shut_down();
        std::process::exit(code);
    }
    let mut cfg = Config::from_env();
    if let Some(e) = cfg.startup_error() {
        eprintln!("{e}");
        std::process::exit(1);
    }
    if let Some(why) = gryt_image_worker::jail::unjailed_from_env() {
        eprintln!("WARNING: picture uploads are decoded in this process, outside the image jail, because {why}. Development only.");
    }
    let db = gryt_server::db::open(&cfg.data_dir).inspect_err(|e| eprintln!("SQLite initialization failed: {e}")).ok();
    match gryt_server::auth::server_key::ServerKey::load(&cfg.data_dir) {
        Ok(k) => eprintln!("Server identity key ready ({})", k.key_id),
        Err(e) => eprintln!("Server identity initialization failed: {e}"),
    }
    let listener = tokio::net::TcpListener::bind((cfg.host.as_str(), cfg.port)).await?;
    eprintln!("gryt-server listening on {}", listener.local_addr()?);
    let mut browser = gryt_server::browser_process::Browser::prepare(&mut cfg, listener.local_addr()?.port()).unwrap_or_else(|e| {
        eprintln!("The shared browser is off: {e}");
        vec![]
    });
    browser.iter_mut().for_each(|b| b.start());
    let r = tokio::select! {
        r = serve(listener, cfg, db) => r,
        _ = tokio::signal::ctrl_c() => Ok(()),
        _ = terminated() => Ok(()),
    };
    // At the same time, as each can take a while to save.
    let stopping: Vec<_> = browser.into_iter().map(|mut b| tokio::task::spawn_blocking(move || b.stop())).collect();
    for s in stopping {
        let _ = s.await;
    }
    gryt_server::mdns::stop().await;
    r
}

async fn terminated() {
    #[cfg(unix)]
    if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        s.recv().await;
        return;
    }
    std::future::pending::<()>().await
}
