use std::collections::VecDeque;
use std::ffi::{c_char, c_int, CStr, CString};
use std::sync::Mutex;

use serde_json::{json, Value};

/// Called from any thread the host likes, so the queue is behind a lock.
pub struct GrytSession {
    events: Mutex<VecDeque<Value>>,
}

impl GrytSession {
    fn handle(&self, command: Value) {
        let event = match command.get("type").and_then(Value::as_str) {
            Some("ping") => json!({ "type": "pong", "id": command.get("id") }),
            other => json!({ "type": "error", "message": format!("unknown command {}", other.unwrap_or("without a type")) }),
        };
        self.events.lock().expect("event queue").push_back(event);
    }
}

fn parse(s: *const c_char) -> Option<Value> {
    if s.is_null() {
        return None;
    }
    // SAFETY: the header asks for a NUL-terminated string that outlives the call.
    let text = unsafe { CStr::from_ptr(s) }.to_str().ok()?;
    serde_json::from_str(text).ok()
}

#[unsafe(no_mangle)]
pub extern "C" fn gryt_session_new(config_json: *const c_char) -> *mut GrytSession {
    match parse(config_json) {
        Some(Value::Object(_)) => Box::into_raw(Box::new(GrytSession { events: Mutex::default() })),
        _ => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gryt_session_send_json(session: *mut GrytSession, command_json: *const c_char) -> c_int {
    // SAFETY: a pointer from gryt_session_new that hasn't been freed, or NULL.
    let (Some(session), Some(command)) = (unsafe { session.as_ref() }, parse(command_json)) else { return -1 };
    session.handle(command);
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn gryt_session_poll_event_json(session: *mut GrytSession) -> *mut c_char {
    // SAFETY: as in gryt_session_send_json.
    let Some(session) = (unsafe { session.as_ref() }) else { return std::ptr::null_mut() };
    match session.events.lock().expect("event queue").pop_front() {
        // serde_json escapes NUL, so the text never holds one.
        Some(event) => CString::new(event.to_string()).expect("no NUL in JSON").into_raw(),
        None => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gryt_string_free(s: *mut c_char) {
    if !s.is_null() {
        // SAFETY: only strings this library handed out come back here.
        drop(unsafe { CString::from_raw(s) });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gryt_session_free(session: *mut GrytSession) {
    if !session.is_null() {
        // SAFETY: a pointer from gryt_session_new, freed once.
        drop(unsafe { Box::from_raw(session) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn poll(s: *mut GrytSession) -> Option<Value> {
        let p = gryt_session_poll_event_json(s);
        if p.is_null() {
            return None;
        }
        let v = serde_json::from_str(unsafe { CStr::from_ptr(p) }.to_str().unwrap()).unwrap();
        gryt_string_free(p);
        Some(v)
    }

    #[test]
    fn a_ping_comes_back_as_a_pong_and_junk_is_refused() {
        assert!(gryt_session_new(c"[]".as_ptr()).is_null());
        assert!(gryt_session_new(std::ptr::null()).is_null());
        let s = gryt_session_new(c"{}".as_ptr());
        assert!(!s.is_null());
        assert_eq!(gryt_session_send_json(s, c"not json".as_ptr()), -1);
        assert_eq!(gryt_session_send_json(s, c"{\"type\":\"ping\",\"id\":7}".as_ptr()), 0);
        assert_eq!(gryt_session_send_json(s, c"{\"type\":\"fly\"}".as_ptr()), 0);
        assert_eq!(poll(s), Some(json!({ "type": "pong", "id": 7 })));
        assert_eq!(poll(s).unwrap()["type"], "error");
        assert_eq!(poll(s), None);
        assert_eq!(gryt_session_send_json(std::ptr::null_mut(), c"{}".as_ptr()), -1);
        gryt_session_free(s);
    }
}
