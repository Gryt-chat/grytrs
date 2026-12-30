pub use gryt_session::inbox::*;
use gryt_session::state::ServerState;
use gryt_session::storage::Storage;
use serde_json::Value;

use crate::sealed::{self, Files};

pub fn keep_keys(store: &dyn Storage, host: &str, files: &Files) {
    for (conversation_id, id, key) in picture_keys(store, host) {
        sealed::keep(files, &conversation_id, [(id, key)]);
    }
}

pub fn from_message(host: &str, st: &ServerState, m: &gryt_core::protocol::Message, banner: &Value, files: &Files) -> Notice {
    gryt_session::inbox::from_message(host, st, m, banner, |a| {
        let picture = crate::file_json(a, &|id, thumb| sealed::link(files, id, thumb).unwrap_or_default());
        (picture, a.open_sealed.then(|| sealed::key(files, &a.file_id)).flatten())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_store::Memory;
    use gryt_core::sealed_attachment::SealedAttachmentKey;
    use serde_json::json;

    #[test]
    fn a_sealed_picture_can_be_opened_after_a_restart() {
        let store = Memory::default();
        store.put_seed(&[7; 32]).unwrap();
        let key: SealedAttachmentKey = serde_json::from_value(json!({ "id": "sealed", "key": "k", "iv": "i" })).unwrap();
        let sent = add(Some(&store), Notice { picture: Some(json!({ "id": "file" })), key: Some(key.clone()), id: "a".into(), host: "h".into(), conversation_id: Some("c".into()), at: 1, ..Default::default() }).unwrap();
        assert!(!sent.to_string().contains("sealed"), "the key stays in the store");
        let files = crate::sealed::Files::default();
        keep_keys(&store, "h", &files);
        assert_eq!(crate::sealed::key(&files, "file"), Some(key));
    }
}
