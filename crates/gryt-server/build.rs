//! libopus for the Discord bridge, built from the release tarball and hash that
//! `packages/voice/native/opus/` pins. `GRYT_OPUS_TARBALL` points at a copy already downloaded.

use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

const OPUS: &str = "1.5.2";
const SHA: &str = "65c1d2f78b9f2fb20082c38cbe47c951ad5839345876e46941612ee87f9a7ce1";

/// The `.c` files a `NAME = a.c \` list in one of libopus's `*_sources.mk` names.
fn sources(mk: &Path, names: &[&str]) -> Vec<String> {
    let text = std::fs::read_to_string(mk).unwrap();
    let mut out = vec![];
    let mut taking = false;
    for line in text.lines() {
        if let Some((name, _)) = line.split_once(" =") {
            taking = names.contains(&name.trim());
        }
        if taking {
            out.extend(line.split_whitespace().filter(|w| w.ends_with(".c")).map(String::from));
            taking = line.trim_end().ends_with('\\');
        }
    }
    out
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=GRYT_OPUS_TARBALL");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let src = out.join(format!("opus-{OPUS}"));
    if !src.join("include/opus.h").exists() {
        let tarball = std::env::var("GRYT_OPUS_TARBALL").map(PathBuf::from).unwrap_or_else(|_| {
            let t = out.join("opus.tar.gz");
            let url = format!("https://downloads.xiph.org/releases/opus/opus-{OPUS}.tar.gz");
            let ok = Command::new("curl").args(["-sSfL", "-o"]).arg(&t).arg(&url).status().is_ok_and(|s| s.success());
            assert!(ok, "downloading {url} failed; set GRYT_OPUS_TARBALL to a copy of it");
            t
        });
        let got: String = Sha256::digest(std::fs::read(&tarball).unwrap()).iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(got, SHA, "{} is not the pinned libopus {OPUS}", tarball.display());
        assert!(Command::new("tar").arg("xzf").arg(&tarball).arg("-C").arg(&out).status().is_ok_and(|s| s.success()), "unpacking libopus failed");
    }
    let mut files = vec![];
    for (mk, names) in [("celt_sources.mk", &["CELT_SOURCES"][..]), ("silk_sources.mk", &["SILK_SOURCES", "SILK_SOURCES_FLOAT"]), ("opus_sources.mk", &["OPUS_SOURCES", "OPUS_SOURCES_FLOAT"])] {
        files.extend(sources(&src.join(mk), names).into_iter().map(|f| src.join(f)));
    }
    let mut build = cc::Build::new();
    for dir in ["include", "celt", "silk", "silk/float", "src"] {
        build.include(src.join(dir));
    }
    // Float, generic C and no fused multiply-add, as the WASM build is, so both make the same packets.
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    build.files(files).define("OPUS_BUILD", None).define(if msvc { "USE_ALLOCA" } else { "VAR_ARRAYS" }, None).define("HAVE_LRINTF", "1").define("HAVE_LRINT", "1");
    build.flag_if_supported("-ffp-contract=off").warnings(false).compile("opus");
}
