use std::path::{Path, PathBuf};

fn c_files(dir: &Path) -> Vec<PathBuf> {
    let skip = ["opus_demo.c", "opus_compare.c", "repacketizer_demo.c", "opus_custom_demo.c"];
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "c") && !skip.iter().any(|s| p.ends_with(s)))
        .collect();
    files.sort();
    files
}

fn main() {
    println!("cargo::rustc-check-cfg=cfg(gryt_voice_linked)");
    println!("cargo::rustc-check-cfg=cfg(gryt_voice_ios_session)");
    println!("cargo::rerun-if-env-changed=GRYT_VOICE_SRC");
    let Some(root) = std::env::var_os("GRYT_VOICE_SRC").map(PathBuf::from) else { return };
    let opus = root.join("native/build/opus-src");
    if !opus.join("include/opus.h").is_file() {
        let ok = std::process::Command::new("sh").arg("native/opus/source.sh").current_dir(&root).status().is_ok_and(|s| s.success());
        assert!(ok, "native/opus/source.sh failed in {}", root.display());
    }
    println!("cargo::rerun-if-changed={}", root.join("native/core").display());
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let apple = os == "macos" || os == "ios";

    let mut c = cc::Build::new();
    c.std("c11").warnings(false).define("OPUS_BUILD", "1").define("USE_ALLOCA", "1").define("HAVE_LRINTF", "1").define("HAVE_LRINT", "1");
    if os == "android" {
        c.file(root.join("native/core/tls_android.c")).file("src/android_tls.c");
    }
    if os != "windows" {
        c.define("_DEFAULT_SOURCE", None);
    } else {
        c.define("_CRT_SECURE_NO_WARNINGS", None);
    }
    let includes: Vec<PathBuf> = ["include", "celt", "silk", "silk/float", "."].iter().map(|d| opus.join(d)).collect();
    c.includes(&includes);
    for f in ["voice", "net", "ws", "tls", "tls_apple", "tls_schannel", "seal", "engine", "effects", "jitter", "packet"] {
        c.file(root.join(format!("native/core/{f}.c")));
    }
    c.file(root.join("codec/opus/shim.c")).file(root.join("native/vendor/monocypher/monocypher.c"));
    for d in ["celt", "silk", "silk/float", "src"] {
        c.files(c_files(&opus.join(d)));
    }
    let tone = std::env::var_os("CARGO_FEATURE_TONE").is_some();
    match os.as_str() {
        _ if tone => {}
        "ios" => {
            println!("cargo::rustc-cfg=gryt_voice_ios_session");
            cc::Build::new().file(root.join("ios/device_ios.m")).includes(&includes).flag("-fobjc-arc").warnings(false).compile("gryt_voice_device");
        }
        "macos" => {
            c.file(root.join("native/core/device_vpio.c"));
        }
        _ => {
            c.file(root.join("native/core/device.c"));
        }
    }
    c.compile("gryt_voice");

    let mut frameworks = vec!["AudioToolbox", "CoreAudio", "CoreFoundation", "Network", "Security"];
    if os == "ios" {
        frameworks.extend(["AVFoundation", "Foundation"]);
    }
    if apple {
        for f in frameworks {
            println!("cargo::rustc-link-lib=framework={f}");
        }
    } else if os == "windows" {
        for l in ["ws2_32", "ole32", "winmm", "secur32"] {
            println!("cargo::rustc-link-lib={l}");
        }
    } else {
        let libs: &[&str] = if os == "android" { &["m", "dl"] } else { &["m", "dl", "pthread"] };
        for l in libs {
            println!("cargo::rustc-link-lib={l}");
        }
    }
    println!("cargo::rustc-cfg=gryt_voice_linked");
}
