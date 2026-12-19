use std::time::Duration;

use gryt_image_worker::{storage::Store, worker};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("reencode") {
        std::process::exit(gryt_image_worker::jail::entry(args.get(1).map(String::as_str)));
    }
    let cfg = worker::Config::from_env();
    eprintln!("[ImageWorker] Starting v{}...", cfg.version);
    eprintln!("[ImageWorker] concurrency={}, pollMs={}", cfg.concurrency, cfg.poll_ms);
    if let Some(why) = gryt_image_worker::jail::unjailed_from_env() {
        eprintln!("[ImageWorker] WARNING: decoding uploads outside the image jail because {why}. Development only.");
    }
    let (poll, backfill) = (Duration::from_millis(cfg.poll_ms), Duration::from_millis(cfg.backfill_ms));
    let w = match worker::Worker::new(cfg, Store::from_env()) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("[ImageWorker] Fatal: {e}");
            std::process::exit(1);
        }
    };
    w.check_jails();
    if let Err(e) = w.serve_health() {
        eprintln!("[ImageWorker] Fatal: {e}");
        std::process::exit(1);
    }
    eprintln!("[ImageWorker] Polling started");
    let b = w.clone();
    std::thread::spawn(move || loop {
        b.backfill_colours();
        std::thread::sleep(backfill);
    });
    eprintln!("[ImageWorker] Colour backfill every {}ms", backfill.as_millis());
    let a = w.clone();
    std::thread::spawn(move || a.upgrade_avatar_thumbnails());
    loop {
        std::thread::sleep(poll);
        w.tick();
    }
}
