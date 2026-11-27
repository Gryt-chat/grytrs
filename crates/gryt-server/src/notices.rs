//! `server:notice`: `socket/utils/{clientNotices,outdatedClient}.ts`. A kind and values, never a sentence.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use serde_json::json;

use crate::http::State;

/// 1.6.6 through 1.6.24 shipped a Windows updater that can't install anything.
const FIRST_WORKING_WINDOWS_UPDATER: [u64; 3] = [1, 6, 25];
const REMINDER_INTERVAL_MS: i64 = 24 * 60 * 60 * 1000;

/// A restart forgets who was told, as the TS map does.
static REMINDED_AT: LazyLock<Mutex<HashMap<String, i64>>> = LazyLock::new(Default::default);

/// `parseDesktopClient`: Electron's default user agent, Windows or not, and `gryt-chat/x.y.z`.
fn desktop_client(user_agent: Option<&str>) -> Option<(bool, &str)> {
    let ua = user_agent.filter(|u| u.contains("Electron/"))?;
    let version = ua.match_indices("gryt-chat/").find_map(|(i, m)| {
        let rest = &ua[i + m.len()..];
        let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
        let mut parts = rest[..end].splitn(4, '.');
        let lens: Vec<usize> = parts.by_ref().take(3).map(str::len).collect();
        (lens.len() == 3 && lens.iter().all(|n| *n > 0)).then(|| &rest[..lens.iter().sum::<usize>() + 2])
    })?;
    Some((ua.contains("Windows NT"), version))
}

fn numbers(v: &str) -> Vec<u64> {
    v.split('.').map(|n| n.parse().unwrap_or(u64::MAX)).collect()
}

/// `isPlainVersion`: a notice failing it is dropped, not sent without the field.
fn plain_version(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    parts.len() == 3 && parts.iter().all(|p| (1..=4).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))
}

/// `remindOutdatedWindowsClient`: their sockets only, at most once a day per person.
pub(crate) fn remind_outdated_windows_client(state: &State, user_agent: Option<&str>, server_user_id: &str) {
    let Some((true, version)) = desktop_client(user_agent) else { return };
    if numbers(version).as_slice() >= &FIRST_WORKING_WINDOWS_UPDATER[..] {
        return;
    }
    let now = crate::time::now_ms();
    {
        let mut reminded = REMINDED_AT.lock().unwrap();
        if reminded.get(server_user_id).is_some_and(|last| now - last < REMINDER_INTERVAL_MS) {
            return;
        }
        reminded.insert(server_user_id.to_string(), now);
    }
    if !plain_version(version) {
        return eprintln!("[notice] Refusing to send a malformed outdated_client notice");
    }
    for s in crate::dm::sockets_of(state, server_user_id) {
        s.emit("server:notice", json!({ "kind": "outdated_client", "version": version }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_version_as_the_ts_regex_does() {
        let ua = |s| desktop_client(Some(s));
        assert_eq!(ua("Mozilla (Windows NT 10.0) gryt-chat/1.6.10 Electron/30"), Some((true, "1.6.10")));
        assert_eq!(ua("gryt-chat/1.6 gryt-chat/2.0.1.7 Electron/30"), Some((false, "2.0.1")));
        assert_eq!(ua("gryt-chat/1.6.10 Chrome"), None);
        assert_eq!(ua("gryt-chat/1..2 Electron/"), None);
        assert!(plain_version("1.6.24") && !plain_version("0.12345.1"));
        assert!(numbers("1.6.24") < FIRST_WORKING_WINDOWS_UPDATER.to_vec() && numbers("1.10.0") > FIRST_WORKING_WINDOWS_UPDATER.to_vec());
    }
}
