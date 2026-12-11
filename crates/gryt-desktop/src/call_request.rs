use std::sync::Mutex;

static PENDING: Mutex<Option<(String, String)>> = Mutex::new(None);

pub fn request(host: &str, server_user_id: &str) {
    *PENDING.lock().expect("call request") = Some((host.to_string(), server_user_id.to_string()));
}

pub fn waiting() -> bool {
    PENDING.lock().expect("call request").is_some()
}

pub fn take(host: &str, server_user_id: &str) -> bool {
    let mut pending = PENDING.lock().expect("call request");
    let matches = pending.as_ref().is_some_and(|(h, u)| h == host && u == server_user_id);
    if matches {
        *pending = None;
    }
    matches
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_taken_once_and_only_by_its_own_conversation() {
        request("a.test", "u1");
        assert!(!take("b.test", "u1") && !take("a.test", "u2"));
        assert!(waiting() && take("a.test", "u1"));
        assert!(!waiting() && !take("a.test", "u1"));
    }
}
