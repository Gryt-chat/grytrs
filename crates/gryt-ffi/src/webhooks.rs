use gryt_core::trf;
use gryt_core::lang::tr;
use std::sync::{Arc, Mutex};

use gryt_core::http::{send, Body};
use gryt_core::webhooks as wh;
use gryt_session::state::ServerState;
use serde_json::{json, Value};

use crate::moderation_pages::{act, cards, page};
use crate::picture::Upload;
use crate::settings_form::{note, pick, section, typed};
use crate::{push, Events, FileUrl};

pub const COMMANDS: &[&str] = &["webhook_create", "webhook_delete", "webhook_name", "webhook_channel", "webhook_picture"];

fn view(hooks: &[wh::Webhook], channels: &[(String, String)], base: &str, link: FileUrl, toast: Option<&str>) -> Value {
    let create = act(tr(wh::CREATE), false, json!({ "type": "webhook_create" }), None);
    let head = json!({ "id": "create", "title": tr(wh::HEADING), "chips": [], "lines": [{ "text": null, "note": tr(wh::INTRO) }], "actions": [create] });
    let mut sections = vec![if channels.is_empty() { section("", vec![note(tr(wh::INTRO)), note(tr(wh::NO_TEXT_CHANNELS))]) } else { cards("", vec![head]) }];
    let own = |kind: &str, hook: &wh::Webhook| json!({ "type": kind, "id": hook.webhook_id });
    let list: Vec<Value> = hooks
        .iter()
        .map(|h| {
            let mut name = typed("text", &format!("name-{}", h.webhook_id), tr(wh::NAME), &h.display_name, tr(wh::NAME_PLACEHOLDER));
            name["command"] = own("webhook_name", h);
            let mut channel = pick(&format!("channel-{}", h.webhook_id), tr(wh::CHANNEL), &h.channel_id, channels.iter().cloned());
            channel["command"] = own("webhook_channel", h);
            let copy = act(tr("Copy URL"), false, json!({ "type": "copy", "text": wh::url(h, base), "toast": tr(wh::COPIED) }), None);
            let mut picture = act(tr("Change picture"), false, own("webhook_picture", h), None);
            picture["command"]["pick"] = json!("image");
            let face = json!({ "url": h.avatar_file_id.as_deref().map(|id| link(id, true)), "letter": wh::fallback_letter(&h.display_name) });
            let confirm = (trf!("Delete {name}?", name = h.display_name), tr("Whatever posts with its URL stops working.").to_string(), tr("Delete"));
            json!({ "id": h.webhook_id, "title": h.display_name, "face": face, "chips": [], "lines": [], "parts": [name, channel], "actions": [copy, picture, act(tr("Delete"), true, own("webhook_delete", h), Some(confirm))] })
        })
        .collect();
    sections.push(if list.is_empty() { section("", vec![note(tr(wh::NO_WEBHOOKS))]) } else { cards("", list) });
    page("webhooks", sections, toast.map(String::from))
}

// What to ask the server for, with what to say when it works and when it doesn't.
fn request(command: &Value, first_channel: Option<&str>) -> Option<(&'static str, String, Option<String>, Option<&'static str>, &'static str)> {
    let id = command["id"].as_str().filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
    let value = command["value"].as_str().map(str::trim).filter(|v| !v.is_empty());
    Some(match command["type"].as_str()? {
        "webhook_create" => ("POST", String::new(), Some(wh::create_body(first_channel?)), Some(tr(wh::CREATED)), tr(wh::CREATE_FAILED)),
        "webhook_delete" => ("DELETE", format!("/{}", id?), None, Some(tr(wh::DELETED)), tr(wh::DELETE_FAILED)),
        "webhook_name" => ("PATCH", format!("/{}", id?), Some(json!({ "display_name": value? }).to_string()), None, tr(wh::SAVE_FAILED)),
        "webhook_channel" => ("PATCH", format!("/{}", id?), Some(json!({ "channel_id": value? }).to_string()), None, tr(wh::SAVE_FAILED)),
        "webhook_picture" => ("PATCH", format!("/{}", id?), None, Some(tr(wh::AVATAR_UPDATED)), tr(wh::SAVE_FAILED)),
        _ => return None,
    })
}

// Does what was asked, if anything, and answers with the page as the server has it afterwards.
pub fn run(upload: &Upload, state: &Arc<Mutex<ServerState>>, files: &crate::sealed::Files, events: &Events, command: &Value) -> Option<Value> {
    let failed = |message: &str| Some(json!({ "type": "chat_error", "message": message }));
    let (channels, allowed) = {
        let st = state.lock().expect("state");
        let channels: Vec<(String, String)> = st.channels.iter().filter(|c| wh::is_text(&c.kind)).map(|c| (c.id.clone(), wh::channel_option(&c.name))).collect();
        (channels, crate::admin::holds(&st, "manage_webhooks"))
    };
    let Some((base, token)) = upload.lock().expect("upload").clone().filter(|_| allowed) else { return failed(tr(wh::LOAD_FAILED)) };
    let change = if command["type"] == "settings_page" { None } else { Some(request(command, channels.first().map(|c| c.0.as_str()))?) };
    let (events, files) = (events.clone(), files.clone());
    let picture = (command["type"] == "webhook_picture").then(|| ["path", "name", "mime"].map(|k| command[k].as_str().unwrap_or_default().to_string()));
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let ask = |method: &str, path: &str, body: Option<&str>| {
            let body = body.map(|b| Body::json(b.as_bytes()));
            rt.block_on(send(method, &format!("{base}/api/webhooks{path}"), 256 * 1024, Some(&token), body.as_ref())).ok().filter(|r| (200..300).contains(&r.status))
        };
        let sent = picture.map(|[path, name, mime]| {
            let bytes = std::fs::read(&path).map_err(|_| tr(wh::AVATAR_FAILED).to_string());
            let _ = std::fs::remove_file(&path);
            let id = rt.block_on(wh::upload_avatar(&base, &token, &name, &mime, &bytes?))?;
            Ok::<_, String>(json!({ "avatar_file_id": id }).to_string())
        });
        let toast = change.and_then(|(method, path, body, done, failed)| match sent.transpose() {
            Err(why) => Some(why),
            Ok(picture) => if ask(method, &path, picture.or(body).as_deref()).is_some() { done.map(String::from) } else { Some(failed.into()) },
        });
        let link = |id: &str, thumb: bool| crate::sealed::link(&files, id, thumb).unwrap_or_default();
        push(&events, match ask("GET", "", None).and_then(|r| serde_json::from_slice::<wh::List>(&r.body).ok()) {
            Some(list) => view(&list.items, &channels, &base, &link, toast.as_deref()),
            None => json!({ "type": "chat_error", "message": tr(wh::LOAD_FAILED) }),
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
        let v = view(&[hook], &[("c1".into(), "# general".into())], "https://h", &|id, _| id.into(), None);
        assert_eq!(v["page"]["sections"][1]["cards"][0]["face"], json!({ "url": null, "letter": "B" }));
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
