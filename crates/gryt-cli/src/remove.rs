use std::fs;
use std::io::{BufRead, Write};
use std::path::Path;
use std::process::Command;

use crate::config::{SHARED_STORAGE, Store, errno_text, go_quote};
use crate::docker;

pub const AUTO_UPDATE_ENV: &str = "/etc/default/gryt-auto-update";

pub fn run_cli(store: &Store, args: &[String]) -> i32 {
    let (mut id, mut yes) = (None, false);
    for arg in args {
        match arg.as_str() {
            "--yes" | "-y" => yes = true,
            a if a.starts_with('-') || id.is_some() => return usage(),
            a => id = Some(a),
        }
    }
    let Some(id) = id else { return usage() };
    let (profile_id, last) = match run(&mut std::io::stdout(), store, id, yes) {
        Ok(done) => done,
        Err(None) => {
            println!("\nThat isn't the server's id, so nothing was removed.");
            return 1;
        }
        Err(Some(e)) => {
            eprintln!("gryt: {e}");
            return 1;
        }
    };
    let listed = fs::read_to_string(AUTO_UPDATE_ENV).unwrap_or_default();
    if listed.contains(&format!("gryt-{profile_id} ")) {
        if last {
            println!("The nightly update timer is still installed. gryt pull --auto off removes it.");
        } else {
            println!("The nightly update timer still lists it. gryt pull --auto on refreshes the list.");
        }
    }
    if last {
        let tag = store.preferences().image_tag();
        println!("The images are still here, in case you make another server. To free the space:");
        println!("  docker image rm ghcr.io/gryt-chat/server:{tag} ghcr.io/gryt-chat/image-worker:{tag} ghcr.io/gryt-chat/sfu:{tag}");
    }
    0
}

/// The manager's remove: the same steps with nothing printed, and whether it was the last server.
pub fn quietly(store: &Store, id: &str) -> Result<bool, String> {
    run(&mut std::io::sink(), store, id, true).map(|(_, last)| last).map_err(|e| e.unwrap_or_default())
}

fn usage() -> i32 {
    eprintln!("usage: gryt remove <server-id> [--yes]");
    1
}

/// Ok((id, last)); Err(None) is a typed answer that wasn't the id.
fn run(out: &mut dyn Write, store: &Store, id: &str, yes: bool) -> Result<(String, bool), Option<String>> {
    let profiles = store.list().map_err(Some)?;
    let last = profiles.len() == 1;
    let Some(profile) = crate::start::find(profiles, id) else {
        return Err(Some(format!("server {} not found. Run gryt list to see the servers on this machine", go_quote(id))));
    };
    let dir = store.server_dir(&profile.id);
    let shared = store.shared_dir();

    let _ = writeln!(out, "This deletes {} for good:", profile.name);
    let _ = writeln!(out, "  its containers, gryt-{0} and gryt-{0}-image-worker", profile.id);
    let _ = writeln!(out, "  {}, which holds its database, its uploads and its settings", dir.display());
    if profile.storage_backend == SHARED_STORAGE && !last {
        let _ = writeln!(out, "  Its uploads in the shared object store stay, because other servers here use that store too.");
    }
    if last {
        let _ = writeln!(out, "It's the last server here, so the shared services go too:");
        let _ = writeln!(out, "  the voice server (gryt-sfu), the gryt network, and {}", shared.display());
        if store.uses_shared_store() {
            let _ = writeln!(out, "  the object store (gryt-minio) and every upload in it");
        }
    }
    let _ = writeln!(out);

    if !yes {
        let _ = write!(out, "Type {} to delete it: ", profile.id);
        let _ = out.flush();
        let mut answer = String::new();
        let read = std::io::stdin().lock().read_line(&mut answer);
        if read.is_err() || answer.trim() != profile.id {
            return Err(None);
        }
    }

    docker::available().map_err(|e| Some(format!("{e}. Nothing was removed")))?;
    let image = docker::inspect(&format!("gryt-{}", profile.id), "{{.Config.Image}}")
        .unwrap_or_else(|| format!("ghcr.io/gryt-chat/server:{}", store.preferences().image_tag()));

    if dir.join("compose.yaml").exists() {
        let _ = writeln!(out, "Removing the containers for {}.", profile.name);
        docker::compose(&dir, &["down", "--remove-orphans"])
            .map_err(|e| Some(format!("{e}. Its folder was left alone, so running this again is safe")))?;
    }
    let _ = writeln!(out, "Deleting {}.", dir.display());
    delete_folder(&dir, &image).map_err(Some)?;

    if last {
        if shared.join("compose.yaml").exists() {
            let _ = writeln!(out, "Removing the shared services.");
            docker::compose(&shared, &["down", "--remove-orphans", "--volumes"])
                .map_err(|e| Some(format!("{} is gone, but the shared services are not: {e}", profile.name)))?;
        }
        remove_all(&shared).map_err(Some)?;
        // Only when empty, as Go: preferences.json keeps them.
        let _ = fs::remove_dir(dir.parent().unwrap_or(&dir));
        let _ = fs::remove_dir(&store.root);
    }
    let _ = writeln!(out, "\nRemoved {}.", profile.name);
    Ok((profile.id, last))
}

/// os.RemoveAll: deletes all it can past a failure, and names the first path that failed.
fn remove_all(path: &Path) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("unlinkat {}: {}", path.display(), errno_text(&e));
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(failed(e)),
        Ok(m) if !m.is_dir() => return fs::remove_file(path).map_err(failed),
        Ok(_) => {}
    }
    let mut first = None;
    for entry in fs::read_dir(path).into_iter().flatten().flatten() {
        if let Err(e) = remove_all(&entry.path()) {
            first.get_or_insert(e);
        }
    }
    match fs::remove_dir(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(first.unwrap_or_else(|| failed(e))),
        _ => Ok(()),
    }
}

/// The data folder first, through a root container if this user can't, so a failure leaves
/// profile.json and the server still listed.
fn delete_folder(dir: &Path, image: &str) -> Result<(), String> {
    let data = dir.join("data");
    if remove_all(&data).is_err() {
        let parent = data.parent().unwrap_or(dir).to_string_lossy().to_string();
        let out = Command::new("docker")
            .args(["run", "--rm", "--user", "0:0", "--network", "none", "--volume"])
            .arg(format!("{parent}:/parent"))
            .args(["--entrypoint", "rm", image, "-rf", "/parent/data"])
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            let text = [out.stdout, out.stderr].concat();
            return Err(format!("deleting {} through docker: {}", data.display(), String::from_utf8_lossy(&text).trim()));
        }
    }
    remove_all(dir)
}
