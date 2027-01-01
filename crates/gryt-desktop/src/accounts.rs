// Each account on this PC keeps its files in a folder and its secrets under a keychain service of its own.
use gryt_core::lang::tr;
use gryt_core::trf;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde_json::{json, Value};

pub use gryt_core::accounts::{Entry, FIRST};
use gryt_core::accounts::List;

const FOLDER: &str = "accounts";

fn load(root: &Path) -> List {
    List::load(&file(root), &root.join("gryt-rs").join(FOLDER))
}

fn save(list: &List, root: &Path) -> Result<(), String> {
    let path = file(root);
    let saved = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| crate::local_store::write_atomically(&path, &list.json().to_string()));
    saved.map_err(|e| trf!("Couldn't save your accounts: {why}", why = e))
}

fn file(root: &Path) -> PathBuf {
    root.join("gryt-rs").join("accounts.json")
}

fn folder(root: &Path, id: &str) -> PathBuf {
    if id == FIRST { root.to_path_buf() } else { root.join("gryt-rs").join(FOLDER).join(id) }
}

thread_local! {
    static AS: RefCell<Option<String>> = const { RefCell::new(None) };
}

static ACTIVE: OnceLock<String> = OnceLock::new();

pub fn active() -> String {
    let here = || crate::local_store::root().map_or_else(String::new, |r| load(&r).active);
    AS.with_borrow(Clone::clone).unwrap_or_else(|| if cfg!(test) { FIRST.into() } else { ACTIVE.get_or_init(here).clone() })
}

// Runs `f` with another account's files and secrets. What's cached in memory still belongs to the one in use.
pub fn with<T>(id: &str, f: impl FnOnce() -> T) -> T {
    struct Back(Option<String>);
    impl Drop for Back {
        fn drop(&mut self) {
            AS.set(self.0.take());
        }
    }
    let _back = Back(AS.replace(Some(id.to_string())));
    f()
}

pub fn base(root: PathBuf) -> PathBuf {
    folder(&root, &active())
}

pub fn service() -> String {
    match active().as_str() {
        FIRST => "gryt-rs".into(),
        id => format!("gryt-rs.{id}"),
    }
}

fn edit<T>(f: impl FnOnce(&mut List) -> T) -> Result<T, String> {
    let root = crate::local_store::root().ok_or(tr("No folder to keep your accounts in."))?;
    let mut list = load(&root);
    let out = f(&mut list);
    save(&list, &root)?;
    Ok(out)
}

pub fn all() -> Vec<Entry> {
    crate::local_store::root().map_or_else(Vec::new, |r| load(&r).entries)
}

pub fn note_self(name: &str, mail: Option<String>) {
    let id = active();
    let same = |e: &Entry| e.name == name && e.mail == mail;
    if name.is_empty() || all().iter().any(|e| e.id == id && same(e)) {
        return;
    }
    let _ = edit(|l| l.note(&id, name, mail));
}

// Settings that belong to this PC rather than to a person follow along to a new account.
fn copied_store(key: &str) -> bool {
    !["servers", "nickname", "trustedEmbedHosts", "backgroundPicture"].contains(&key)
}

fn copied_item(key: &str) -> bool {
    key.starts_with("theme.") || key.starts_with("embeddedServer.") || ["gryt.hasSeenWelcome", "gryt_rs_auto_update", "gryt_rs_beta_channel", crate::account::CUSTOM_AUTH_KEY, crate::account::CUSTOM_IDENTITY_KEY].contains(&key)
}

fn copy_settings(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to.join("gryt-rs"))?;
    for (name, keep) in [("user-store.json", copied_store as fn(&str) -> bool), ("local-storage.json", copied_item)] {
        let read = std::fs::read_to_string(from.join("gryt-rs").join(name)).ok();
        let Some(Value::Object(mut all)) = read.and_then(|t| serde_json::from_str(&t).ok()) else { continue };
        all.retain(|k, _| keep(k));
        std::fs::write(to.join("gryt-rs").join(name), Value::Object(all).to_string())?;
    }
    Ok(())
}

// Makes the folder only. The account shows up once `add` lists it, so a failed sign-in leaves nothing in the picker.
pub fn make() -> Result<(String, String), String> {
    let root = crate::local_store::root().ok_or(tr("No folder to keep your accounts in."))?;
    // A missing list is rebuilt from the folders, which would show this one before `add`.
    edit(|_| ())?;
    crate::local_store::flush();
    crate::user_store_file::flush();
    let id = gryt_core::accounts::new_id();
    copy_settings(&folder(&root, &active()), &folder(&root, &id)).map_err(|e| trf!("Couldn't make the account: {why}", why = e))?;
    let name = gryt_core::random_name::pick().to_string();
    with(&id, || {
        crate::user_store_file::set("nickname", json!(name));
        crate::user_store_file::flush();
    });
    Ok((id, name))
}

pub fn add(entry: Entry) -> Result<(), String> {
    edit(|l| l.add(entry))
}

pub fn on_disk() -> String {
    crate::local_store::root().map_or_else(|| FIRST.into(), |r| load(&r).active)
}

// Only before anything has read the account in use; after that, switching needs a restart.
pub fn start_with(id: &str) -> Result<(), String> {
    if edit(|l| l.switch(id, None))? { Ok(()) } else { Err(tr("That account isn't on this PC any more.").into()) }
}

pub fn switch(id: &str, then: Option<&str>) -> Result<(), String> {
    if !edit(|l| l.switch(id, then))? {
        return Err(tr("That account isn't on this PC any more.").into());
    }
    crate::local_store::flush();
    crate::user_store_file::flush();
    with(id, || {
        crate::updater::keep_window();
        crate::local_store::flush();
    });
    // Or coming back here within ten minutes would put you in the call you left.
    crate::run_state::quit();
    crate::crash::relaunch();
    Err(tr("Couldn't restart Gryt.").into())
}

pub fn take_then() -> Option<String> {
    let waiting = crate::local_store::root().and_then(|r| load(&r).then);
    waiting.inspect(|_| drop(edit(|l| l.then = None)))
}

pub fn sign_out(id: &str) -> Result<(), String> {
    with(id, crate::account::sign_out_raw)?;
    edit(|l| l.signed_out(id))
}

// Only what the first account wrote. Its folder also holds the servers this PC hosts, add-ons and the other accounts.
const FIRST_FILES: [&str; 33] = [
    "account", "account-pending", "avatar", "background", "calls", "card-presets", "card-presets.json", "chat-media-volume", "discord-imports.json", "encrypted-since.json", "hidden-dms.json", "history-asks.json",
    "identity-seed", "imported-identities", "imported-identities.json", "known-own-devices.json", "lan-servers.json", "last-channels.json", "last-view.json", "linked-device-notices.json", "local-storage.json", "mls",
    "own-ids.json", "peer-pins.json", "server-order.json", "recent-reactions.json", "running.json", "seed-off-icloud.json", "server-pins.json", "terms-agreement.json", "unencrypted-marks-hidden.json", "user-store.json", "user-store.lock",
];

fn erase_files(root: &Path, id: &str) -> std::io::Result<()> {
    let gone = |r: std::io::Result<()>| r.or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) });
    if id != FIRST {
        return gone(std::fs::remove_dir_all(folder(root, id)));
    }
    for name in FIRST_FILES {
        let path = root.join("gryt-rs").join(name);
        gone(if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) })?;
    }
    Ok(())
}

pub(crate) fn erase(id: &str) -> Result<(), String> {
    let root = crate::local_store::root().ok_or(tr("No folder to keep your accounts in."))?;
    with(id, || {
        let _ = crate::account::sign_out_raw();
        crate::seed_store::erase()
    })?;
    erase_files(&root, id).map_err(|e| trf!("Couldn't remove all of it: {why}", why = e))
}

pub fn remove(id: &str) -> Result<(), String> {
    if id == active() {
        // Erased by the next start: this copy still has the files open.
        let next = edit(|l| l.remove(id))??;
        return switch(&next, None);
    }
    erase(id)?;
    edit(|l| l.entries.retain(|e| e.id != id))
}

pub fn finish_removing() {
    let waiting = crate::local_store::root().map_or_else(Vec::new, |r| load(&r).removing);
    if waiting.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(2));
        for id in waiting {
            match erase(&id) {
                Ok(()) => drop(edit(|l| l.removing.retain(|r| *r != id))),
                Err(e) => eprintln!("accounts {e}"),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const B: &str = "00112233445566aa";

    #[test]
    fn the_list_survives_a_broken_file() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(load(root.path()).entries, vec![Entry::default()]);
        let list = List { active: B.into(), entries: vec![Entry { id: B.into(), name: "Moss".into(), mail: Some("m@example.com".into()), signed_out: false }], removing: vec![FIRST.into()], then: Some("words".into()) };
        save(&list, root.path()).unwrap();
        assert_eq!(load(root.path()), list);
        std::fs::create_dir_all(folder(root.path(), B)).unwrap();
        std::fs::write(file(root.path()), "{").unwrap();
        assert_eq!(load(root.path()).entries.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), [FIRST, B]);
    }

    #[test]
    fn the_first_added_account_is_listed_once() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(folder(root.path(), B)).unwrap();
        let mut list = load(root.path());
        list.add(Entry { id: B.into(), name: "Sloth".into(), ..Entry::default() });
        let names: Vec<_> = list.entries.iter().map(|e| (e.id.as_str(), e.name.as_str())).collect();
        assert_eq!(names, [(FIRST, ""), (B, "Sloth")]);
    }

    #[test]
    fn a_new_account_gets_the_settings_but_not_the_person() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("gryt-rs");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("user-store.json"), r#"{"micID":"m","servers":{"a":1},"nickname":"Crescent"}"#).unwrap();
        std::fs::write(dir.join("local-storage.json"), r#"{"theme.accentColor":"x","gryt_friends":"[]","gryt_guest_history":"y"}"#).unwrap();
        copy_settings(root.path(), &folder(root.path(), B)).unwrap();
        let read = |n: &str| std::fs::read_to_string(folder(root.path(), B).join("gryt-rs").join(n)).unwrap();
        assert_eq!(read("user-store.json"), r#"{"micID":"m"}"#);
        assert_eq!(read("local-storage.json"), r#"{"theme.accentColor":"x"}"#);
    }

    #[test]
    fn removing_the_first_account_leaves_everything_that_isnt_its_own() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("gryt-rs");
        for d in ["mls", "servers/one", "addons/x", &format!("{FOLDER}/{B}/gryt-rs")] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        for f in ["user-store.json", "accounts.json", "report-install-id", "unknown.txt"] {
            std::fs::write(dir.join(f), "x").unwrap();
        }
        erase_files(root.path(), FIRST).unwrap();
        assert!(!dir.join("mls").exists() && !dir.join("user-store.json").exists());
        for kept in ["servers/one", "addons/x", "accounts.json", "report-install-id", "unknown.txt", &format!("{FOLDER}/{B}/gryt-rs")] {
            assert!(dir.join(kept).exists(), "{kept}");
        }
        erase_files(root.path(), B).unwrap();
        assert!(!folder(root.path(), B).exists() && dir.join("servers/one").exists());
    }

    #[test]
    fn with_goes_back_to_the_account_in_use() {
        assert_eq!(service(), "gryt-rs");
        assert_eq!(with(B, service), format!("gryt-rs.{B}"));
        assert_eq!(with(B, || base("/r".into())), PathBuf::from(format!("/r/gryt-rs/accounts/{B}")));
        assert_eq!(base("/r".into()), PathBuf::from("/r"));
    }
}
