use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::duplex::Claimed;
use crate::game::serve_game;
use crate::hub::{Hub, SlotState};

pub const SLOT_COUNT: usize = 10;
const MAX_GAMES: usize = 16;

#[derive(Debug)]
pub struct Held;

pub trait Platform: Send {
    fn claim(&mut self, slot: usize) -> Result<Arc<dyn Claimed>, Held>;
    fn worth_retrying(&mut self, slot: usize) -> bool;
}

struct State {
    platform: Box<dyn Platform>,
    held: Option<Arc<dyn Claimed>>,
    slot: Option<usize>,
}

pub struct Slots {
    state: Mutex<State>,
    hub: Arc<Hub>,
    stop: Arc<AtomicBool>,
    games: Arc<Mutex<usize>>,
}

impl Slots {
    pub fn new(platform: Box<dyn Platform>, hub: Arc<Hub>, stop: Arc<AtomicBool>) -> Arc<Self> {
        Arc::new(Self { state: Mutex::new(State { platform, held: None, slot: None }), hub, stop, games: Arc::new(Mutex::new(0)) })
    }

    pub fn run(self: &Arc<Self>, every: Duration) {
        while !self.stop.load(Ordering::Relaxed) {
            self.tick();
            let mut waited = Duration::ZERO;
            while waited < every && !self.stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(50));
                waited += Duration::from_millis(50);
            }
        }
    }

    fn tick(self: &Arc<Self>) {
        let mut st = self.state.lock().expect("slots");
        if self.stop.load(Ordering::Relaxed) {
            return;
        }
        if st.held.as_ref().is_some_and(|h| !h.still_ours()) {
            if let Some(h) = st.held.take() {
                h.release();
            }
            st.slot = None;
        }
        if st.slot != Some(0) {
            let limit = st.slot.unwrap_or(SLOT_COUNT);
            for slot in 0..limit {
                if !st.platform.worth_retrying(slot) {
                    continue;
                }
                let Ok(claimed) = st.platform.claim(slot) else { continue };
                if let Some(old) = st.held.replace(claimed.clone()) {
                    old.release();
                }
                st.slot = Some(slot);
                let this = self.clone();
                std::thread::spawn(move || this.accept(&*claimed));
                break;
            }
        }
        self.hub.set_state(SlotState { holding: st.held.is_some(), slot: st.slot.unwrap_or(0) });
    }

    fn accept(self: &Arc<Self>, claimed: &dyn Claimed) {
        while let Ok(Some(stream)) = claimed.accept() {
            {
                let mut games = self.games.lock().expect("games");
                if *games >= MAX_GAMES {
                    continue;
                }
                *games += 1;
            }
            let this = self.clone();
            std::thread::spawn(move || {
                serve_game(stream, &this.stop, &|e| this.hub.activity(e));
                *this.games.lock().expect("games") -= 1;
            });
        }
    }

    pub fn release(&self) {
        let mut st = self.state.lock().expect("slots");
        if let Some(h) = st.held.take() {
            h.release();
        }
        st.slot = None;
    }
}
