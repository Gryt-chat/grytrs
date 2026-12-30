#[cfg(target_os = "linux")]
mod probe;

fn main() {
    #[cfg(target_os = "linux")]
    {
        let mut args: Vec<String> = std::env::args().skip(1).collect();
        if args.first().is_some_and(|a| a == "probe") {
            args.remove(0);
            if let Err(e) = probe::run(args) {
                eprintln!("{e}");
                std::process::exit(1);
            }
            return;
        }
        std::process::exit(gryt_browser::host::run());
    }
    #[cfg(not(target_os = "linux"))]
    eprintln!("this runs on Linux only");
}
