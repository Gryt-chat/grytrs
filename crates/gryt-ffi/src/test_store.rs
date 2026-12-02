use std::collections::HashMap;
use std::sync::Mutex;

use gryt_core::seed::SEED_BYTES;
use gryt_session::storage::Storage;

#[derive(Default)]
pub struct Memory {
    pub values: Mutex<HashMap<String, Vec<u8>>>,
    pub seed: Mutex<Option<[u8; SEED_BYTES]>>,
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
        self.values.lock().unwrap().remove(key);
        Ok(())
    }
    fn seed(&self) -> Result<Option<[u8; SEED_BYTES]>, String> {
        Ok(*self.seed.lock().unwrap())
    }
    fn put_seed(&self, seed: &[u8; SEED_BYTES]) -> Result<(), String> {
        *self.seed.lock().unwrap() = Some(*seed);
        Ok(())
    }
}
