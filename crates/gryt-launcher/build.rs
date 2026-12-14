include!("../gryt-desktop/win_resource.rs");

fn main() {
    let desktop = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir")).join("../gryt-desktop");
    let manifest = desktop.join("Cargo.toml");
    for watched in [desktop.join("assets/gryt.ico"), desktop.join("win_resource.rs"), manifest.clone()] {
        println!("cargo:rerun-if-changed={}", watched.display());
    }
    // The setup is this exe, so it carries the app's version rather than the launcher crate's.
    let text = std::fs::read_to_string(&manifest).expect("gryt-desktop's Cargo.toml");
    let version = text.lines().find_map(|l| l.strip_prefix("version = \"")?.strip_suffix('"')).expect("gryt-desktop's version");
    embed_resource(&desktop.join("assets/gryt.ico"), "GrytRS.exe", version);
}
