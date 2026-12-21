use std::cell::Cell;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::time::{Duration, Instant};

thread_local! {
    static DEADLINE: Cell<Option<Instant>> = const { Cell::new(None) };
}

// Every docker command run inside `f` on this thread shares one deadline, as a Go context would.
pub fn within<T>(limit: Duration, f: impl FnOnce() -> T) -> T {
    let before = DEADLINE.replace(Some(Instant::now() + limit));
    let out = f();
    DEADLINE.set(before);
    out
}

fn wait(child: &mut Child) -> std::io::Result<ExitStatus> {
    let Some(by) = DEADLINE.get() else { return child.wait() };
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if Instant::now() >= by {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "context deadline exceeded"));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut p) = pipe {
            let _ = p.read_to_end(&mut bytes);
        }
        bytes
    })
}

pub fn output(cmd: &mut Command) -> std::io::Result<Output> {
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let (out, err) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let status = wait(&mut child)?;
    Ok(Output { status, stdout: out.join().unwrap_or_default(), stderr: err.join().unwrap_or_default() })
}

pub struct Check {
    pub name: &'static str,
    pub ok: bool,
    pub detail: String,
    pub fix: String,
}

pub fn check(name: &'static str, ok: bool, detail: impl Into<String>, fix: impl Into<String>) -> Check {
    Check { name, ok, detail: detail.into(), fix: fix.into() }
}

pub fn probe(name: &str, args: &[&str]) -> bool {
    let child = Command::new(name).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    child.and_then(|mut c| wait(&mut c)).is_ok_and(|s| s.success())
}

pub fn look_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|dir| dir.join(name)).find(|p| is_executable(p))
}

fn is_executable(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        p.with_extension("exe").is_file()
    }
}

pub fn docker_checks() -> Vec<Check> {
    let linux = cfg!(target_os = "linux");
    let installed = match look_path("docker") {
        Some(path) => check("Docker installed", true, path.to_string_lossy(), ""),
        None => check(
            "Docker installed",
            false,
            "no docker on PATH",
            if linux {
                "Install Docker Engine: https://docs.docker.com/engine/install/"
            } else {
                "Install Docker Desktop: https://docs.docker.com/desktop/"
            },
        ),
    };
    let compose = if probe("docker", &["compose", "version"]) {
        check("Compose plugin", true, "available", "")
    } else {
        check(
            "Compose plugin",
            false,
            "docker compose is not available",
            "Install the Compose plugin: https://docs.docker.com/compose/install/",
        )
    };
    let daemon = if probe("docker", &["info"]) {
        check("Docker daemon", true, "running", "")
    } else {
        let fix = if linux { "Start it: sudo systemctl start docker" } else { "Open Docker Desktop and wait for it to finish starting" };
        check("Docker daemon", false, "installed, but not running", fix)
    };
    vec![installed, compose, daemon]
}

pub fn available() -> Result<(), String> {
    match docker_checks().into_iter().find(|c| !c.ok) {
        None => Ok(()),
        Some(c) if c.fix.is_empty() => Err(c.detail),
        Some(c) => Err(format!("{}. {}", c.detail, c.fix)),
    }
}

pub fn inspect(name: &str, format: &str) -> Option<String> {
    let out = output(Command::new("docker").args(["inspect", "-f", format, name])).ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !text.is_empty()).then_some(text)
}

pub fn running(name: &str) -> bool {
    inspect(name, "{{.State.Running}}").as_deref() == Some("true")
}

pub fn container_env(name: &str, key: &str) -> String {
    let format = "{{range .Config.Env}}{{println .}}{{end}}";
    let out = output(Command::new("docker").args(["inspect", "--format", format, name]));
    let Some(all) = out.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned()) else {
        return String::new();
    };
    let prefix = format!("{key}=");
    all.lines().find_map(|l| l.trim().strip_prefix(&prefix).map(String::from)).unwrap_or_default()
}

fn compose_args(dir: &Path, args: &[&str]) -> Vec<String> {
    let dir = dir.to_string_lossy();
    let mut all = vec!["compose".into(), "--project-directory".into(), dir.to_string(), "--file".into(), format!("{dir}/compose.yaml")];
    all.extend(args.iter().map(|a| a.to_string()));
    all
}

pub fn compose(dir: &Path, args: &[&str]) -> Result<(), String> {
    let (mut reader, writer) = std::io::pipe().map_err(|e| e.to_string())?;
    let mut cmd = Command::new("docker");
    cmd.args(compose_args(dir, args)).stdin(Stdio::null());
    cmd.stdout(writer.try_clone().map_err(|e| e.to_string())?).stderr(writer);
    let mut child = cmd.spawn().map_err(|e| format!("docker compose: {e}"))?;
    drop(cmd);
    let read = std::thread::spawn(move || {
        let mut output = String::new();
        let _ = reader.read_to_string(&mut output);
        output
    });
    let status = wait(&mut child).map_err(|e| format!("docker compose: {e}"))?;
    let output = read.join().unwrap_or_default();
    if status.success() {
        return Ok(());
    }
    Err(format!("docker compose: {}", compose_reason(&output, &exit_text(status))))
}

pub fn compose_stream(dir: &Path, arg: &str) -> Result<(), String> {
    let _ = std::io::Write::flush(&mut std::io::stdout());
    let status = Command::new("docker")
        .args(compose_args(dir, &[arg]))
        .stdout(std::io::stdout())
        .stderr(std::io::stdout())
        .status()
        .map_err(|e| format!("docker compose {arg}: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("docker compose {arg}: {}", exit_text(status))) }
}

pub fn exit_text(status: std::process::ExitStatus) -> String {
    #[cfg(unix)]
    if let Some(sig) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return format!("signal: {sig}");
    }
    format!("exit status {}", status.code().unwrap_or(-1))
}

fn compose_reason(output: &str, fallback: &str) -> String {
    let lines: Vec<&str> = output.trim().split('\n').map(str::trim).collect();
    let error = lines.iter().rev().find(|l| {
        let lower = l.to_lowercase();
        !l.is_empty() && ["error", "failed", "cannot", "no such"].iter().any(|w| lower.contains(w))
    });
    match error.or_else(|| lines.iter().rev().find(|l| !l.is_empty())) {
        Some(line) => line.to_string(),
        None => fallback.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reason_prefers_the_error_line() {
        assert_eq!(compose_reason("Container a Creating\nError: boom\nbye\n", "x"), "Error: boom");
        assert_eq!(compose_reason("a\n b \n\n", "x"), "b");
        assert_eq!(compose_reason("  ", "exit status 1"), "exit status 1");
    }

    #[cfg(unix)]
    #[test]
    fn a_command_past_its_deadline_is_killed() {
        let at = Instant::now();
        let out = within(Duration::from_millis(200), || output(Command::new("sleep").arg("5")));
        assert_eq!(out.unwrap_err().kind(), std::io::ErrorKind::TimedOut);
        assert!(at.elapsed() < Duration::from_secs(2));
        assert!(DEADLINE.get().is_none());
        let echoed = output(Command::new("echo").arg("hi")).unwrap();
        assert_eq!(String::from_utf8_lossy(&echoed.stdout), "hi\n");
    }
}
