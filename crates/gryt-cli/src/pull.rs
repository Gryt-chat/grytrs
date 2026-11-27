use std::io::Write;
use std::time::Duration;

use crate::config::{Profile, Store, go_quote};
use crate::docker::{self, inspect};
use crate::{fatal, updater};

pub fn run_cli(store: &Store, args: &[String]) -> i32 {
    if let Some(i) = args.iter().position(|a| a == "--auto") {
        return run_auto(store, args.get(i + 1).map_or("", String::as_str));
    }
    let (mut id, mut force, mut shared) = (None, false, false);
    for arg in args {
        match arg.as_str() {
            "--force" | "-f" => force = true,
            "--shared" => shared = true,
            a if a.starts_with('-') || id.is_some() => return usage(),
            a => id = Some(a),
        }
    }
    if shared == id.is_some() {
        return usage();
    }
    let result = docker::available().and_then(|()| match id {
        Some(id) => run_server(store, id, force),
        None => run_shared(store),
    });
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("gryt: {e}");
            1
        }
    }
}

fn usage() -> i32 {
    eprintln!("usage: gryt pull <server-id> [--force]  |  gryt pull --shared  |  gryt pull --auto on|off|status");
    1
}

fn running(name: &str) -> bool {
    inspect(name, "{{.State.Running}}").as_deref() == Some("true")
}

fn container_env(name: &str, key: &str) -> String {
    let format = "{{range .Config.Env}}{{println .}}{{end}}";
    let out = std::process::Command::new("docker").args(["inspect", "--format", format, name]).output();
    let Some(all) = out.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned()) else {
        return String::new();
    };
    let prefix = format!("{key}=");
    all.lines().find_map(|l| l.trim().strip_prefix(&prefix).map(String::from)).unwrap_or_default()
}

fn run_server(store: &Store, id: &str, force: bool) -> Result<(), String> {
    let Some(mut profile) = crate::start::find(store.list()?, id) else {
        return Err(format!("server {} not found. Run gryt list to see the servers on this machine", go_quote(id)));
    };
    let container = format!("gryt-{}", profile.id);
    if !running(&container) {
        return Err(format!("{} is not running, so there is nothing to recreate. Start it from gryt and run this again", profile.name));
    }
    let before = container_env(&container, "SERVER_VERSION");
    let prefs = store.preferences();
    let tag = prefs.image_tag();
    let reference = inspect(&container, "{{.Config.Image}}").unwrap_or_default();
    let name = &profile.name;
    if force {
        println!("Pulling the {tag} images for {name} without checking for a newer release.");
    } else if !reference.is_empty() && reference != format!("ghcr.io/gryt-chat/server:{tag}") {
        println!("{name} runs {reference}, and this machine's channel points at {tag}. Pulling.");
    } else if before.is_empty() {
        println!("{name} reports no version, so there is no telling whether it is behind. Pulling.");
    } else {
        let newest = updater::latest_server_release(prefs.is_beta(), Duration::from_secs(20 * 60)).map_err(|e| {
            format!("could not ask GitHub which server release is newest: {e}. Run gryt pull {} --force to pull without checking", profile.id)
        })?;
        if !updater::newer(&before, &newest) {
            println!("{name} runs {before}, which is the newest server release. Nothing to pull.");
            println!("Run gryt pull {} --force to pull the {tag} images anyway.", profile.id);
            return Ok(());
        }
        println!("{name} runs {before}. The newest release is {}.", newest.strip_prefix('v').unwrap_or(&newest));
    }

    let dir = store.server_dir(&profile.id);
    if let Ok(Some(settled)) = store.settle_storage(profile.clone()) {
        profile = settled;
    }
    store.write_compose(&profile)?;
    let name = &profile.name;

    println!("\nPulling the {tag} images for the server and its image worker.");
    if let Err(e) = docker::compose_stream(&dir, "pull") {
        let was = if before.is_empty() { "the image it started on" } else { &before };
        println!("\nNothing was recreated. {name} is still running {was}.");
        println!("Run gryt pull {} again once the registry answers.", profile.id);
        return Err(e);
    }
    println!("\nRecreating {name}.");
    if let Err(e) = docker::compose(&dir, &["up", "--detach", "--remove-orphans"]) {
        println!("\nThe images are on this machine, but {name} did not come back up and may be stopped.");
        println!("Run gryt pull {} again to retry it. The images are here already, so it will be quick.", profile.id);
        return Err(e);
    }
    println!();
    println!("{}", versions(&profile, tag, &before, &container_env(&container, "SERVER_VERSION")));
    if running("gryt-sfu") {
        println!("The voice server is shared by every server here and was left alone. gryt pull --shared moves it.");
    }
    Ok(())
}

fn versions(p: &Profile, tag: &str, before: &str, after: &str) -> String {
    let name = &p.name;
    if after.is_empty() {
        format!("{name} is back up. Its image reports no version, so there is nothing to compare.")
    } else if before == after {
        format!("{name} is back up on the {tag} image and still reports {after}.")
    } else if before.is_empty() {
        format!("{name} now runs {after}.")
    } else {
        format!("{name}: {before} → {after}.")
    }
}

fn short(image: &str) -> &str {
    let image = image.strip_prefix("sha256:").unwrap_or(image);
    image.get(..12).unwrap_or(image)
}

fn run_shared(store: &Store) -> Result<(), String> {
    if !running("gryt-sfu") {
        return Err("the shared voice server is not running, so there is nothing to recreate. Start it from gryt and run this again".into());
    }
    let dir = store.shared_dir();
    store.write_shared_compose()?;
    let before = inspect("gryt-sfu", "{{.Image}}").unwrap_or_default();
    println!("Pulling the {} images for the voice server and the object store.", store.preferences().image_tag());
    println!("Anything that has moved is recreated, which interrupts voice on every server here.");
    if let Err(e) = docker::compose_stream(&dir, "pull") {
        println!("\nNothing was recreated. Voice and uploads are still up on the images they had.");
        println!("Run gryt pull --shared again once the registry answers.");
        return Err(e);
    }
    println!("\nRecreating the shared services whose images moved.");
    if let Err(e) = docker::compose(&dir, &["up", "--detach", "--remove-orphans"]) {
        println!("\nThe shared services did not come back. Voice and uploads are down for every server here.");
        println!("Run gryt pull --shared again to retry it. The images are here already, so it will be quick.");
        return Err(e);
    }
    let after = inspect("gryt-sfu", "{{.Image}}").unwrap_or_default();
    println!();
    if before == after {
        println!("The shared services are up. Their images had not moved, so nothing was replaced.");
    } else {
        println!("The voice server is on a new image: {} → {}.", short(&before), short(&after));
    }
    Ok(())
}

const TIMER_UNIT: &str = "gryt-auto-update.timer";
const INSTALL_URL: &str = "https://raw.githubusercontent.com/Gryt-chat/gryt/main/ops/deploy/auto-update/install.sh";

fn run_auto(store: &Store, mode: &str) -> i32 {
    if !cfg!(target_os = "linux") {
        eprintln!("gryt: pull --auto needs systemd, so it only runs on Linux");
        return 1;
    }
    match mode {
        "status" => {
            let out = std::process::Command::new("systemctl").args(["is-enabled", TIMER_UNIT]).output();
            let text = out.map(|o| [o.stdout, o.stderr].concat()).unwrap_or_default();
            print!("{TIMER_UNIT}: {}", String::from_utf8_lossy(&text));
            0
        }
        "off" => {
            println!("Removing the nightly update timer.");
            shell(&format!("curl -fsSL {INSTALL_URL} | sudo bash -s -- --uninstall"))
        }
        "on" => {
            let profiles = store.list().unwrap_or_else(|e| fatal(e));
            for p in &profiles {
                store.write_compose(p).unwrap_or_else(|e| fatal(e));
            }
            let mut containers = vec!["gryt-sfu".to_string()];
            for p in &profiles {
                containers.push(format!("gryt-{}", p.id));
                containers.push(format!("gryt-{}-image-worker", p.id));
            }
            println!("Watching {} container(s): {}", containers.len(), containers.join(", "));
            let env = format!("GRYT_STACKS=\nGRYT_CONTAINERS={}\n", containers.join(" "));
            let tee = std::process::Command::new("sudo")
                .args(["tee", crate::remove::AUTO_UPDATE_ENV])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .and_then(|mut child| {
                    child.stdin.take().map(|mut s| s.write_all(env.as_bytes()));
                    child.wait_with_output()
                });
            match tee {
                Ok(o) if o.status.success() => shell(&format!("curl -fsSL {INSTALL_URL} | sudo bash")),
                Ok(o) => {
                    eprintln!("{}", String::from_utf8_lossy(&[o.stdout, o.stderr].concat()));
                    eprintln!("gryt: {}", docker::exit_text(o.status));
                    1
                }
                Err(e) => {
                    eprintln!("\ngryt: {e}");
                    1
                }
            }
        }
        _ => {
            eprintln!("usage: gryt pull --auto on|off|status");
            1
        }
    }
}

fn shell(line: &str) -> i32 {
    match std::process::Command::new("bash").args(["-c", line]).status() {
        Ok(s) if s.success() => 0,
        Ok(s) => {
            eprintln!("gryt: {}", docker::exit_text(s));
            1
        }
        Err(e) => {
            eprintln!("gryt: {e}");
            1
        }
    }
}
