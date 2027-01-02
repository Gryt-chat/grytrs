use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

use serde_json::{Map, Value};

use crate::dm_archive::Content;
use crate::sealed_attachment::{self, SealedAttachmentKey};

pub type Later<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait Uploads: Send + Sync {
    fn gone<'a>(&'a self, id: &'a str) -> Later<'a, bool>;
    fn upload(&self, sealed: Vec<u8>) -> Later<'_, Result<String, String>>;
}

pub async fn gone_at(url: &str) -> bool {
    let r = crate::http::send_with_headers("GET", url, 64 * 1024, None, None, &[("Range", "bytes=0-0")]).await;
    matches!(r, Ok(r) if r.status == 404 || r.status == 410)
}

// The server sweeps an upload no message names after half an hour, so a held send can outlive its files.
pub async fn refile(uploads: &dyn Uploads, conversation_id: &str, content: &mut Content, ids: &mut [String], local: &mut BTreeMap<String, String>) -> bool {
    let (Content::Message { attachments: Some(files), .. } | Content::Edit { attachments: Some(files), .. }) = content else { return false };
    let mut swapped: Vec<(String, String, Value)> = Vec::new();
    for id in ids.iter_mut() {
        let Some(path) = local.get(id.as_str()).cloned() else { continue };
        let Some(key) = files.get(id.as_str()).and_then(|k| serde_json::from_value::<SealedAttachmentKey>(k.clone()).ok()) else { continue };
        if !uploads.gone(id).await {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let (sealed, mut fresh) = sealed_attachment::seal(&bytes, conversation_id, key.name.as_deref(), key.mime.as_deref(), key.width.zip(key.height));
        fresh.voice = key.voice;
        let Ok(new_id) = uploads.upload(sealed).await else { continue };
        local.remove(id.as_str());
        local.insert(new_id.clone(), path);
        let old = std::mem::replace(id, new_id.clone());
        swapped.push((old, new_id, serde_json::to_value(fresh).expect("a key serializes")));
    }
    if swapped.is_empty() {
        return false;
    }
    *files = std::mem::take(files)
        .into_iter()
        .map(|(id, key)| match swapped.iter().find(|(old, ..)| *old == id) {
            Some((_, new_id, fresh)) => (new_id.clone(), fresh.clone()),
            None => (id, key),
        })
        .collect::<Map<String, Value>>();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Server {
        gone: Vec<String>,
        put: Mutex<Vec<Vec<u8>>>,
    }

    impl Uploads for Server {
        fn gone<'a>(&'a self, id: &'a str) -> Later<'a, bool> {
            Box::pin(async move { self.gone.iter().any(|g| g == id) })
        }
        fn upload(&self, sealed: Vec<u8>) -> Later<'_, Result<String, String>> {
            let mut put = self.put.lock().unwrap();
            put.push(sealed);
            let id = format!("new{}", put.len());
            Box::pin(async move { Ok(id) })
        }
    }

    fn sealed(bytes: &[u8], name: &str) -> Value {
        let (_, mut key) = sealed_attachment::seal(bytes, "c1", Some(name), Some("audio/mp4"), None);
        key.voice = Some(crate::voice_note::VoiceNote::new(2.0, &[0.0, 1.0]));
        serde_json::to_value(key).unwrap()
    }

    #[tokio::test]
    async fn a_swept_upload_is_sealed_again_from_the_file_on_disk_and_the_rest_stay() {
        let dir = std::env::temp_dir().join(format!("gryt-refile-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("voice.m4a");
        std::fs::write(&path, b"a voice message").unwrap();
        let files: Map<String, Value> = [("old", sealed(b"a voice message", "voice.m4a")), ("kept", sealed(b"x", "kept.m4a")), ("still", sealed(b"y", "still.m4a"))].into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        let mut content = Content::Message { id: "m1".into(), text: "hei".into(), reply_to: None, attachments: Some(files.clone()) };
        let mut ids = vec!["old".to_string(), "still".to_string()];
        let mut local: BTreeMap<String, String> = [("old", path.to_string_lossy().into_owned()), ("still", "nowhere".into())].into_iter().map(|(k, v)| (k.into(), v)).collect();
        let server = Server { gone: vec!["old".into()], ..Default::default() };
        assert!(refile(&server, "c1", &mut content, &mut ids, &mut local).await);
        assert_eq!(ids, ["new1", "still"]);
        assert_eq!(local.keys().collect::<Vec<_>>(), ["new1", "still"]);
        let Content::Message { attachments: Some(now), .. } = &content else { panic!() };
        assert_eq!((&now["kept"], &now["still"]), (&files["kept"], &files["still"]));
        let key: SealedAttachmentKey = serde_json::from_value(now["new1"].clone()).unwrap();
        let was: SealedAttachmentKey = serde_json::from_value(files["old"].clone()).unwrap();
        assert_eq!((key.name.as_deref(), key.voice.as_ref()), (Some("voice.m4a"), was.voice.as_ref()));
        let put = server.put.lock().unwrap();
        assert_eq!(sealed_attachment::open(&put[0], "c1", &key).unwrap(), b"a voice message");
        assert!(!refile(&Server::default(), "c1", &mut content, &mut ids, &mut local).await, "nothing gone, nothing sent");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
