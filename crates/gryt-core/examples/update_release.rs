use gryt_core::{noise_program as np, server_program as sp, update_check as uc, update_sign as us};
use rand_core::RngCore as _;
use std::path::Path;

const USAGE: &str = "usage:
  update_release keygen <key file>
  update_release pubkey <key file>
  update_release manifest <zip> <version> <mac|win|linux|cli-<os>-<arch>> <key file> <out dir> [the same as .tar.xz] [the setup .exe]
  update_release server <folder with the programs> <version> <mac-arm64|win-x64|linux-x64> <beta|latest> <key file> <out dir>
  update_release noise <the library> <version> <mac-arm64|win-x64|linux-x64|linux-arm64> <key file> <out dir>";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args.as_slice() {
        ["keygen", key] => keygen(Path::new(key)),
        ["pubkey", key] => read_key(Path::new(key)).map(|k| print_public(&k)),
        ["manifest", zip, version, platform, key, out, xz @ ..] if xz.len() < 3 => manifest(&[&[*zip], xz].concat(), version, platform, Path::new(key), Path::new(out)),
        ["server", dir, version, platform, channel, key, out] => server(Path::new(dir), version, platform, *channel == "beta", Path::new(key), Path::new(out)),
        ["noise", library, version, platform, key, out] => noise(Path::new(library), version, platform, Path::new(key), Path::new(out)),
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

fn trusted_key(path: &Path) -> Result<[u8; 32], String> {
    let secret = read_key(path)?;
    us::KEYS.contains(&us::public_key(&secret)).then_some(secret).ok_or_else(|| "this key isn't one the app trusts (update_sign::KEYS)".into())
}

// Writes each program packed, and the signed list under the name a client on this channel asks for. A stable version is the beta one too.
fn server(dir: &Path, version: &str, platform: &str, beta: bool, key: &Path, out: &Path) -> Result<(), String> {
    let secret = trusted_key(key)?;
    let mut files: Vec<_> = std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    files.sort();
    let mut parts = Vec::new();
    for file in files {
        parts.push(packed(&file, version, platform, out)?);
    }
    let sealed = sp::seal(&sp::Manifest { version: version.into(), parts }, &secret);
    if platform.starts_with("win") == cfg!(windows) {
        sp::open(sealed.as_bytes())?;
    }
    for beta in [true, false].into_iter().filter(|b| *b || !beta) {
        std::fs::write(out.join(sp::manifest_asset(platform, beta)), &sealed).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn packed(file: &Path, version: &str, platform: &str, out: &Path) -> Result<sp::Part, String> {
    let name = file.file_name().and_then(|n| n.to_str()).ok_or("a plain file name")?;
    let at = format!("{name}-{version}-{platform}.z");
    let (part, packed) = sp::pack(name, &at, &std::fs::read(file).map_err(|e| e.to_string())?);
    std::fs::write(out.join(&at), packed).map_err(|e| e.to_string())?;
    println!("{at}: {} of {} bytes", part.size, part.raw_size);
    Ok(part)
}

// Run on the platform it's for, so the list is opened the way the app there will.
fn noise(library: &Path, version: &str, platform: &str, key: &Path, out: &Path) -> Result<(), String> {
    if np::PLATFORM != Some(platform) {
        return Err(format!("this computer isn't {platform}"));
    }
    let secret = trusted_key(key)?;
    let sealed = np::seal(&sp::Manifest { version: version.into(), parts: vec![packed(library, version, platform, out)?] }, &secret);
    np::open(sealed.as_bytes())?;
    std::fs::write(out.join(np::manifest_asset(platform)), sealed).map_err(|e| e.to_string())
}

fn print_public(secret: &[u8; 32]) {
    let bytes: Vec<String> = us::public_key(secret).iter().map(|b| format!("0x{b:02x}")).collect();
    println!("[{}]", bytes.join(", "));
}

fn manifest(files: &[&str], version: &str, platform: &str, key: &Path, out: &Path) -> Result<(), String> {
    let name = match platform {
        "mac" => uc::MAC_MANIFEST.to_string(),
        "win" => uc::WIN_MANIFEST.to_string(),
        "linux" => uc::LINUX_MANIFEST.to_string(),
        // gryt update in gryt-cli reads latest-cli-<os>-<arch>-rs.yml from the release.
        p if p.starts_with("cli-") => format!("latest-{p}-rs.yml"),
        _ => return Err(USAGE.to_string()),
    };
    let secret = trusted_key(key)?;
    let mut read = Vec::new();
    for file in files.iter().map(Path::new) {
        read.push((file.file_name().and_then(|n| n.to_str()).ok_or("a package needs a plain file name")?, std::fs::read(file).map_err(|e| e.to_string())?));
    }
    let listed: Vec<(&str, &[u8])> = read.iter().map(|(name, bytes)| (*name, bytes.as_slice())).collect();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_millis() as i64;
    let yml = uc::write_manifest(version, &listed, &gryt_core::js::iso_string(now));
    std::fs::write(out.join(&name), &yml).map_err(|e| e.to_string())?;
    std::fs::write(out.join(us::sig_name(&name)), us::sign(yml.as_bytes(), &secret)).map_err(|e| e.to_string())?;
    println!("{name} and {} for {}", us::sig_name(&name), files.join(" and "));
    Ok(())
}
