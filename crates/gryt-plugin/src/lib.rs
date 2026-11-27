//! Write a Gryt server plugin in Rust. Build it for `wasm32-unknown-unknown`, put the `.wasm` next to a
//! `manifest.json` under `GRYT_PLUGINS_DIR`, and end the crate with `gryt_plugin::export!(activate);`.
//! PLUGINS.md in the client-rs repository has the ABI this wraps.

use std::cell::RefCell;

pub use serde_json::{self, Value, json};

#[cfg(target_arch = "wasm32")]
mod sys {
    #[link(wasm_import_module = "gryt")]
    unsafe extern "C" {
        pub fn call(ptr: u32, len: u32) -> u32;
        pub fn take(ptr: u32);
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod sys {
    pub unsafe fn call(_: u32, _: u32) -> u32 {
        unimplemented!("a gryt plugin only runs inside a Gryt server")
    }
    pub unsafe fn take(_: u32) {}
}

/// One request to the server, answered in JSON. The helpers below are all this.
pub fn call(req: &Value) -> Value {
    let bytes = serde_json::to_vec(req).unwrap();
    let n = unsafe { sys::call(bytes.as_ptr() as usize as u32, bytes.len() as u32) };
    let mut out = vec![0u8; n as usize];
    unsafe { sys::take(out.as_mut_ptr() as usize as u32) };
    serde_json::from_slice(&out).unwrap_or(Value::Null)
}

/// This plugin's id, from its manifest.
pub fn id() -> String {
    call(&json!({ "op": "info" }))["id"].as_str().unwrap_or_default().to_string()
}

/// What the manifest declared, after the server normalised it.
pub fn capabilities() -> Vec<String> {
    let info = call(&json!({ "op": "info" }));
    info["capabilities"].as_array().into_iter().flatten().filter_map(|c| c.as_str().map(str::to_string)).collect()
}

/// To the server log, prefixed with the plugin id.
pub mod log {
    fn log(level: &str, message: &str) {
        super::call(&super::json!({ "op": "log", "level": level, "message": message }));
    }
    pub fn info(message: &str) {
        log("info", message)
    }
    pub fn warn(message: &str) {
        log("warn", message)
    }
    pub fn error(message: &str) {
        log("error", message)
    }
}

/// Kick, ban and delete, as a moderator would. A refusal comes back as `Err` with the reason.
pub mod moderation {
    use super::{Value, call, json};

    fn outcome(v: Value) -> Result<(), String> {
        if v["ok"] == true { Ok(()) } else { Err(v["reason"].as_str().unwrap_or_default().to_string()) }
    }
    pub fn kick(user_id: &str, reason: Option<&str>) -> Result<(), String> {
        outcome(call(&json!({ "op": "moderation.kick", "userId": user_id, "reason": reason })))
    }
    /// `duration_ms` of `None` bans for good.
    pub fn ban(user_id: &str, reason: Option<&str>, duration_ms: Option<f64>) -> Result<(), String> {
        outcome(call(&json!({ "op": "moderation.ban", "userId": user_id, "reason": reason, "durationMs": duration_ms })))
    }
    /// Channels only: direct messages never reach a plugin.
    pub fn delete_message(channel_id: &str, message_id: &str) -> Result<(), String> {
        outcome(call(&json!({ "op": "moderation.deleteMessage", "channelId": channel_id, "messageId": message_id })))
    }
}

/// Messages to and from the client half of this plugin, the one with the same id.
pub mod messaging {
    use super::{Value, call, json};

    /// What a member's client sent. `data` is their bytes and only capped in size, so check it.
    pub struct Message {
        pub topic: String,
        pub data: Value,
        pub user_id: String,
        pub nickname: Option<String>,
    }

    /// Hear one topic. An invalid name stops the plugin, as a wrong capability does.
    pub fn on(topic: &str, mut handler: impl FnMut(Message) -> Result<(), String> + 'static) {
        let handler = move |p: Value| {
            let s = |k: &str| p[k].as_str().map(str::to_string);
            handler(Message { topic: s("topic").unwrap_or_default(), data: p["data"].clone(), user_id: s("userId").unwrap_or_default(), nickname: s("nickname") })
        };
        super::subscribe(json!({ "op": "messaging.on", "topic": topic }), Box::new(handler));
    }

    /// To everybody connected, or to these member ids. False when refused, with the reason in the log.
    pub fn send(topic: &str, data: &Value, to: Option<&[&str]>) -> bool {
        call(&json!({ "op": "messaging.send", "topic": topic, "data": data, "to": to }))["ok"] == true
    }
}

type Handler = Box<dyn FnMut(Value) -> Result<(), String>>;
// Boxed twice so a handler stays put while the list grows under it.

thread_local! {
    static HANDLERS: RefCell<Vec<Box<Handler>>> = RefCell::new(Vec::new());
    static ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

fn subscribe(req: Value, handler: Handler) {
    call(&req);
    HANDLERS.with(|h| h.borrow_mut().push(Box::new(handler)));
}

/// Hear `message:created`, `member:joined` or `member:left`. Without the capability for it, the
/// server stops the plugin here, so a missing capability fails the start rather than staying quiet.
pub fn on(event: &str, handler: impl FnMut(Value) -> Result<(), String> + 'static) {
    subscribe(json!({ "op": "on", "event": event }), Box::new(handler));
}

fn fail(message: String) -> u64 {
    ERROR.with(|e| {
        *e.borrow_mut() = message;
        let e = e.borrow();
        ((e.as_ptr() as usize as u64) << 32) | e.len() as u64
    })
}

#[doc(hidden)]
pub fn __alloc(len: u32) -> u32 {
    Box::leak(vec![0u8; len as usize].into_boxed_slice()).as_mut_ptr() as usize as u32
}

#[doc(hidden)]
pub fn __activate(activate: fn() -> Result<(), String>) -> u64 {
    // The message alone, as a throw's `err.message` is in TS.
    std::panic::set_hook(Box::new(|info| {
        let p = info.payload();
        let message = p.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.downcast_ref::<String>().cloned()).unwrap_or_else(|| info.to_string());
        call(&json!({ "op": "panic", "message": message }));
    }));
    activate().err().map_or(0, fail)
}

#[doc(hidden)]
pub fn __deliver(ptr: u32, len: u32) -> u64 {
    let bytes = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr as usize as *mut u8, len as usize)) };
    let Ok(delivery) = serde_json::from_slice::<Value>(&bytes) else { return fail("the server sent a delivery that is not JSON".into()) };
    let n = delivery["handler"].as_u64().unwrap_or(u64::MAX) as usize;
    // No borrow is held while it runs: it may subscribe again, and a trap mid-handler unwinds nothing.
    let Some(handler) = HANDLERS.with(|h| h.borrow_mut().get_mut(n).map(|b| &mut **b as *mut Handler)) else {
        return fail(format!("no handler {n}"));
    };
    let result = unsafe { (*handler)(delivery["payload"].clone()) };
    result.err().map_or(0, fail)
}

/// The three exports the server calls. `activate` runs once at startup.
#[macro_export]
macro_rules! export {
    ($activate:path) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn gryt_alloc(len: u32) -> u32 {
            $crate::__alloc(len)
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn gryt_activate() -> u64 {
            $crate::__activate($activate)
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn gryt_deliver(ptr: u32, len: u32) -> u64 {
            $crate::__deliver(ptr, len)
        }
    };
}
