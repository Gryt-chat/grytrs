// In a process of its own: changing which account is in use empties what every other test holds.
use std::ffi::{CStr, CString};
use std::sync::mpsc;

use gryt_core::friend_list::{List, Person};
use gryt_session::{dm_feeds, friends, let_in, turn};
use serde_json::{json, Value};

const HOST: &str = "one.example";

fn ask(what: Value) -> Value {
    let what = CString::new(what.to_string()).unwrap();
    let answer = gryt_ffi::gryt_accounts(what.as_ptr());
    let read = serde_json::from_str(unsafe { CStr::from_ptr(answer) }.to_str().unwrap()).unwrap();
    gryt_ffi::gryt_string_free(answer);
    read
}

fn meet(id: &str) {
    let person = Person { server_user_id: id.into(), nickname: Some(id.into()), ..Default::default() };
    friends::store().reconcile(HOST, List { friends: vec![person.clone()], incoming: vec![person], ..Default::default() }, 1);
    let dm = json!({ "conversation_id": format!("dm_{id}"), "kind": "direct", "other": { "server_user_id": id, "nickname": id } });
    let_in::store().open(HOST, "me", None, &Default::default(), None);
    let_in::store().list(HOST, vec![serde_json::from_value(dm).unwrap()], Some(false));
    dm_feeds::store().set_preview(format!("{HOST}/dm_{id}"), "hello".into());
    dm_feeds::store().set_name(HOST, "One");
}

fn knows(id: &str) -> bool {
    let feeds = dm_feeds::store();
    let (incoming, ..) = friends::store().groups();
    let of_friends = friends::store().person(HOST, id).is_some() || !friends::store().ids_on(HOST).is_empty() || !incoming.is_empty();
    let of_messages = !feeds.for_host(HOST).is_empty() || !feeds.requests().is_empty() || feeds.preview(&format!("{HOST}/dm_{id}")).is_some();
    of_friends || of_messages || feeds.dms_off(HOST) || feeds.name(HOST) != HOST
}

#[test]
fn an_account_on_the_same_server_sees_nothing_of_the_one_before() {
    let dir = std::env::temp_dir().join(format!("gryt-accounts-{}", std::process::id()));
    let b = ask(json!({ "do": "new_id" }))["id"].clone();
    ask(json!({ "dir": dir, "do": "add", "id": b }));
    meet("wren");
    assert!(knows("wren"));

    // A connection that's still closing when the switch is made.
    let (go, wait) = mpsc::channel::<()>();
    let (done, finished) = mpsc::channel();
    turn::spawn(move || {
        wait.recv().unwrap();
        meet("wren");
        done.send(()).unwrap();
    });

    let list = ask(json!({ "dir": dir, "do": "use", "id": b, "then": "words" }));
    assert_eq!(list["active"], b);
    assert!(!knows("wren"), "what the first account held is still here");
    go.send(()).unwrap();
    finished.recv().unwrap();
    assert!(!knows("wren"), "a late connection of the first account wrote to the second");

    meet("finch");
    turn::during(0, || meet("wren"));
    assert!(knows("finch") && friends::store().person(HOST, "wren").is_none(), "a late one replaced what the second account holds");

    assert_eq!(ask(json!({ "dir": dir, "do": "start" }))["then"], "words");
    assert_eq!(ask(json!({ "dir": dir, "do": "start" }))["then"], Value::Null);
    ask(json!({ "dir": dir, "do": "remove", "id": b }));
    assert!(!knows("finch"), "removing the one in use moves to the other");
    std::fs::remove_dir_all(dir).unwrap();
}
