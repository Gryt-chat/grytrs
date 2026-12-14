use gryt_core::{contact_filter as cf, friend_list as fl};
use serde_json::Value;

use crate::{friends, local_store, Shared};

fn stored(key: &str) -> Value {
    local_store::get_item(key).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
}

fn put_host(key: &str, host: &str, value: Value) {
    let mut all = stored(key).as_object().cloned().unwrap_or_default();
    all.insert(host.to_string(), value);
    local_store::set_item(key, Value::Object(all).to_string());
}

pub fn load(st: &mut Shared) {
    let host = st.host.clone();
    let (book, notified) = fl::from_stored(&stored(fl::BOOK_KEY)[&host]);
    friends::store().restore(&host, book, notified);
    st.contact.friends.ids = friends::store().ids_on(&host).into_iter().collect();
    st.contact.knowledge = cf::Knowledge::from_stored(&stored(cf::KNOWLEDGE_KEY)[&host]);
    st.filtered = stored(cf::FILTERED_KEY).as_array().into_iter().flatten().filter_map(cf::Item::from_stored).filter(|f| f.host == host).collect();
}

pub fn save_friends(host: &str) {
    let (book, notified) = friends::store().saved(host);
    put_host(fl::BOOK_KEY, host, fl::to_stored(&book, &notified));
}

pub fn save_contact(st: &mut Shared) {
    if st.host.is_empty() {
        return;
    }
    st.contact.trim();
    put_host(cf::KNOWLEDGE_KEY, &st.host, st.contact.knowledge.to_stored());
    let filtered = cf::store_filtered(&stored(cf::FILTERED_KEY), &st.host, &st.filtered);
    local_store::set_item(cf::FILTERED_KEY, filtered.to_string());
}

pub fn wrote(shared: &std::sync::Mutex<Shared>, conversation_id: &str) {
    let mut st = shared.lock().expect("ui state");
    st.contact.wrote(conversation_id);
    save_contact(&mut st);
}
