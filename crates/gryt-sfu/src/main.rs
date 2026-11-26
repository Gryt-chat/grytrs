//! `gryt-sfu`: the SFU binary, configured from the environment like the Go one.

#[tokio::main]
async fn main() {
    let cfg = match gryt_sfu::config::Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Failed to load configuration: {e}");
            std::process::exit(1);
        }
    };
    let banner = format!("Gryt SFU v{}", gryt_sfu::VERSION);
    let border = "─".repeat(banner.chars().count() + 4);
    eprintln!("┌{border}┐\n│  {banner}  │\n└{border}┘");
    if let Err(e) = gryt_sfu::http::run(cfg).await {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
