#[cfg(target_os = "linux")]
mod probe;

fn main() {
    #[cfg(target_os = "linux")]
    {
        let args = std::env::args().skip(1).filter(|a| a != "probe").collect();
        if let Err(e) = probe::run(args) {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
    #[cfg(not(target_os = "linux"))]
    eprintln!("this runs on Linux only");
}
