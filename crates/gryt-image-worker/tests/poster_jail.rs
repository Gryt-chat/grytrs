#![cfg(unix)]
use std::io::Cursor;
use std::time::Duration;

use gryt_image_worker::jail;

fn picture(format: image::ImageFormat) -> Vec<u8> {
    let mut b = Vec::new();
    image::RgbImage::new(640, 360).write_to(&mut Cursor::new(&mut b), format).unwrap();
    b
}

fn run_jailed_side(input: &[u8]) -> jail::RunResult {
    let dir = jail::TempDir::new("gryt-poster-test-").unwrap();
    let path = dir.0.join("frame");
    std::fs::write(&path, input).unwrap();
    let args = ["reencode".to_string(), "poster".to_string()];
    jail::run(env!("CARGO_BIN_EXE_gryt-image-worker").as_ref(), &args, &path, Duration::from_secs(30), 1 << 22).unwrap()
}

#[test]
fn the_poster_is_made_by_the_jailed_side() {
    let ok = run_jailed_side(&picture(image::ImageFormat::Png));
    assert_eq!(ok.code, Some(0), "{}", ok.stderr);
    assert_eq!(image::load_from_memory(&ok.stdout).unwrap().width(), 320);
    assert_eq!(run_jailed_side(&picture(image::ImageFormat::Gif)).code, Some(1));
}

#[test]
fn no_jail_means_no_poster_unless_unjailed_is_allowed() {
    let png = picture(image::ImageFormat::Png);
    let refused = jail::poster_in_jail(&png, None, false).unwrap_err();
    assert!(!refused.refused, "{}", refused.reason);
    assert!(jail::poster_in_jail(&png, None, true).ok().unwrap().starts_with(&[0xff, 0xd8, 0xff]));
}
