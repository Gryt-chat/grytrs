use std::collections::BTreeMap;

use crate::config::{self, Profile, SHARED_STORAGE, Store, go_quote};
use crate::docker;
use crate::env::FILESYSTEM_BUCKET;

impl Store {
    fn uploads_bucket(&self, p: &Profile) -> String {
        if let Some(bucket) = p.extra_env.get("S3_BUCKET").map(|b| b.trim()).filter(|b| !b.is_empty()) {
            return bucket.into();
        }
        if p.storage_backend == SHARED_STORAGE {
            if let Ok(s) = self.secrets() {
                if !s.bucket.is_empty() {
                    return s.bucket;
                }
            }
        }
        FILESYSTEM_BUCKET.into()
    }

    /// config.SettleStorage: a server that has copied its uploads off S3 moves to filesystem.
    pub fn settle_storage(&self, mut p: Profile) -> Result<Option<Profile>, String> {
        if p.storage_backend != SHARED_STORAGE && p.storage_backend != "s3" {
            return Ok(None);
        }
        let bucket = self.uploads_bucket(&p);
        if !self.server_dir(&p.id).join("data").join(&bucket).join(".migrated-from-minio").exists() {
            return Ok(None);
        }
        let mut extra: BTreeMap<String, String> =
            p.extra_env.into_iter().filter(|(k, _)| !k.starts_with("S3_")).collect();
        if bucket != FILESYSTEM_BUCKET {
            extra.insert("S3_BUCKET".into(), bucket);
        }
        p.storage_backend = "filesystem".into();
        p.extra_env = extra;
        self.save(&mut p)?;
        self.write_env(&p)?;
        Ok(Some(p))
    }

    pub fn settle_all_storage(&self) -> Result<Vec<Profile>, String> {
        let mut moved = Vec::new();
        for p in self.list()? {
            if let Some(settled) = self.settle_storage(p)? {
                moved.push(settled);
            }
        }
        Ok(moved)
    }

    /// An unreadable profile counts as using the store: dropping one in use loses its uploads.
    pub fn uses_shared_store(&self) -> bool {
        self.list().map_or(true, |ps| ps.iter().any(|p| p.storage_backend == SHARED_STORAGE))
    }

    pub fn write_shared_compose(&self) -> Result<(), String> {
        let dir = self.shared_dir();
        config::mkdir_private(&dir).map_err(|e| e.to_string())?;
        let mut store = String::new();
        if self.uses_shared_store() {
            let s = self.secrets()?;
            store = include_str!("minio.yaml")
                .replace("{user}", &s.minio_user)
                .replace("{bucket}", &s.bucket)
                .replace("{password}", &s.minio_password);
        }
        let content = include_str!("shared.yaml")
            .replace("{tag}", self.preferences().image_tag())
            .replace("{advertise}", &crate::create::local_ipv4().join(","))
            .replace("{store}", &store);
        config::write_private(&dir.join("compose.yaml"), content.as_bytes()).map_err(|e| e.to_string())
    }
}

pub fn find(profiles: Vec<Profile>, id: &str) -> Option<Profile> {
    profiles.into_iter().find(|p| p.id == config::slug(id))
}

pub fn run_cli(store: &Store, args: &[String]) -> i32 {
    if args.len() != 1 || args[0].starts_with('-') {
        eprintln!("usage: gryt start <server-id>");
        return 1;
    }
    match run(store, &args[0]) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("gryt: {e}");
            1
        }
    }
}

fn run(store: &Store, id: &str) -> Result<(), String> {
    for p in store.settle_all_storage()? {
        println!("{} keeps its uploads on disk now.", p.name);
    }
    let Some(profile) = find(store.list()?, id) else {
        return Err(format!("server {} not found. Run gryt list to see the servers on this machine", go_quote(id)));
    };
    docker::available()?;
    store.write_shared_compose()?;
    println!("Starting the shared voice server.");
    docker::compose(&store.shared_dir(), &["up", "--detach", "--remove-orphans"])
        .map_err(|e| format!("starting the shared voice server: {e}"))?;
    store.write_compose(&profile)?;
    println!("Starting {}.", profile.name);
    docker::compose(&store.server_dir(&profile.id), &["up", "--detach", "--remove-orphans"])
        .map_err(|e| format!("starting {}: {e}", profile.name))?;
    println!("\n{} is up on {}.", profile.name, profile.address());
    Ok(())
}
