use std::collections::HashMap;
use std::sync::Mutex;

use gryt_core::seed::SEED_BYTES;
use gryt_session::storage::Storage;

#[derive(Default)]
pub struct Memory {
    pub values: Mutex<HashMap<String, Vec<u8>>>,
    pub seed: Mutex<Option<[u8; SEED_BYTES]>>,
    pub seed_fails: bool,
    pub unreachable: std::sync::atomic::AtomicBool,
    pub deletes_fail: std::sync::atomic::AtomicBool,
}

impl Storage for Memory {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(self.values.lock().unwrap().get(key).cloned())
    }
    fn put(&self, key: &str, value: &[u8]) -> Result<(), String> {
        self.values.lock().unwrap().insert(key.into(), value.to_vec());
        Ok(())
    }
    fn delete(&self, key: &str) -> Result<(), String> {
        if self.deletes_fail.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("busy".into());
        }
        self.values.lock().unwrap().remove(key);
        Ok(())
    }
    fn seed(&self) -> Result<Option<[u8; SEED_BYTES]>, String> {
        if self.unreachable.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(gryt_core::lang::tr(gryt_session::storage::BACKUP_UNREACHABLE).into());
        }
        Ok(*self.seed.lock().unwrap())
    }
    fn put_seed(&self, seed: &[u8; SEED_BYTES]) -> Result<(), String> {
        if self.seed_fails {
            return Err("locked".into());
        }
        *self.seed.lock().unwrap() = Some(*seed);
        self.unreachable.store(false, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }
}
