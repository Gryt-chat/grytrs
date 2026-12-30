use std::io::Write;
use std::path::Path;
use std::sync::Mutex;

use gryt_core::accounts::{valid, Entry, List, Place};
use gryt_core::lang::tr;
use gryt_core::trf;
use gryt_session::turn;
use serde_json::{json, Value};

const PLACE: Place = Place::Phone;

fn read(dir: &Path) -> Result<List, String> {
    let file = dir.join("accounts.json");
    // A phone that's still locked can't read it, and a list made up then would lose which one is in use.
    match std::fs::read(&file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(trf!("Couldn't read your accounts: {why}", why = e)),
        _ => Ok(List::load(&file, dir)),
    }
}

fn save(dir: &Path, list: &List) -> Result<(), String> {
    let (file, part) = (dir.join("accounts.json"), dir.join("accounts.part"));
    let write = || {
        std::fs::create_dir_all(dir)?;
        let mut f = std::fs::File::create(&part)?;
        f.write_all(list.json().to_string().as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&part, &file)
    };
    write().map_err(|e| trf!("Couldn't save your accounts: {why}", why = e))
}

pub fn signed_in_as(dir: &Path, mail: &str) -> Option<String> {
    read(dir).ok()?.entries.into_iter().find(|e| e.mail.as_deref() == Some(mail)).map(|e| e.shown_name().to_string())
}

fn view(list: &List, then: Option<String>) -> Value {
    let row = |e: &Entry| json!({ "id": e.id, "name": e.shown_name(), "line": e.under(PLACE), "signed_in": e.mail.is_some(), "signed_out": e.signed_out, "in_use": e.id == list.active, "before_removing": e.before_removing(PLACE) });
    let (here, others): (Vec<_>, Vec<_>) = list.entries.iter().partition(|e| e.id == list.active);
    json!({ "active": list.active, "accounts": here.into_iter().chain(others).map(row).collect::<Vec<_>>(), "removing": list.removing, "then": then })
}

fn change(dir: &Path, ask: &Value) -> Result<Value, String> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let text = |key: &str| ask[key].as_str().map(str::to_string);
    let id = || text("id").filter(|id| valid(id)).ok_or(tr("That isn't an account."));
    let mut list = read(dir)?;
    let before = list.clone();
    let mut then = None;
    match ask["do"].as_str().unwrap_or("list") {
        "list" => {}
        "start" => then = list.then.take(),
        "note" => {
            let active = list.active.clone();
            text("name").filter(|n| !n.is_empty()).into_iter().for_each(|name| list.note(&active, &name, text("mail")));
        }
        "add" => list.add(Entry { id: id()?, signed_out: ask["signed_out"] == true, ..Entry::default() }),
        "use" if !list.switch(&id()?, text("then").as_deref()) => return Err(tr("That account isn't on this phone any more.").into()),
        "use" => {}
        "signed_out" => list.signed_out(&id()?),
        "remove" => drop(list.remove(&id()?)?),
        "removed" => {
            let gone = id()?;
            list.removing.retain(|r| *r != gone);
        }
        other => return Err(format!("unknown accounts command {other}")),
    }
    if list != before {
        save(dir, &list)?;
    }
    if list.active != before.active {
        turn::next();
    }
    Ok(view(&list, then))
}

pub fn answer(ask: &Value) -> Value {
    if ask["do"] == "new_id" {
        return json!({ "id": gryt_core::accounts::new_id() });
    }
    let Some(dir) = ask["dir"].as_str() else { return json!({ "error": "accounts needs a dir" }) };
    change(Path::new(dir), ask).unwrap_or_else(|error| json!({ "error": error }))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Nothing here changes which account is in use: that's a new turn for every test in this process.
    #[test]
    fn the_list_is_kept_between_asks() {
        let dir = std::env::temp_dir().join(gryt_core::accounts::new_id());
        let ask = |what: Value| {
            let mut what = what;
            what["dir"] = json!(dir);
            answer(&what)
        };
        assert_eq!(ask(json!({ "do": "list" }))["accounts"][0]["line"], "Only on this phone");
        assert!(!dir.exists(), "asking writes nothing");
        ask(json!({ "do": "note", "name": "Wren", "mail": "w@example.com" }));
        let id = answer(&json!({ "do": "new_id" }))["id"].clone();
        let two = ask(json!({ "do": "add", "id": id }));
        assert_eq!((two["accounts"][0]["name"].as_str(), two["accounts"][0]["in_use"].as_bool(), two["accounts"][1]["id"] == id), (Some("Wren"), Some(true), true));
        assert_eq!(signed_in_as(&dir, "w@example.com").as_deref(), Some("Wren"));
        assert!(ask(json!({ "do": "add", "id": "../x" }))["error"].is_string());
        assert!(ask(json!({ "do": "use", "id": "00112233445566aa" }))["error"].is_string());
        let one = ask(json!({ "do": "remove", "id": id }));
        assert_eq!((one["accounts"].as_array().unwrap().len(), &one["removing"]), (1, &json!([id])));
        assert_eq!(ask(json!({ "do": "removed", "id": id }))["removing"], json!([]));
        assert!(ask(json!({ "do": "remove", "id": "" }))["error"].is_string());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
