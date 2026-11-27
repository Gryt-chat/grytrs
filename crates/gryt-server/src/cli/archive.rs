//! `admin/archive.ts`: a whole DATA_DIR in one `tar.gz`, identity key included, made with the system `tar` as TS does.

use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

use super::consola;

const MANIFEST: &str = "gryt-export.json";
const DB_FILES: [&str; 3] = ["gryt.db", "gryt.db-wal", "gryt.db-shm"];

const USAGE: &str = "Move a whole server: database, identity key and uploads, in one file.

Usage:
  node dist/admin/archive.js export --out server.tar.gz
  node dist/admin/archive.js import --in server.tar.gz

Export works while the server runs. Import goes into an empty DATA_DIR,
with the server stopped. The identity key comes along, so members keep
trusting the server at its new address. That also means whoever holds
the file can be this server, so keep it as safe as DATA_DIR itself.";

/// `path.resolve`: absolute, with `.`, `..` and trailing slashes worked out on the text.
fn resolve(p: &Path) -> PathBuf {
    let mut out = std::env::current_dir().unwrap_or_default();
    for c in p.components() {
        match c {
            Component::ParentDir => drop(out.pop()),
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

fn data_dir() -> PathBuf {
    resolve(&super::data_dir())
}

fn tar(args: &[&std::ffi::OsStr]) -> Result<(), String> {
    let ok = Command::new("tar").args(args).stdin(Stdio::null()).stdout(Stdio::null()).status().is_ok_and(|s| s.success());
    let shown: Vec<_> = args.iter().map(|a| a.to_string_lossy()).collect();
    if ok { Ok(()) } else { Err(format!("Command failed: tar {}", shown.join(" "))) }
}

/// `exportServer`: `VACUUM INTO` takes the database as one snapshot, so it works while the server writes.
pub fn export(dir: &Path, out: &Path, server_version: &str) -> Result<(), String> {
    let db = dir.join("gryt.db");
    if !db.exists() {
        return Err(format!("No database at {}", db.display()));
    }
    let stage = std::env::temp_dir().join(format!("gryt-export-{}", crate::db::members::random_uuid()));
    // 0700 like mkdtemp: the staged copy holds every secret the server has.
    let mut b = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(&stage).map_err(|e| e.to_string())?;
    let done = (|| {
        let live = rusqlite::Connection::open(&db).map_err(|e| e.to_string())?;
        live.execute("VACUUM INTO ?", [stage.join("gryt.db").to_string_lossy()]).map_err(|e| e.to_string())?;
        drop(live);
        let manifest = json!({ "format": 1, "createdAt": crate::time::iso_now(), "serverVersion": server_version, "uploadsFolder": crate::storage::folder() });
        std::fs::write(stage.join(MANIFEST), serde_json::to_string_pretty(&manifest).unwrap() + "\n").map_err(|e| e.to_string())?;
        // Sorted by bytes, as libuv's scandir hands readdirSync its names.
        let mut rest: Vec<_> = std::fs::read_dir(dir).map_err(|e| e.to_string())?.filter_map(|e| e.ok().map(|e| e.file_name())).filter(|n| !DB_FILES.iter().any(|f| n == f)).collect();
        rest.sort_by(|a, b| a.as_encoded_bytes().cmp(b.as_encoded_bytes()));
        let out = resolve(out);
        let mut args: Vec<&std::ffi::OsStr> = vec!["-czf".as_ref(), out.as_os_str(), "-C".as_ref(), stage.as_os_str(), "gryt.db".as_ref(), MANIFEST.as_ref()];
        if !rest.is_empty() {
            args.extend(["-C".as_ref(), dir.as_os_str()]);
            args.extend(rest.iter().map(|n| n.as_os_str()));
        }
        tar(&args)
    })();
    let _ = std::fs::remove_dir_all(&stage);
    done
}

/// `importServer`: only into an empty DATA_DIR, renaming the uploads folder to the one this server reads.
pub fn import(dir: &Path, archive: &str) -> Result<Value, String> {
    if !Path::new(archive).exists() {
        return Err(format!("No file at {archive}"));
    }
    if std::fs::read_dir(dir).is_ok_and(|mut d| d.next().is_some()) {
        return Err(format!("{} is not empty. Import only into a fresh DATA_DIR, so nothing is overwritten.", dir.display()));
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    tar(&["-xzf".as_ref(), resolve(Path::new(archive)).as_os_str(), "-C".as_ref(), dir.as_os_str()])?;
    let path = dir.join(MANIFEST);
    if !path.exists() || !dir.join("gryt.db").exists() {
        return Err("That file isn't a Gryt server export.".into());
    }
    let manifest: Value = serde_json::from_str(&std::fs::read_to_string(&path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::remove_file(&path).map_err(|e| e.to_string())?;
    let here = crate::storage::folder();
    let Some(there) = manifest["uploadsFolder"].as_str() else { return Err("The \"path\" argument must be of type string.".into()) };
    if there != here && dir.join(there).exists() && !dir.join(&here).exists() {
        std::fs::rename(dir.join(there), dir.join(&here)).map_err(|e| e.to_string())?;
    }
    Ok(manifest)
}

/// A JSON value inside a JS template string.
fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "null".into(),
        Value::Object(_) => "[object Object]".into(),
        v => v.to_string(),
    }
}

pub fn main(args: &[String]) -> i32 {
    let Some(command) = args.first().filter(|_| !args.iter().any(|a| a == "--help" || a == "-h")) else {
        println!("{USAGE}");
        return if args.is_empty() { 2 } else { 0 };
    };
    let value = |flag: &str| {
        let at = args.iter().position(|a| a == flag)?;
        Some(crate::js::trim(args.get(at + 1)?)).filter(|v| !v.is_empty())
    };
    let done = match command.as_str() {
        "export" => value("--out").ok_or("export needs --out <file>".to_string()).and_then(|out| {
            let version = std::env::var("SERVER_VERSION").ok().filter(|v| !v.is_empty()).unwrap_or("unknown".into());
            export(&data_dir(), Path::new(out), &version)?;
            Ok(format!("Exported {} to {}", data_dir().display(), resolve(Path::new(out)).display()))
        }),
        "import" => value("--in").ok_or("import needs --in <file>".to_string()).and_then(|archive| {
            let m = import(&data_dir(), archive)?;
            Ok(format!("Imported a server exported {} (version {}) into {}", text(&m["createdAt"]), text(&m["serverVersion"]), data_dir().display()))
        }),
        c => Err(format!("Unknown command \"{c}\". Use export or import.")),
    };
    match done {
        Ok(m) => {
            consola::success(&m);
            0
        }
        Err(e) => {
            consola::error(&e);
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_works_on_the_text() {
        let cwd = std::env::current_dir().unwrap();
        assert_eq!(resolve(Path::new("a/./b/../c/")), cwd.join("a/c"));
        assert_eq!(resolve(Path::new("/x/../y")), cwd.ancestors().last().unwrap().join("y"));
    }

    #[test]
    fn export_then_import_carries_the_database_and_files() {
        let root = std::env::temp_dir().join(format!("gryt-archive-{}", crate::db::members::random_uuid()));
        let (src, dst) = (root.join("src"), root.join("dst"));
        let db = crate::db::open(&src).unwrap();
        db.execute("INSERT INTO audit_log (event_id, action, created_at) VALUES ('e', 'a', 'now')", []).unwrap();
        std::fs::write(src.join("server-identity-key.json"), "{}").unwrap();
        std::fs::create_dir(src.join("old-bucket")).unwrap();
        std::fs::write(src.join("old-bucket/f"), "x").unwrap();
        let out = root.join("s.tar.gz");
        export(&src, &out, "1.2.3").unwrap();
        drop(db);

        let mut m: Value = serde_json::from_str(&String::from_utf8(Command::new("tar").arg("-xzOf").arg(&out).arg(MANIFEST).output().unwrap().stdout).unwrap()).unwrap();
        assert_eq!((m["format"].clone(), m["serverVersion"].clone()), (json!(1), json!("1.2.3")));
        // Pretend it came from a server whose uploads lived under another name.
        m["uploadsFolder"] = "old-bucket".into();
        std::fs::create_dir_all(root.join("re")).unwrap();
        Command::new("tar").arg("-xzf").arg(&out).arg("-C").arg(root.join("re")).status().unwrap();
        std::fs::write(root.join("re").join(MANIFEST), m.to_string()).unwrap();
        let re = root.join("re.tar.gz");
        Command::new("tar").arg("-czf").arg(&re).arg("-C").arg(root.join("re")).arg(".").status().unwrap();

        import(&dst, re.to_str().unwrap()).unwrap();
        assert!(!dst.join(MANIFEST).exists());
        assert_eq!(std::fs::read_to_string(dst.join(crate::storage::folder()).join("f")).unwrap(), "x");
        assert!(dst.join("server-identity-key.json").exists());
        let n: i64 = crate::db::open(&dst).unwrap().query_row("SELECT count(*) FROM audit_log", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
        assert!(import(&dst, re.to_str().unwrap()).unwrap_err().contains("is not empty"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
