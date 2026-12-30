use gryt_core::lang::tr;
use gryt_core::bug_report as br;
use serde_json::{json, Value};

use crate::{now_ms, push, Events, Storage};

const INSTALL: &str = "report-install-id";

fn install_id(store: Option<&dyn Storage>) -> Option<String> {
    let store = store?;
    if let Some(id) = store.get(INSTALL).ok().flatten().and_then(|b| String::from_utf8(b).ok()).filter(|id| !id.is_empty()) {
        return Some(id);
    }
    let fresh = br::random_uuid();
    store.put(INSTALL, fresh.as_bytes()).ok()?;
    Some(fresh)
}

fn report(store: Option<&dyn Storage>, command: &Value) -> br::Report {
    let text = |key: &str| command[key].as_str().map(str::to_string);
    let side = |key: &str| command[key].as_u64().and_then(|n| u32::try_from(n).ok());
    let kind = command["kind"].as_str().and_then(br::Kind::parse).unwrap_or(br::Kind::Bug);
    let d = br::Diagnostics {
        version: text("version"),
        build: text("build"),
        install_id: install_id(store),
        locale: text("locale"),
        platform: Some(std::env::consts::OS.into()),
        os_version: text("os_version"),
        is_emulator: command["emulator"].as_bool(),
        screen: side("width").zip(side("height")).map(|(width, height)| br::Screen { width, height, scale: command["scale"].as_f64().unwrap_or(1.0) }),
        timezone: text("timezone"),
        engine: Some("native".into()),
        connected: command["connected"].as_bool(),
        voice_active: command["voice"].as_bool(),
        ..Default::default()
    };
    br::build(kind, command["message"].as_str().unwrap_or_default(), None, &d)
}

pub fn form(store: Option<&dyn Storage>, command: &Value) -> Value {
    let r = report(store, command);
    let copy = br::copy(r.kind);
    let lines: Vec<Value> = br::describe(&r).into_iter().map(|(label, value)| json!({ "label": label, "value": value })).collect();
    json!({
        "type": "report_form", "title": tr(copy.title), "description": tr(copy.description), "placeholder": tr(copy.placeholder), "send": tr(copy.send),
        "privacy": br::privacy_line(false), "attached": tr(br::SUMMARY_ATTACHED), "lines": lines, "max": br::MESSAGE_MAX,
        "sent_title": br::sent_title(r.kind), "sent_body": br::sent_body(r.kind),
    })
}

pub fn send(store: Option<&dyn Storage>, events: &Events, command: &Value) {
    let body = br::body(&report(store, command));
    let url = br::endpoint(command["url"].as_str().unwrap_or(br::DEFAULT_URL));
    let signed = store.and_then(|s| s.seed().ok().flatten()).and_then(|seed| br::sign(&seed, &body, (now_ms() / 1000) as u64, &br::random_uuid()).ok());
    let events = events.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let mut headers = vec![("X-Gryt-App", br::APP)];
        headers.extend(signed.as_deref().map(|s| ("X-Gryt-Identity", s)));
        let json = gryt_core::http::Body::json(body.as_bytes());
        let post = gryt_core::http::post_with_headers(&url, 64 * 1024, &json, &headers);
        let error = match rt.block_on(async { tokio::time::timeout(std::time::Duration::from_millis(br::TIMEOUT_MS), post).await }) {
            Ok(Ok(r)) => br::explain(r.status, r.retry_after.as_deref(), now_ms()),
            _ => Some(tr(br::NETWORK_FAILED).to_string()),
        };
        push(&events, json!({ "type": "report_sent", "error": error }));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_store::Memory;

    #[test]
    fn the_form_lists_what_goes_with_it_and_the_install_id_stays() {
        let store = Memory::default();
        let ask = json!({ "kind": "feedback", "version": "1.0", "build": "7", "os_version": "27", "voice": true });
        let first = form(Some(&store), &ask);
        assert_eq!((first["title"].as_str(), first["send"].as_str()), (Some("Give feedback"), Some("Send feedback")));
        let value = |f: &Value, label: &str| f["lines"].as_array().unwrap().iter().find(|l| l["label"] == label).map(|l| l["value"].clone());
        assert_eq!(value(&first, "Gryt"), Some(json!("v1.0 (7)")));
        assert!(value(&first, "Install").is_some() && value(&first, "Log").is_none());
        assert_eq!(value(&first, "Install"), value(&form(Some(&store), &ask), "Install"));
    }
}
