//! Draws Microsoft's Fluent colour emoji into one pack of 128 px AVIF.
//! Needs ImageMagick (`magick`) with AVIF on the PATH.
//! `cargo run --release -p gryt-desktop --example emoji_pack -- <fluentui-emoji checkout> <out.pack>`

use std::{fs, path::Path};

const PX: u32 = 128;
const FORMAT_AVIF: u8 = 1;
const TONES: [&str; 6] = ["Default", "Light", "Medium-Light", "Medium", "Medium-Dark", "Dark"];

fn key(codepoints: &str) -> String {
    codepoints
        .split_whitespace()
        .filter_map(|h| u32::from_str_radix(h, 16).ok().and_then(char::from_u32))
        .filter(|&c| c != '\u{FE0F}')
        .collect()
}

fn only_svg(dir: &Path) -> std::path::PathBuf {
    let mut svgs: Vec<_> = fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "svg")).collect();
    assert_eq!(svgs.len(), 1, "{}", dir.display());
    svgs.pop().unwrap()
}

fn draw(svg: &Path) -> Vec<u8> {
    let tree = resvg::usvg::Tree::from_data(&fs::read(svg).unwrap(), &Default::default()).unwrap();
    let mut pixmap = resvg::tiny_skia::Pixmap::new(PX, PX).unwrap();
    let scale = PX as f32 / tree.size().width().max(tree.size().height());
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    let dir = std::env::temp_dir().join(format!("emoji-pack-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let (png, avif) = (dir.join("e.png"), dir.join("e.avif"));
    let rgba: Vec<u8> = pixmap.pixels().iter().flat_map(|p| { let c = p.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect();
    image::save_buffer(&png, &rgba, PX, PX, image::ExtendedColorType::Rgba8).unwrap();
    let ok = std::process::Command::new("magick").arg(&png).args(["-quality", "60"]).arg(&avif).status().unwrap();
    assert!(ok.success(), "magick failed on {}", svg.display());
    fs::read(&avif).unwrap()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (src, out) = (Path::new(&args[1]).join("assets"), &args[2]);
    let mut jobs: Vec<(String, std::path::PathBuf)> = Vec::new();
    for entry in fs::read_dir(&src).unwrap().flatten() {
        let meta: serde_json::Value = serde_json::from_slice(&fs::read(entry.path().join("metadata.json")).unwrap()).unwrap();
        match meta["unicodeSkintones"].as_array() {
            Some(tones) => for (tone, cps) in TONES.iter().zip(tones) {
                jobs.push((key(cps.as_str().unwrap()), only_svg(&entry.path().join(tone).join("Color"))));
            },
            None => jobs.push((key(meta["unicode"].as_str().unwrap()), only_svg(&entry.path().join("Color")))),
        }
    }
    jobs.sort();
    jobs.dedup_by(|a, b| a.0 == b.0);
    let (mut index, mut blobs) = (Vec::new(), Vec::new());
    for (k, svg) in &jobs {
        let webp = draw(svg);
        index.push(k.len() as u8);
        index.extend_from_slice(k.as_bytes());
        index.extend_from_slice(&(blobs.len() as u32).to_le_bytes());
        index.extend_from_slice(&(webp.len() as u32).to_le_bytes());
        blobs.extend_from_slice(&webp);
    }
    let mut pack = b"GEMJ".to_vec();
    pack.extend_from_slice(&[1, FORMAT_AVIF]);
    pack.extend_from_slice(&(PX as u16).to_le_bytes());
    pack.extend_from_slice(&(jobs.len() as u32).to_le_bytes());
    pack.extend_from_slice(&index);
    pack.extend_from_slice(&blobs);
    fs::write(out, &pack).unwrap();
    println!("{} emoji, {} bytes", jobs.len(), pack.len());
}
