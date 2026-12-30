use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{canvas, div, prelude::*, px, AnyElement, Context, Window};
use gryt_core::lang::tr;
use gryt_core::trf;
use gryt_core::voice_note::{VoiceNote, MAX_SECONDS, NAME};

use crate::theme::{self as t, rgb};
use crate::ui::Release;
use crate::{icons, ui, Client, Panel, Shared};

#[cfg(target_os = "macos")]
#[path = "voice_recorder_mac.rs"]
mod imp;
#[cfg(windows)]
#[path = "voice_recorder_win.rs"]
mod imp;
#[cfg(not(any(target_os = "macos", windows)))]
#[path = "voice_recorder_off.rs"]
mod imp;

pub enum Permission {
    Granted,
    Denied,
    // Not asked for yet, or asked and not answered.
    Waiting,
}

const TICK: Duration = Duration::from_millis(100);
const BAR: f32 = 3.0;
const STEP: f32 = 6.0;

type Key = (String, String);

struct Recording {
    path: PathBuf,
    levels: Vec<f64>,
    seconds: f64,
    since: Instant,
    engine: Option<imp::Engine>,
    sending: bool,
}

impl Recording {
    fn stop(&mut self) {
        if let Some(engine) = self.engine.take() {
            self.seconds = self.since.elapsed().as_secs_f64();
            engine.stop();
        }
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.stop();
    }
}

// One a chat, kept here so leaving the chat stops it without losing it.
thread_local!(static KEPT: RefCell<HashMap<Key, Recording>> = RefCell::default());

pub fn available() -> bool {
    imp::AVAILABLE
}

// Where the message box sends. A sealed file carries the wave in its key; any other upload sends it alongside.
fn chat(st: &Shared) -> Option<Key> {
    let id = match (st.panel, &st.dm_open) {
        (Panel::Messages, Some(dm)) if st.mls.is_some() => dm,
        _ => st.open.as_ref()?,
    };
    Some((st.host.clone(), id.clone()))
}

pub fn offered(st: &Shared) -> bool {
    available() && st.editing.is_none() && chat(st).is_some()
}

// From 48 dB under the loudest up to 6 dB under it, as on the phones.
fn level(db: f64) -> f64 {
    ((db + 48.0) / 42.0).clamp(0.0, 1.0)
}

// What a crash or a quit left behind.
fn sweep() {
    let old = |e: &std::fs::DirEntry| e.metadata().and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|d| d > Duration::from_secs(86_400)));
    for e in std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with("gryt-voice-") && old(&e) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn time(seconds: f64) -> String {
    format!("{}:{:02}", seconds as u64 / 60, seconds as u64 % 60)
}

impl Client {
    pub fn voice_note(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = chat(&self.shared.lock().expect("ui state")) else { return };
        match what {
            "start" => self.record(key, cx),
            "stop" => KEPT.with_borrow_mut(|k| k.get_mut(&key).map(Recording::stop)).unwrap_or_default(),
            "drop" => {
                if let Some(gone) = KEPT.with_borrow_mut(|k| k.remove(&key)) {
                    let path = gone.path.clone();
                    drop(gone);
                    let _ = std::fs::remove_file(path);
                }
            }
            "send" => self.send_voice_note(key, window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn record(&mut self, key: Key, cx: &mut Context<Self>) {
        if self.call_server().0.lock().expect("ui state").in_voice.is_some() {
            return self.toast_bad("voice-note", tr("You\u{2019}re in a call. Hang up to record a voice message."));
        }
        if KEPT.with_borrow(|k| k.contains_key(&key)) {
            return;
        }
        cx.spawn(async move |this, cx| {
            imp::ask();
            loop {
                match imp::permission() {
                    Permission::Granted => break,
                    Permission::Waiting => cx.background_executor().timer(TICK).await,
                    Permission::Denied => {
                        let _ = this.update(cx, |c, cx| {
                            let why = if cfg!(windows) {
                                tr("Gryt can\u{2019}t use your microphone. Allow it in Settings, under Privacy & security > Microphone.")
                            } else {
                                tr("Gryt can\u{2019}t use your microphone. Allow it in System Settings, under Privacy & Security.")
                            };
                            c.toast_bad("voice-note", why);
                            cx.notify();
                        });
                        return;
                    }
                }
            }
            sweep();
            let path = std::env::temp_dir().join(format!("gryt-voice-{}-{}.m4a", std::process::id(), crate::now_ms()));
            let mic = crate::user_store_file::read().get("micID", serde_json::json!("default")).as_str().unwrap_or("default").to_string();
            match imp::Engine::start(&path, &mic) {
                Ok(engine) => KEPT.with_borrow_mut(|k| drop(k.insert(key.clone(), Recording { path, levels: Vec::new(), seconds: 0.0, since: Instant::now(), engine: Some(engine), sending: false }))),
                Err(why) => {
                    eprintln!("voicenote {why}");
                    let _ = this.update(cx, |c, cx| {
                        c.toast_bad("voice-note", tr("Couldn\u{2019}t record from your microphone."));
                        cx.notify();
                    });
                    return;
                }
            }
            while this.update(cx, |c, cx| c.listen(&key, cx)).unwrap_or(false) {
                cx.background_executor().timer(TICK).await;
            }
        })
        .detach();
    }

    // Leaving the chat or joining a call stops it. What's recorded stays in the box.
    fn listen(&mut self, key: &Key, cx: &mut Context<Self>) -> bool {
        let here = chat(&self.shared.lock().expect("ui state")).as_ref() == Some(key) && self.call_server().0.lock().expect("ui state").in_voice.is_none();
        cx.notify();
        KEPT.with_borrow_mut(|k| {
            let Some(r) = k.get_mut(key) else { return false };
            let Some(engine) = &r.engine else { return false };
            r.seconds = r.since.elapsed().as_secs_f64();
            r.levels.push(level(engine.db()));
            if !here || !engine.recording() || r.seconds >= f64::from(MAX_SECONDS) {
                r.stop();
            }
            r.engine.is_some()
        })
    }

    fn send_voice_note(&mut self, key: Key, window: &mut Window, cx: &mut Context<Self>) {
        let ready = KEPT.with_borrow_mut(|k| k.get_mut(&key).filter(|r| !r.sending).map(|r| {
            r.stop();
            r.sending = true;
        }));
        if ready.is_none() {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            // The file isn't whole until the recorder says so.
            for _ in 0..30 {
                if imp::written() {
                    break;
                }
                cx.background_executor().timer(TICK).await;
            }
            let _ = this.update_in(cx, |c, window, cx| {
                if chat(&c.shared.lock().expect("ui state")).as_ref() == Some(&key) {
                    c.hand_over(&key, window, cx);
                } else {
                    KEPT.with_borrow_mut(|k| k.get_mut(&key).map(|r| r.sending = false));
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn hand_over(&mut self, key: &Key, window: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = KEPT.with_borrow_mut(|k| k.remove(key)) else { return };
        let Some(size) = std::fs::metadata(&r.path).ok().map(|m| m.len()).filter(|n| *n > 0) else {
            return self.toast_bad("voice-note", tr("Couldn\u{2019}t record from your microphone."));
        };
        let file = crate::composer::Staged { path: r.path.clone(), name: NAME.into(), size, mime: "audio/mp4", kept: None, url: None, voice: Some(VoiceNote::new(r.seconds, &r.levels)) };
        self.composer.update(cx, |c, cx| {
            c.staged.push(file);
            c.submit_now(window, cx);
        });
    }
}

// Every level so far, or the newest that fit.
fn wave(levels: Vec<f64>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let fit = (f32::from(b.size.width) / STEP) as usize;
            for (i, level) in levels[levels.len().saturating_sub(fit)..].iter().enumerate() {
                let tall = (*level as f32 * f32::from(b.size.height)).max(BAR);
                let at = gpui::point(b.origin.x + px(i as f32 * STEP), b.center().y - px(tall / 2.0));
                window.paint_quad(gpui::fill(gpui::Bounds::new(at, gpui::size(px(BAR), px(tall))), rgb(t::ON_ACCENT)).corner_radii(px(BAR / 2.0)));
            }
        },
    )
    .flex_1()
    .h(px(28.0))
}

// The message box while there's a recording in it, as on the phones: all of it in the accent.
pub fn bar(st: &Shared, press: crate::composer::Keyed) -> Option<AnyElement> {
    let key = chat(st)?;
    let (levels, seconds, live, sending) = KEPT.with_borrow(|k| k.get(&key).map(|r| (r.levels.clone(), r.seconds, r.engine.is_some(), r.sending)))?;
    let said = if live { trf!("Recording, {time}", time = time(seconds)) } else { trf!("Recorded, {time}", time = time(seconds)) };
    let button = |id: &'static str, label: &'static str, wide: f32, glyph: AnyElement, what: &'static str| {
        let press = press.clone();
        crate::fade::fill(div().id(id).role(gpui::Role::Button).aria_label(label), rgb(t::ON_ACCENT), gpui::Hsla::from(rgb(t::ON_ACCENT)).opacity(0.85))
            .flex()
            .flex_none()
            .w(px(wide))
            .h(px(34.0))
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .child(glyph)
            .on_release(move |_, _, _| press(what))
    };
    let send = if sending { ui::spinner("voice-sending", 18.0).into_any_element() } else { icons::icon(icons::ARROW_UP_BOLD, 16.0, t::ACCENT_9).into_any_element() };
    Some(
        div()
            .id("voice-bar")
            .flex()
            .flex_1()
            .min_w(px(0.0))
            .h(px(44.0))
            .items_center()
            .gap(px(9.0))
            .px(px(5.0))
            .rounded(px(22.0))
            .bg(rgb(t::ACCENT_9))
            .child(button("voice-drop", tr("Throw away"), 34.0, icons::icon(icons::TRASH_SIMPLE_FILL, 17.0, t::ACCENT_9).into_any_element(), "voice:drop"))
            .child(wave(levels))
            .child(div().id("voice-time").aria_label(said).flex_none().text_size(px(14.0)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).font_features(gpui::FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)]))).text_color(rgb(t::ON_ACCENT)).child(time(seconds)))
            .child(button("voice-send", tr("Send voice message"), 50.0, send, "voice:send"))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_is_nothing_and_loud_is_full() {
        assert_eq!((level(-160.0), level(-48.0), level(-27.0), level(0.0)), (0.0, 0.0, 0.5, 1.0));
        assert_eq!((time(0.4), time(64.9), time(600.0)), ("0:00".into(), "1:04".into(), "10:00".into()));
    }
}
