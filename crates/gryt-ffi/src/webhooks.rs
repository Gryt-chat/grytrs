use std::sync::{Arc, Mutex};

use gryt_core::http::{send, Body};
use gryt_core::webhooks as wh;
use gryt_session::state::ServerState;
use serde_json::{json, Value};

use crate::moderation_pages::{act, cards, page};
use crate::picture::Upload;
use crate::settings_form::{note, pick, section, typed};
use crate::{push, Events};

pub const COMMANDS: &[&str] = &["webhook_create", "webhook_delete", "webhook_name", "webhook_channel"];

fn view(hooks: &[wh::Webhook], channels: &[(String, String)], base: &str, toast: Option<&str>) -> Value {
    let create = act(wh::CREATE, false, json!({ "type": "webhook_create" }), None);
    let head = json!({ "id": "create", "title": wh::HEADING, "chips": [], "lines": [{ "text": null, "note": wh::INTRO }], "actions": [create] });
    let mut sections = vec![if channels.is_empty() { section("", vec![note(wh::INTRO), note(wh::NO_TEXT_CHANNELS)]) } else { cards("", vec![head]) }];
    let own = |kind: &str, hook: &wh::Webhook| json!({ "type": kind, "id": hook.webhook_id });
    let list: Vec<Value> = hooks
        .iter()
        .map(|h| {
            let mut name = typed("text", &format!("name-{}", h.webhook_id), wh::NAME, &h.display_name, wh::NAME_PLACEHOLDER);
            name["command"] = own("webhook_name", h);
            let mut channel = pick(&format!("channel-{}", h.webhook_id), wh::CHANNEL, &h.channel_id, channels.iter().cloned());
            channel["command"] = own("webhook_channel", h);
            let copy = act("Copy URL", false, json!({ "type": "copy", "text": wh::url(h, base), "toast": wh::COPIED }), None);
            let confirm = (format!("Delete {}?", h.display_name), "Whatever posts with its URL stops working.".to_string(), "Delete");
            json!({ "id": h.webhook_id, "title": h.display_name, "chips": [], "lines": [], "parts": [name, channel], "actions": [copy, act("Delete", true, own("webhook_delete", h), Some(confirm))] })
        })
        .collect();
    sections.push(if list.is_empty() { section("", vec![note(wh::NO_WEBHOOKS)]) } else { cards("", list) });
    page("webhooks", sections, toast.map(String::from))
}

// What to ask the server for, with what to say when it works and when it doesn't.
fn request(command: &Value, first_channel: Option<&str>) -> Option<(&'static str, String, Option<String>, Option<&'static str>, &'static str)> {
    let id = command["id"].as_str().filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
    let value = command["value"].as_str().map(str::trim).filter(|v| !v.is_empty());
    Some(match command["type"].as_str()? {
        "webhook_create" => ("POST", String::new(), Some(wh::create_body(first_channel?)), Some(wh::CREATED), wh::CREATE_FAILED),
        "webhook_delete" => ("DELETE", format!("/{}", id?), None, Some(wh::DELETED), wh::DELETE_FAILED),
        "webhook_name" => ("PATCH", format!("/{}", id?), Some(json!({ "display_name": value? }).to_string()), None, wh::SAVE_FAILED),
        "webhook_channel" => ("PATCH", format!("/{}", id?), Some(json!({ "channel_id": value? }).to_string()), None, wh::SAVE_FAILED),
        _ => return None,
    })
}

// Does what was asked, if anything, and answers with the page as the server has it afterwards.
pub fn run(upload: &Upload, state: &Arc<Mutex<ServerState>>, events: &Events, command: &Value) -> Option<Value> {
    let failed = |message: &str| Some(json!({ "type": "chat_error", "message": message }));
    let (channels, allowed) = {
        let st = state.lock().expect("state");
        let channels: Vec<(String, String)> = st.channels.iter().filter(|c| wh::is_text(&c.kind)).map(|c| (c.id.clone(), wh::channel_option(&c.name))).collect();
        (channels, crate::admin::holds(&st, "manage_webhooks"))
    };
    let Some((base, token)) = upload.lock().expect("upload").clone().filter(|_| allowed) else { return failed(wh::LOAD_FAILED) };
    let change = if command["type"] == "settings_page" { None } else { Some(request(command, channels.first().map(|c| c.0.as_str()))?) };
    let events = events.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let ask = |method: &str, path: &str, body: Option<&str>| {
            let body = body.map(|b| Body::json(b.as_bytes()));
            rt.block_on(send(method, &format!("{base}/api/webhooks{path}"), 256 * 1024, Some(&token), body.as_ref())).ok().filter(|r| (200..300).contains(&r.status))
        };
        let toast = change.and_then(|(method, path, body, done, failed)| if ask(method, &path, body.as_deref()).is_some() { done } else { Some(failed) });
        push(&events, match ask("GET", "", None).and_then(|r| serde_json::from_slice::<wh::List>(&r.body).ok()) {
            Some(list) => view(&list.items, &channels, &base, toast),
            None => json!({ "type": "chat_error", "message": wh::LOAD_FAILED }),
        });
    });
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_carries_what_its_fields_and_buttons_change() {
        let hook = wh::Webhook { webhook_id: "w1".into(), token: "t".into(), channel_id: "c1".into(), display_name: "Builds".into(), ..Default::default() };
        let v = view(&[hook], &[("c1".into(), "# general".into())], "https://h", None);
        let card = &v["page"]["sections"][1]["cards"][0];
        assert_eq!(card["actions"][0]["command"]["text"], "https://h/api/webhooks/w1/t");
        let mut rename = card["parts"][0]["command"].clone();
        rename["value"] = json!(" Deploys ");
        assert_eq!(request(&rename, None).unwrap().2.as_deref(), Some(r#"{"display_name":"Deploys"}"#));
        rename["value"] = json!(" ");
        assert!(request(&rename, None).is_none());
        assert!(request(&json!({ "type": "webhook_delete", "id": "../bans" }), None).is_none());
        assert!(request(&json!({ "type": "webhook_create" }), None).is_none());
    }
}
