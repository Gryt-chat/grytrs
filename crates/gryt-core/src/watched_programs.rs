//! "Programs you add", from `processWatcher.ts` and `watchedPrograms.tsx`: the programs somebody
//! listed, which of them are running, and the line servers are told while one is.

use serde_json::{json, Value};

/// Global store keys, as Gryt's `gryt-global.json` has them.
pub const CONSENT_KEY: &str = "processScanConsent";
pub const LIST_KEY: &str = "watchedPrograms";

pub const INTERVAL_MS: u64 = 10_000;
pub const MAX_WATCHED: usize = 32;

pub const SECTION_TITLE: &str = "What you\u{2019}re playing";
pub const TITLE: &str = "Programs you add";
pub const ASK: &str = "For games that don\u{2019}t report themselves, like CS2. Allow it, then add the game.";
pub const HOW_IT_WORKS: &str = "How this works";
pub const HOW_1: &str = "Gryt reads which programs are running on this machine, every ten seconds, and checks them against a list you pick.";
pub const HOW_2: &str = "That list of running programs never leaves this machine. Other people only ever see the name of something you added yourself. If you add nothing, Gryt doesn\u{2019}t look at all.";
pub const ALLOW: &str = "Allow";
pub const ON_TEXT: &str = "List a program and Gryt says its name under yours while it\u{2019}s running, instead of the line above. Nothing else you have open is looked at or sent anywhere.";
pub const RUNNING: &str = "running";
pub const REMOVE: &str = "Remove";
pub const PICK_LABEL: &str = "Something you have open";
pub const PICK_PLACEHOLDER: &str = "Pick a program";
pub const LOOKING: &str = "Looking\u{2026}";
pub const CALL_IT: &str = "Call it";
pub const CALL_IT_PLACEHOLDER: &str = "Factorio";
pub const LABEL_MAX: usize = 80;
pub const ADD: &str = "Add";
pub const REFRESH: &str = "Refresh";
pub const NOTHING: &str = "Nothing came back. Start the program first, then Refresh.";
pub const STOP: &str = "Stop and forget";
pub const STOP_TEXT: &str = "Stops the checking and clears the list.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Watched {
    pub r#match: String,
    pub name: String,
}

/// `normaliseExecutable`: the last path segment, `.exe` off, lowercased.
pub fn normalise_executable(raw: &str) -> String {
    let trimmed = raw.trim().replace('\\', "/");
    let base = trimmed.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    strip_exe(base).to_lowercase()
}

fn strip_exe(name: &str) -> &str {
    match name.len().checked_sub(4) {
        Some(at) if name.is_char_boundary(at) && name[at..].eq_ignore_ascii_case(".exe") => &name[..at],
        _ => name,
    }
}

/// The label a program gets when nobody typed one: `Factorio.exe` becomes `Factorio`.
pub fn default_name(picked: &str) -> String {
    strip_exe(picked.trim()).to_string()
}

/// `matchWatched`: the watched names that are running, in list order, one per executable.
pub fn match_watched(running: &[String], watched: &[Watched]) -> Vec<String> {
    let open: std::collections::HashSet<String> = running.iter().map(|r| normalise_executable(r)).filter(|k| !k.is_empty()).collect();
    let mut seen = std::collections::HashSet::new();
    let mut names = Vec::new();
    for entry in watched {
        let key = normalise_executable(&entry.r#match);
        if key.is_empty() || !open.contains(&key) || !seen.insert(key) {
            continue;
        }
        let name = if entry.name.trim().is_empty() { entry.r#match.trim() } else { entry.name.trim() };
        if !name.is_empty() {
            names.push(name.to_string());
        }
    }
    names
}

fn cut(s: &str, max: usize) -> String {
    s.chars().take(max).collect::<String>().trim().to_string()
}

/// `readWatchList`: off disk, so anything malformed makes the list shorter rather than failing.
pub fn read_watch_list(value: Option<&Value>) -> Vec<Watched> {
    let Some(entries) = value.and_then(Value::as_array) else { return Vec::new() };
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for entry in entries {
        let Some(m) = entry.get("match").and_then(Value::as_str).map(|m| cut(m.trim(), 120)).filter(|m| !m.is_empty()) else { continue };
        let key = normalise_executable(&m);
        if key.is_empty() || !seen.insert(key) {
            continue;
        }
        let name = entry.get("name").and_then(Value::as_str).map(|n| cut(n.trim(), 80)).unwrap_or_default();
        out.push(Watched { name: if name.is_empty() { m.clone() } else { name }, r#match: m });
        if out.len() >= MAX_WATCHED {
            break;
        }
    }
    out
}

pub fn to_json(list: &[Watched]) -> Value {
    Value::Array(list.iter().map(|w| json!({ "match": w.r#match, "name": w.name })).collect())
}

/// Chromium and Electron helpers, `HELPER` in `processWatcher.ts`: somebody picking wants Discord,
/// not "Discord Helper (Renderer)".
fn is_helper(name: &str) -> bool {
    let lower = name.to_lowercase();
    if ["(renderer)", "(plugin)", "(gpu)"].iter().any(|p| lower.contains(p)) {
        return true;
    }
    ["helper", "renderer", "plugin", "gpu", "crashpad"].iter().any(|word| {
        lower.match_indices(word).any(|(at, _)| {
            let before = lower[..at].chars().next_back().is_some_and(char::is_whitespace);
            let after = lower[at + word.len()..].chars().next().is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
            before && after
        })
    })
}

const WINDOWS_NOISE: [&str; 22] = [
    "svchost", "dllhost", "conhost", "runtimebroker", "sihost", "taskhostw", "csrss", "wininit", "winlogon", "services", "lsass", "smss",
    "fontdrvhost", "dwm", "ctfmon", "searchhost", "shellexperiencehost", "backgroundtaskhost", "registry", "memory compression",
    "system idle process", "system",
];

/// `listRunningPrograms` on Windows: what a person might have opened, one per executable,
/// spelled as Windows spells it and sorted without regard to case.
pub fn programs_for_picking(running: &[String]) -> Vec<String> {
    let mut seen = std::collections::HashMap::new();
    for raw in running {
        let name = raw.replace('\\', "/").rsplit('/').next().unwrap_or("").to_string();
        if is_helper(&name) || WINDOWS_NOISE.contains(&normalise_executable(&name).as_str()) {
            continue;
        }
        let key = normalise_executable(&name);
        if !key.is_empty() {
            seen.entry(key).or_insert(name);
        }
    }
    let mut out: Vec<String> = seen.into_values().collect();
    out.sort_by_key(|n| n.to_lowercase());
    out
}

/// `effectiveActivity`: a game's card first, then the first watched program running, then the
/// line somebody typed.
pub fn effective_activity(card: Option<&str>, playing: &[String], typed: &str) -> String {
    card.map(String::from).or_else(|| playing.first().cloned()).unwrap_or_else(|| typed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(m: &str, n: &str) -> Watched {
        Watched { r#match: m.into(), name: n.into() }
    }

    #[test]
    fn executables_normalise_as_gryt_does() {
        assert_eq!(normalise_executable("  C:\\Games\\Factorio\\bin\\Factorio.EXE "), "factorio");
        assert_eq!(normalise_executable("/usr/games/factorio"), "factorio");
        assert_eq!(normalise_executable(""), "");
        assert_eq!(default_name("cs2.exe"), "cs2");
        assert_eq!(default_name("Notepad"), "Notepad");
    }

    #[test]
    fn matches_come_in_list_order_once_each() {
        let running = vec!["explorer.exe".into(), "Factorio.exe".into(), "cs2.exe".into()];
        let watched = [w("cs2.exe", "Counter-Strike 2"), w("factorio", "Factorio"), w("Factorio.exe", "Twice"), w("hl2.exe", "Half-Life 2")];
        assert_eq!(match_watched(&running, &watched), vec!["Counter-Strike 2", "Factorio"]);
        assert_eq!(match_watched(&running, &[w("cs2.exe", " ")]), vec!["cs2.exe"]);
    }

    #[test]
    fn a_stored_list_is_checked() {
        let raw = json!([{ "match": "cs2.exe", "name": "CS2" }, { "match": 4 }, { "match": "CS2" }, { "match": "factorio.exe" }, "junk"]);
        assert_eq!(read_watch_list(Some(&raw)), vec![w("cs2.exe", "CS2"), w("factorio.exe", "factorio.exe")]);
        assert_eq!(read_watch_list(Some(&json!({ "match": "x" }))), Vec::new());
        let many = Value::Array((0..40).map(|i| json!({ "match": format!("p{i}") })).collect());
        assert_eq!(read_watch_list(Some(&many)).len(), MAX_WATCHED);
        assert_eq!(read_watch_list(Some(&to_json(&[w("a.exe", "A")]))), vec![w("a.exe", "A")]);
    }

    #[test]
    fn the_picker_leaves_out_helpers_and_service_hosts() {
        let running: Vec<String> =
            ["svchost.exe", "Discord.exe", "Discord.exe", "Discord Helper (Renderer).exe", "Code Helper.exe", "zed.exe", "steamwebhelper.exe", "Bf6.exe"]
                .map(String::from)
                .to_vec();
        assert_eq!(programs_for_picking(&running), vec!["Bf6.exe", "Discord.exe", "steamwebhelper.exe", "zed.exe"]);
    }

    #[test]
    fn the_line_sent_prefers_a_card_then_a_program() {
        assert_eq!(effective_activity(Some("Factorio"), &["CS2".into()], "afk"), "Factorio");
        assert_eq!(effective_activity(None, &["CS2".into()], "afk"), "CS2");
        assert_eq!(effective_activity(None, &[], "afk"), "afk");
    }
}
