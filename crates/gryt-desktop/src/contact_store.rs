use gryt_core::friend_list as fl;
use gryt_session::let_in;
use serde_json::Value;

use crate::{friends, local_store, mls_desktop};

// What versions before the shared list kept, read once to start it.
const OLD_KNOWLEDGE: &str = "gryt_contact_knowledge";
const OLD_HELD: &str = "gryt_contact_filtered";

fn stored(key: &str) -> Value {
    local_store::get_item(key).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
}

pub fn open(host: &str, session: &gryt_core::session::Session, seed: Option<[u8; 32]>) {
    let (book, notified) = fl::from_stored(&stored(fl::BOOK_KEY)[host]);
    friends::store().restore(host, book, notified);
    let old = &stored(OLD_KNOWLEDGE)[host];
    let ids = |v: &Value| v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect::<Vec<_>>();
    let seen = old.is_object().then(|| (ids(if old["wroteTo"].is_null() { &old["friends"] } else { &old["wroteTo"] }), ids(&old["known"])));
    let place = seed.map(|seed| let_in::Place { store: mls_desktop::files(), seed, scope: session.identity_scope() });
    let_in::store().open(host, &session.server_user_id().unwrap_or_default(), place, &mls_desktop::peer_pins(), seen);
    local_store::remove_item(OLD_HELD);
}

pub fn save_friends(host: &str) {
    let (book, notified) = friends::store().saved(host);
    let mut all = stored(fl::BOOK_KEY).as_object().cloned().unwrap_or_default();
    all.insert(host.to_string(), fl::to_stored(&book, &notified));
    local_store::set_item(fl::BOOK_KEY, Value::Object(all).to_string());
}
