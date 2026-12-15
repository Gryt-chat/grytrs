use std::collections::HashMap;

// Keeps an item drawn after it leaves its list until its exit has run, like framer-motion's AnimatePresence.
pub struct Presence<T> {
    shown: HashMap<String, (i64, T)>,
    leaving: Vec<Gone<T>>,
}

pub struct Gone<T> {
    pub key: String,
    pub since: i64,
    pub item: T,
}

impl<T> Default for Presence<T> {
    fn default() -> Self {
        Self { shown: HashMap::new(), leaving: Vec::new() }
    }
}

impl<T: Clone> Presence<T> {
    // Returns when each live item first appeared, in the order given.
    pub fn step(&mut self, live: &[(String, T)], now: i64, exit_ms: f32) -> Vec<i64> {
        let here = |key: &str| live.iter().any(|(k, _)| k == key);
        self.leaving.retain(|g| ((now - g.since) as f32) < exit_ms && !here(&g.key));
        let gone: Vec<String> = self.shown.keys().filter(|k| !here(k)).cloned().collect();
        for key in gone {
            if let Some((_, item)) = self.shown.remove(&key) {
                self.leaving.push(Gone { key, since: now, item });
            }
        }
        live.iter()
            .map(|(key, item)| {
                let entry = self.shown.entry(key.clone()).or_insert((now, item.clone()));
                entry.1 = item.clone();
                entry.0
            })
            .collect()
    }

    pub fn leaving(&self) -> &[Gone<T>] {
        &self.leaving
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn live(keys: &[&str]) -> Vec<(String, u32)> {
        keys.iter().enumerate().map(|(i, k)| (k.to_string(), i as u32)).collect()
    }

    #[test]
    fn an_item_keeps_its_first_sight_and_lingers_for_its_exit() {
        let mut p = Presence::default();
        assert_eq!(p.step(&live(&["a"]), 100, 400.0), vec![100]);
        assert_eq!(p.step(&live(&["a", "b"]), 150, 400.0), vec![100, 150]);
        p.step(&live(&["b"]), 200, 400.0);
        assert_eq!(p.leaving().iter().map(|g| (g.key.as_str(), g.since, g.item)).collect::<Vec<_>>(), vec![("a", 200, 0)]);
        p.step(&live(&["b"]), 599, 400.0);
        assert_eq!(p.leaving().len(), 1);
        p.step(&live(&["b"]), 600, 400.0);
        assert!(p.leaving().is_empty());
    }

    #[test]
    fn coming_back_mid_exit_enters_again() {
        let mut p = Presence::default();
        p.step(&live(&["a"]), 0, 400.0);
        p.step(&live(&[]), 100, 400.0);
        assert_eq!(p.step(&live(&["a"]), 200, 400.0), vec![200]);
        assert!(p.leaving().is_empty());
    }
}
