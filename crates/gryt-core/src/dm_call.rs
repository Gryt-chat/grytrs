use crate::lang::tr;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ring {
    pub conversation_id: String,
    pub from_id: String,
    pub from_nickname: String,
    pub expires_at: i64,
}

impl Ring {
    pub fn parse(v: &Value) -> Option<Ring> {
        let conversation_id = v.get("conversation_id")?.as_str().filter(|c| !c.is_empty())?;
        let from = v.get("from")?;
        let from_id = from.get("server_user_id")?.as_str()?;
        Some(Ring {
            conversation_id: conversation_id.to_string(),
            from_id: from_id.to_string(),
            from_nickname: from.get("nickname").and_then(Value::as_str).unwrap_or_default().to_string(),
            expires_at: v.get("expires_at").and_then(Value::as_f64).map_or(0, |t| t as i64),
        })
    }

    pub fn expired(&self, now_ms: i64) -> bool {
        self.expires_at <= now_ms
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Withdrawn {
    pub conversation_id: Option<String>,
    pub reason: Option<String>,
    pub ended_by: Option<String>,
}

impl Withdrawn {
    pub fn parse(v: &Value) -> Withdrawn {
        let text = |k: &str| v.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
        Withdrawn { conversation_id: text("conversation_id"), reason: text("reason"), ended_by: text("ended_by") }
    }

    pub fn ends(&self, ring: &Ring) -> bool {
        self.conversation_id.as_deref().is_some_and(|c| c == ring.conversation_id)
    }

    pub fn said(&self) -> Option<&'static str> {
        match self.reason.as_deref() {
            Some("declined") => Some(tr("Call declined")),
            Some("timeout") => Some(tr("No answer")),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_ring_needs_a_conversation_and_who_from() {
        let ring = Ring::parse(&json!({ "conversation_id": "dm_a", "from": { "server_user_id": "u1", "nickname": "Bo" }, "expires_at": 1000 })).unwrap();
        assert_eq!(ring, Ring { conversation_id: "dm_a".into(), from_id: "u1".into(), from_nickname: "Bo".into(), expires_at: 1000 });
        assert!(ring.expired(1000) && !ring.expired(999));
        assert!(Ring::parse(&json!({ "conversation_id": "", "from": { "server_user_id": "u1" } })).is_none());
        assert!(Ring::parse(&json!({ "conversation_id": "dm_a" })).is_none());
        assert!(Ring::parse(&json!({ "conversation_id": "dm_a", "from": {} })).is_none());
    }

    #[test]
    fn only_the_named_conversation_stops_ringing_and_only_some_endings_are_said() {
        let ring = Ring::parse(&json!({ "conversation_id": "dm_a", "from": { "server_user_id": "u1" } })).unwrap();
        let w = |c: Value, r: &str| Withdrawn::parse(&json!({ "conversation_id": c, "reason": r }));
        assert!(w(json!("dm_a"), "answered").ends(&ring));
        assert!(!w(json!("dm_b"), "answered").ends(&ring) && !w(Value::Null, "answered").ends(&ring));
        assert_eq!(["declined", "timeout", "answered", "cancelled"].map(|r| w(json!("dm_a"), r).said()), [Some("Call declined"), Some("No answer"), None, None]);
    }
}
