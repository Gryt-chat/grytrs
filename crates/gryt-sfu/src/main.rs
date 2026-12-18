use gryt_sfu::log;

#[tokio::main]
async fn main() {
    let cfg = match gryt_sfu::config::Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            log!("Failed to load configuration: {e}");
            std::process::exit(1);
        }
    };
    log::set_debug(cfg.debug);
    let banner = format!("Gryt SFU v{}", gryt_sfu::VERSION);
    let border = "─".repeat(banner.chars().count() + 4);
    log!("┌{border}┐");
    log!("│  {banner}  │");
    log!("└{border}┘");
    log!("📊 Configuration: Port={}, Debug={}, VerboseLog={}", cfg.port, cfg.debug, cfg.verbose_log);
    if cfg.debug {
        log!("🔍 Debug mode enabled - detailed logging active");
    }
    if cfg.verbose_log {
        log!("📝 Verbose logging enabled");
    }
    log::watch_memory();
    if let Err(e) = gryt_sfu::http::run(cfg).await {
        log!("{e}");
        std::process::exit(1);
    }
}
