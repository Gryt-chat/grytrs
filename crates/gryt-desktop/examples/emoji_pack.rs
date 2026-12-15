// Needs `magick` with AVIF; flags are from jdecked/twemoji v15.1.0: cargo run --release -p gryt-desktop --example emoji_pack -- <fluentui-emoji> <twemoji> <out.pack>, or --add-flags <twemoji> <in.pack> <out.pack> to keep the rest

use std::{collections::BTreeMap, fs, path::{Path, PathBuf}};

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

fn only_svg(dir: &Path) -> PathBuf {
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

fn fluent(checkout: &Path) -> Vec<(String, PathBuf)> {
    let mut jobs = Vec::new();
    for entry in fs::read_dir(checkout.join("assets")).unwrap().flatten() {
        let meta: serde_json::Value = serde_json::from_slice(&fs::read(entry.path().join("metadata.json")).unwrap()).unwrap();
        match meta["unicodeSkintones"].as_array() {
            Some(tones) => for (tone, cps) in TONES.iter().zip(tones) {
                jobs.push((key(cps.as_str().unwrap()), only_svg(&entry.path().join(tone).join("Color"))));
            },
            None => jobs.push((key(meta["unicode"].as_str().unwrap()), only_svg(&entry.path().join("Color")))),
        }
    }
    jobs
}

fn flags(twemoji: &Path) -> Vec<(String, PathBuf)> {
    let regional = |h: &str| u32::from_str_radix(h, 16).is_ok_and(|c| (0x1F1E6..=0x1F1FF).contains(&c));
    let mut jobs = Vec::new();
    for svg in fs::read_dir(twemoji.join("assets").join("svg")).unwrap().flatten().map(|e| e.path()) {
        let name = svg.file_stem().unwrap().to_string_lossy().into_owned();
        let parts: Vec<&str> = name.split('-').collect();
        if (parts.len() == 2 && parts.iter().all(|h| regional(h))) || name.starts_with("1f3f4-e0067-e0062-") {
            jobs.push((key(&parts.join(" ")), svg));
        }
    }
    jobs
}

fn read(pack: &[u8]) -> BTreeMap<String, Vec<u8>> {
    assert!(&pack[..4] == b"GEMJ" && pack[4] == 1 && pack[5] == FORMAT_AVIF, "emoji pack");
    let u32_at = |i: usize| u32::from_le_bytes(pack[i..i + 4].try_into().unwrap()) as usize;
    let (count, mut at) = (u32_at(8), 12);
    let mut index = Vec::with_capacity(count);
    for _ in 0..count {
        let len = pack[at] as usize;
        index.push((String::from_utf8(pack[at + 1..at + 1 + len].to_vec()).unwrap(), u32_at(at + 1 + len), u32_at(at + 5 + len)));
        at += 9 + len;
    }
    index.into_iter().map(|(k, off, len)| (k, pack[at + off..at + off + len].to_vec())).collect()
}

fn write(out: &str, pictures: &BTreeMap<String, Vec<u8>>) {
    let (mut index, mut blobs) = (Vec::new(), Vec::new());
    for (k, avif) in pictures {
        index.push(k.len() as u8);
        index.extend_from_slice(k.as_bytes());
        index.extend_from_slice(&(blobs.len() as u32).to_le_bytes());
        index.extend_from_slice(&(avif.len() as u32).to_le_bytes());
        blobs.extend_from_slice(avif);
    }
    let mut pack = b"GEMJ".to_vec();
    pack.extend_from_slice(&[1, FORMAT_AVIF]);
    pack.extend_from_slice(&(PX as u16).to_le_bytes());
    pack.extend_from_slice(&(pictures.len() as u32).to_le_bytes());
    pack.extend_from_slice(&index);
    pack.extend_from_slice(&blobs);
    fs::write(out, &pack).unwrap();
    println!("{} emoji, {} bytes", pictures.len(), pack.len());
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut pictures, twemoji, out) = match args.as_slice() {
        [add, twemoji, from, out] if add == "--add-flags" => (read(&fs::read(from).unwrap()), twemoji, out),
        [fluentui, twemoji, out] => {
            let mut drawn = BTreeMap::new();
            for (k, svg) in fluent(Path::new(fluentui)) {
                drawn.entry(k).or_insert_with(|| draw(&svg));
            }
            (drawn, twemoji, out)
        }
        _ => panic!("usage: emoji_pack <fluentui-emoji> <twemoji> <out.pack> | --add-flags <twemoji> <in.pack> <out.pack>"),
    };
    let before = pictures.len();
    for (k, svg) in flags(Path::new(twemoji)) {
        pictures.entry(k).or_insert_with(|| draw(&svg));
    }
    println!("{} flags added", pictures.len() - before);
    write(out, &pictures);
}
