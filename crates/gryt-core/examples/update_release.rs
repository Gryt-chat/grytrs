use gryt_core::{update_check as uc, update_sign as us};
use rand_core::RngCore as _;
use std::path::Path;

const USAGE: &str = "usage:
  update_release keygen <key file>
  update_release pubkey <key file>
  update_release manifest <zip> <version> <mac|win|linux|cli-<os>-<arch>> <key file> <out dir>";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args.as_slice() {
        ["keygen", key] => keygen(Path::new(key)),
        ["pubkey", key] => read_key(Path::new(key)).map(|k| print_public(&k)),
        ["manifest", zip, version, platform, key, out] => manifest(Path::new(zip), version, platform, Path::new(key), Path::new(out)),
        _ => Err(USAGE.to_string()),
    };
    if let Err(e) = done {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn keygen(path: &Path) -> Result<(), String> {
    if path.exists() {
        return Err(format!("{} exists; refusing to replace a signing key", path.display()));
    }
    let mut secret = [0u8; 32];
    rand_core::OsRng.fill_bytes(&mut secret);
    std::fs::write(path, secret).map_err(|e| e.to_string())?;
    print_public(&secret);
    Ok(())
}

fn read_key(path: &Path) -> Result<[u8; 32], String> {
    std::fs::read(path).map_err(|e| e.to_string())?.try_into().map_err(|_| "a key file holds exactly 32 bytes".to_string())
}

fn print_public(secret: &[u8; 32]) {
    let bytes: Vec<String> = us::public_key(secret).iter().map(|b| format!("0x{b:02x}")).collect();
    println!("[{}]", bytes.join(", "));
}

fn manifest(zip: &Path, version: &str, platform: &str, key: &Path, out: &Path) -> Result<(), String> {
    let name = match platform {
        "mac" => uc::MAC_MANIFEST.to_string(),
        "win" => uc::WIN_MANIFEST.to_string(),
        "linux" => uc::LINUX_MANIFEST.to_string(),
        // gryt update in gryt-cli reads latest-cli-<os>-<arch>-rs.yml from the release.
        p if p.starts_with("cli-") => format!("latest-{p}-rs.yml"),
        _ => return Err(USAGE.to_string()),
    };
    let secret = read_key(key)?;
    if !us::KEYS.contains(&us::public_key(&secret)) {
        return Err("this key isn't one the app trusts (update_sign::KEYS)".into());
    }
    let bytes = std::fs::read(zip).map_err(|e| e.to_string())?;
    let zip_name = zip.file_name().and_then(|n| n.to_str()).ok_or("the zip needs a plain file name")?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_millis() as i64;
    let yml = uc::write_manifest(version, zip_name, &bytes, &gryt_core::js::iso_string(now));
    std::fs::write(out.join(&name), &yml).map_err(|e| e.to_string())?;
    std::fs::write(out.join(us::sig_name(&name)), us::sign(yml.as_bytes(), &secret)).map_err(|e| e.to_string())?;
    println!("{name} and {} for {zip_name}", us::sig_name(&name));
    Ok(())
}
