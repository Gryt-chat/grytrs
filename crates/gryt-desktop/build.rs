include!("win_resource.rs");

fn main() {
    let icon = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir")).join("assets/gryt.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    println!("cargo:rerun-if-changed=win_resource.rs");
    embed_resource(&icon, "gryt-desktop.exe", &std::env::var("CARGO_PKG_VERSION").expect("version"));
}
