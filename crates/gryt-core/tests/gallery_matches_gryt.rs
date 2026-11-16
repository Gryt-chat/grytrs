//! `gallery_fixtures.json` is what the client's own `lightboxGallery.ts` and
//! `memberInvite.ts` give, in Gryt's dev Electron through a dynamic import over
//! CDP: 200 messages with pictures, videos, SVGs and other files, some still
//! processing, refused or sealed, and 200 invites revoked, live or deleted.

use gryt_core::gallery::{gallery_of, invite_state, MemberInvite};
use gryt_core::protocol::Attachment;
use serde_json::Value;

#[test]
fn galleries_match_gryt() {
    let f: Value = serde_json::from_str(include_str!("gallery_fixtures.json")).unwrap();
    for (n, g) in f["galleries"].as_array().unwrap().iter().enumerate() {
        let ids: Vec<String> = g["ids"].as_array().map(|a| a.iter().map(|v| v.as_str().unwrap().to_string()).collect()).unwrap_or_default();
        let enriched: Vec<Attachment> = serde_json::from_value(g["enriched"].clone()).unwrap();
        let has_host = g["host"].as_str().is_some_and(|h| !h.is_empty());
        let got = gallery_of(&ids, &enriched, has_host);
        let want = g["items"].as_array().unwrap();
        assert_eq!(got.len(), want.len(), "gallery {n}");
        for (item, w) in got.iter().zip(want) {
            assert_eq!(item.kind, w["kind"].as_str().unwrap(), "gallery {n}");
            assert_eq!(item.name, w["name"].as_str().unwrap(), "gallery {n}");
            assert_eq!(item.file_id, w["fileId"].as_str().unwrap(), "gallery {n}");
            assert_eq!(item.local.as_deref(), w.get("local").and_then(Value::as_str), "gallery {n}");
            assert_eq!(item.has_thumbnail, w["hasThumbnail"].as_bool().unwrap(), "gallery {n}");
        }
    }
}

#[test]
fn invites_match_gryt() {
    let f: Value = serde_json::from_str(include_str!("gallery_fixtures.json")).unwrap();
    for (n, c) in f["invites"].as_array().unwrap().iter().enumerate() {
        let i = &c["invite"];
        let state = invite_state(&MemberInvite {
            code: i["code"].as_str().unwrap().to_string(),
            note: i["note"].as_str().map(str::to_string),
            revoked: i["revoked"].as_bool(),
            uses_consumed: i["usesConsumed"].as_u64(),
            max_uses: i["maxUses"].as_u64(),
        });
        let w = &c["state"];
        assert_eq!(state.label, w["label"].as_str().unwrap(), "invite {n}");
        assert_eq!(state.dead, w["dead"].as_bool().unwrap(), "invite {n}");
        assert_eq!(state.reason, w["reason"].as_str(), "invite {n}");
        assert_eq!(state.hint, w["hint"].as_str().unwrap(), "invite {n}");
    }
}
