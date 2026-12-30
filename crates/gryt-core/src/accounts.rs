// The accounts one computer or phone holds, and which one is in use. Where each one's files and key are is up to the app.
use std::path::Path;

use serde_json::{json, Value};

use crate::lang::tr;
use crate::trf;

// The account that was here before there were several. It stays where it always was, so nothing moves.
pub const FIRST: &str = "";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub mail: Option<String>,
    // It was signed in and no longer is, unlike one that never had a sign-in.
    pub signed_out: bool,
}

// What the texts call the device.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    Pc,
    Phone,
}

#[derive(Clone, Debug, PartialEq)]
pub struct List {
    pub active: String,
    pub entries: Vec<Entry>,
    pub removing: Vec<String>,
    pub then: Option<String>,
}

pub fn valid(id: &str) -> bool {
    id == FIRST || (id.len() == 16 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
}

pub fn new_id() -> String {
    crate::seed::generate_seed()[..8].iter().map(|b| format!("{b:02x}")).collect()
}

impl Entry {
    pub fn shown_name(&self) -> &str {
        if self.name.is_empty() { tr("Account") } else { &self.name }
    }

    pub fn under(&self, place: Place) -> String {
        match &self.mail {
            Some(mail) => mail.clone(),
            None if self.signed_out => tr("Signed out").into(),
            None if place == Place::Pc => tr("Only on this PC").into(),
            None => tr("Only on this phone").into(),
        }
    }

    pub fn before_removing(&self, place: Place) -> String {
        let name = self.shown_name();
        match (self.mail.is_some() || self.signed_out, place) {
            (true, Place::Pc) => tr("Its servers and messages go from this PC. To read its private messages again you need another device with this account, or its 24 words.").into(),
            (true, Place::Phone) => tr("Its servers and messages go from this phone. To read its private messages again you need another device with this account, or its 24 words.").into(),
            (false, Place::Pc) => trf!("{name} is only on this PC. Without its 24 words, nobody can get it back.", name),
            (false, Place::Phone) => trf!("{name} is only on this phone. Without its 24 words, nobody can get it back.", name),
        }
    }
}

impl List {
    pub fn json(&self) -> Value {
        let entries: Vec<Value> = self.entries.iter().map(|e| json!({ "id": e.id, "name": e.name, "mail": e.mail, "signedOut": e.signed_out })).collect();
        json!({ "active": self.active, "accounts": entries, "removing": self.removing, "then": self.then })
    }

    pub fn parse(text: &str) -> Option<List> {
        let v: Value = serde_json::from_str(text).ok()?;
        let text = |v: &Value| v.as_str().map(str::to_string);
        let entries: Vec<Entry> = v["accounts"]
            .as_array()?
            .iter()
            .filter_map(|e| Some(Entry { id: text(&e["id"]).filter(|i| valid(i))?, name: text(&e["name"]).unwrap_or_default(), mail: text(&e["mail"]), signed_out: e["signedOut"] == true }))
            .collect();
        let active = text(&v["active"]).filter(|a| entries.iter().any(|e| e.id == *a)).or_else(|| entries.first().map(|e| e.id.clone()))?;
        let removing = v["removing"].as_array().into_iter().flatten().filter_map(text).filter(|i| valid(i) && *i != active).collect();
        Some(List { active, entries, removing, then: text(&v["then"]) })
    }

    // A list that can't be read is made again from the folders, so no account goes missing.
    pub fn load(file: &Path, folders: &Path) -> List {
        let read = std::fs::read_to_string(file);
        if let Some(list) = read.as_ref().ok().and_then(|t| List::parse(t)) {
            return list;
        }
        let mut entries = vec![Entry::default()];
        let found = std::fs::read_dir(folders).into_iter().flatten().flatten();
        entries.extend(found.filter_map(|f| f.file_name().into_string().ok()).filter(|n| valid(n)).map(|id| Entry { id, ..Entry::default() }));
        List { active: FIRST.into(), entries, removing: Vec::new(), then: None }
    }

    // The first add finds the new folder already listed, since a missing list is rebuilt from the folders.
    pub fn add(&mut self, entry: Entry) {
        match self.entry(&entry.id) {
            Some(e) => *e = entry,
            None => self.entries.push(entry),
        }
    }

    fn entry(&mut self, id: &str) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.id == id)
    }

    // The names the picker shows are what each account last called itself.
    pub fn note(&mut self, id: &str, name: &str, mail: Option<String>) {
        if let Some(e) = self.entry(id) {
            e.signed_out = mail.is_none() && (e.signed_out || e.mail.is_some());
            (e.name, e.mail) = (name.to_string(), mail);
        }
    }

    pub fn signed_out(&mut self, id: &str) {
        if let Some(e) = self.entry(id) {
            (e.mail, e.signed_out) = (None, true);
        }
    }

    pub fn switch(&mut self, id: &str, then: Option<&str>) -> bool {
        let known = self.entry(id).is_some();
        if known {
            (self.active, self.then) = (id.to_string(), then.map(str::to_string));
        }
        known
    }

    // Off the list at once, and in `removing` until its files and key are gone. Gives the account in use afterwards.
    pub fn remove(&mut self, id: &str) -> Result<String, String> {
        let next = self.entries.iter().find(|e| e.id != id).ok_or(tr("This is your only account here."))?.id.clone();
        self.entries.retain(|e| e.id != id);
        self.removing.push(id.to_string());
        if self.active == id {
            self.active = next;
        }
        Ok(self.active.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const B: &str = "00112233445566aa";

    #[test]
    fn ids_never_leave_the_accounts_folder() {
        assert!(valid(FIRST) && valid(B) && valid(&new_id()));
        for bad in ["..", "../../etc", "00112233445566AA", "00112233445566a", "a/b", "."] {
            assert!(!valid(bad), "{bad}");
        }
        let list = List::parse(r#"{"active":"../x","accounts":[{"id":"../x","name":"n"},{"id":"","name":"me"}],"removing":["../y",""]}"#).unwrap();
        assert_eq!((list.active.as_str(), list.entries.len(), list.removing.len()), (FIRST, 1, 0));
    }

    fn two() -> List {
        let entries = vec![Entry { name: "Finch".into(), ..Entry::default() }, Entry { id: B.into(), name: "Moss".into(), mail: Some("m@example.com".into()), signed_out: false }];
        List { active: B.into(), entries, removing: vec![], then: Some("words".into()) }
    }

    #[test]
    fn the_list_survives_a_round_trip() {
        assert_eq!(List::parse(&two().json().to_string()), Some(two()));
    }

    #[test]
    fn removing_the_one_in_use_moves_to_another_and_the_last_one_stays() {
        let mut list = two();
        assert_eq!(list.remove(B).as_deref(), Ok(FIRST));
        assert_eq!((list.active.as_str(), list.entries.len(), list.removing.clone()), (FIRST, 1, vec![B.to_string()]));
        assert!(list.remove(FIRST).is_err() && list.entries.len() == 1);
        assert!(!list.switch(B, None));
    }

    #[test]
    fn a_name_is_kept_and_a_lost_sign_in_shows() {
        let mut list = two();
        list.note(B, "Moss", None);
        assert_eq!(list.entries[1].under(Place::Pc), "Signed out");
        list.note(FIRST, "Wren", None);
        assert_eq!((list.entries[0].shown_name(), list.entries[0].under(Place::Phone)), ("Wren", "Only on this phone".into()));
    }
}
