//! Write a Gryt client addon in Rust. Build it for `wasm32-unknown-unknown`, put the `.wasm` next to a
//! `manifest.json` in the addons folder, and end the crate with `gryt_addon::export!(activate);`.
//! ADDONS.md in the client-rs repository has the ABI this wraps.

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
        unimplemented!("a gryt addon only runs inside Gryt")
    }
    pub unsafe fn take(_: u32) {}
}

/// One request to Gryt. A refusal is `Err` with the reason, as a rejected promise is in TS.
pub fn call(req: &Value) -> Result<Value, String> {
    let bytes = serde_json::to_vec(req).unwrap();
    let n = unsafe { sys::call(bytes.as_ptr() as usize as u32, bytes.len() as u32) };
    let mut out = vec![0u8; n as usize];
    unsafe { sys::take(out.as_mut_ptr() as usize as u32) };
    let answer: Value = serde_json::from_slice(&out).unwrap_or(Value::Null);
    if answer["ok"] == true { Ok(answer["value"].clone()) } else { Err(answer["error"].as_str().unwrap_or_default().to_string()) }
}

fn done(req: Value) -> Result<(), String> {
    call(&req).map(drop)
}

fn strings(v: Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_string)).collect()
}

/// `{"id", "version", "theme"}`: this addon's folder name, Gryt's version, and `gryt.theme`.
pub fn info() -> Value {
    call(&json!({ "op": "info" })).unwrap_or_default()
}

/// To Gryt's log, prefixed with the addon id.
pub mod log {
    fn log(level: &str, message: &str) {
        let _ = super::call(&super::json!({ "op": "log", "level": level, "message": message }));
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

type Handler = Box<dyn FnMut(Value) -> Result<(), String>>;
// Boxed twice so a handler stays put while the list grows under it.

thread_local! {
    static HANDLERS: RefCell<Vec<Box<Handler>>> = RefCell::new(Vec::new());
    static ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Kept only when Gryt said yes, so the handler list stays in step with Gryt's.
fn subscribe(req: Value, handler: Handler) -> Result<(), String> {
    call(&req)?;
    HANDLERS.with(|h| h.borrow_mut().push(Box::new(handler)));
    Ok(())
}

/// `gryt.on`: `themeChange` with the new theme, or `cleanup` when this addon is turned off.
pub fn on(event: &str, handler: impl FnMut(Value) -> Result<(), String> + 'static) -> Result<(), String> {
    subscribe(json!({ "op": "on", "event": event }), Box::new(handler))
}

/// Run `handler` once, `ms` from now. There's no clock in here, so this is how to poll.
pub fn after(ms: u64, handler: impl FnOnce() -> Result<(), String> + 'static) -> Result<(), String> {
    let mut once = Some(handler);
    subscribe(json!({ "op": "timer", "ms": ms }), Box::new(move |_| once.take().map_or(Ok(()), |f| f())))
}

/// `gryt.setActivity`: your status line on every server you're on. Needs `status`. Empty clears it.
pub fn set_activity(activity: &str) -> Result<(), String> {
    done(json!({ "op": "setActivity", "activity": activity }))
}

/// Messages to and from the server half of this addon, the plugin with the same id. Needs `messaging`.
pub mod messaging {
    use super::{Value, call, done, json};

    /// What the server half sent. `data` is written by whoever runs that server, so check it.
    pub struct Message {
        pub host: String,
        pub topic: String,
        pub data: Value,
    }

    /// To every server running the other half, or to `host` alone.
    pub fn send(topic: &str, data: &Value, host: Option<&str>) -> Result<(), String> {
        done(json!({ "op": "messaging.send", "topic": topic, "data": data, "host": host }))
    }

    pub fn on(topic: &str, mut handler: impl FnMut(Message) -> Result<(), String> + 'static) -> Result<(), String> {
        let handler = move |p: Value| {
            let s = |k: &str| p[k].as_str().unwrap_or_default().to_string();
            handler(Message { host: s("host"), topic: s("topic"), data: p["data"].clone() })
        };
        super::subscribe(json!({ "op": "messaging.subscribe", "topic": topic }), Box::new(handler))
    }

    /// Which servers run the other half.
    pub fn servers() -> Result<Vec<String>, String> {
        call(&json!({ "op": "messaging.servers" })).map(super::strings)
    }
}

/// A panel beside the member list. Needs `display`. Calling it again replaces this addon's one panel.
pub mod ui {
    use super::{Value, done, json};

    /// `{"title": …, "rows": [{"label": …, "value": …}]}`. Text only; Gryt strips and cuts it.
    pub fn panel(panel: &Value) -> Result<(), String> {
        done(json!({ "op": "ui.panel", "panel": panel }))
    }
    pub fn clear() -> Result<(), String> {
        done(json!({ "op": "ui.clear" }))
    }
}

/// Which of the programs you listed on the Profile page are running. Needs `processes`.
pub mod processes {
    use super::{Value, call, json};

    pub fn running() -> Result<Vec<String>, String> {
        call(&json!({ "op": "processes.running" })).map(super::strings)
    }
    /// Called when that answer changes.
    pub fn on(mut handler: impl FnMut(Vec<String>) -> Result<(), String> + 'static) -> Result<(), String> {
        super::subscribe(json!({ "op": "processes.subscribe" }), Box::new(move |p: Value| handler(super::strings(p))))
    }
}

/// What your media controls say is playing, or null. Needs `media`.
pub mod media {
    use super::{Value, call, json};

    pub fn current() -> Result<Value, String> {
        call(&json!({ "op": "media.current" }))
    }
    pub fn on(handler: impl FnMut(Value) -> Result<(), String> + 'static) -> Result<(), String> {
        super::subscribe(json!({ "op": "media.subscribe" }), Box::new(handler))
    }
}

/// A card on your profile, like "Listening to". Needs `activity`.
pub mod activity {
    use super::{Value, done, json};

    /// `{"type": "listening", "name", "details", "state", "startedAt"}`.
    pub fn set(card: &Value) -> Result<(), String> {
        done(json!({ "op": "activity.set", "card": card }))
    }
    pub fn clear() -> Result<(), String> {
        done(json!({ "op": "activity.clear" }))
    }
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
    std::panic::set_hook(Box::new(|info| {
        let p = info.payload();
        let message = p.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.downcast_ref::<String>().cloned()).unwrap_or_else(|| info.to_string());
        let _ = call(&json!({ "op": "panic", "message": message }));
    }));
    activate().err().map_or(0, fail)
}

#[doc(hidden)]
pub fn __deliver(ptr: u32, len: u32) -> u64 {
    let bytes = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr as usize as *mut u8, len as usize)) };
    let Ok(delivery) = serde_json::from_slice::<Value>(&bytes) else { return fail("Gryt sent a delivery that is not JSON".into()) };
    let n = delivery["handler"].as_u64().unwrap_or(u64::MAX) as usize;
    // No borrow is held while it runs: it may subscribe again, and a trap mid-handler unwinds nothing.
    let Some(handler) = HANDLERS.with(|h| h.borrow_mut().get_mut(n).map(|b| &mut **b as *mut Handler)) else {
        return fail(format!("no handler {n}"));
    };
    let result = unsafe { (*handler)(delivery["payload"].clone()) };
    result.err().map_or(0, fail)
}

/// The three exports Gryt calls. `activate` runs once when the addon is turned on.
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
