use std::sync::{Arc, Mutex};

use crate::packs;

#[derive(Clone)]
struct Follow {
    choice: String,
    system: Vec<String>,
    unfinished: bool,
    changed: Arc<dyn Fn() + Send + Sync>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Getting {
    Nothing,
    Now,
    Failed,
}

static FOLLOW: Mutex<Option<Follow>> = Mutex::new(None);
static GETTING: Mutex<Getting> = Mutex::new(Getting::Nothing);

// Shows the language if it's here and fetches it if it isn't, or if there's a newer one. changed comes on another thread.
pub fn follow(choice: &str, system: &[String], unfinished: bool, changed: impl Fn() + Send + Sync + 'static) -> &'static str {
    *FOLLOW.lock().expect("language") = Some(Follow { choice: choice.into(), system: system.to_vec(), unfinished, changed: Arc::new(changed) });
    show();
    super::code()
}

pub fn getting() -> Getting {
    *GETTING.lock().expect("language")
}

// After the index or the folder changed.
pub fn again() {
    let before = super::code();
    if let Some(f) = show().filter(|_| super::code() != before || getting() == Getting::Now) {
        (f.changed)();
    }
}

fn show() -> Option<Follow> {
    let f = FOLLOW.lock().expect("language").clone()?;
    super::set(&f.choice, &f.system, f.unfinished);
    let code = super::resolve(&f.choice, &f.system, f.unfinished);
    let mut getting = GETTING.lock().expect("language");
    if *getting == Getting::Now {
        return Some(f);
    }
    *getting = Getting::Nothing;
    let built_in = super::FILES.iter().any(|b| b.0 == code);
    if let Some(language) = packs::current().languages.iter().find(|l| l.code == code && !built_in && !l.held()) {
        *getting = Getting::Now;
        std::thread::spawn(move || fetch(language));
    }
    Some(f)
}

fn fetch(language: &'static packs::Language) {
    let got = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string()).and_then(|rt| rt.block_on(language.fetch()));
    if let Err(e) = &got {
        eprintln!("language {}: {e}", language.code);
    }
    super::forget(&language.code);
    *GETTING.lock().expect("language") = Getting::Nothing;
    let follow = if got.is_ok() { show() } else { FOLLOW.lock().expect("language").clone() };
    if got.is_err() {
        *GETTING.lock().expect("language") = Getting::Failed;
    }
    if let Some(f) = follow {
        (f.changed)();
    }
}
