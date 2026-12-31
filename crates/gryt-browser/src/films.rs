use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use gryt_core::fmp4::{self, Cutter, Piece};
use gryt_core::page_list::{Clock, Film, Part};
use serde_json::Value;

// How much of a film is offered to the apps, around what's shown now, in seconds.
const BEFORE: f64 = 4.0;
const AHEAD: f64 = 40.0;
// How much is kept here for someone who skips back, in bytes.
const MAX_KEPT: usize = 160 << 20;
const MAX_FILMS: usize = 6;

// Catches the pieces of a film as the site's own player gets them, and tells how far the player has come.
// The apps can only play H.264, so sites are told that's all there is.
pub const SCRIPT: &str = r#"(() => {
  const raw = window.grytFilm;
  if (!raw || !window.MediaSource) return;
  delete window.grytFilm;
  const tell = (v) => raw(JSON.stringify(v));
  const other = (t) => /vp0?[89]|av01|hev1|hvc1|dvh/i.test(String(t));
  const can = MediaSource.isTypeSupported;
  MediaSource.isTypeSupported = (t) => !other(t) && can.call(MediaSource, t);
  const play = HTMLMediaElement.prototype.canPlayType;
  HTMLMediaElement.prototype.canPlayType = function (t) { return other(t) ? '' : play.call(this, t); };
  const info = navigator.mediaCapabilities?.decodingInfo;
  if (info) navigator.mediaCapabilities.decodingInfo = (c) => (other(c?.video?.contentType) ? Promise.resolve({ supported: false, smooth: false, powerEfficient: false }) : info.call(navigator.mediaCapabilities, c));
  const films = new WeakMap(), links = new Map(), direct = new WeakMap(), buffers = new WeakMap();
  const name = (m) => films.get(m) ?? (films.set(m, Math.random().toString(36).slice(2, 12)), films.get(m));
  const link = URL.createObjectURL;
  URL.createObjectURL = function (o) { const u = link.call(this, o); if (o instanceof MediaSource) links.set(u, name(o)); return u; };
  const object = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, 'srcObject');
  Object.defineProperty(HTMLMediaElement.prototype, 'srcObject', { ...object, set(o) { if (o instanceof MediaSource) direct.set(this, name(o)); else direct.delete(this); object.set.call(this, o); } });
  const add = MediaSource.prototype.addSourceBuffer;
  MediaSource.prototype.addSourceBuffer = function (t) { const b = add.call(this, t); if (/^video\/mp4/i.test(t)) buffers.set(b, name(this)); return b; };
  const text = (b) => { if (b.toBase64) return b.toBase64(); let s = ''; for (let i = 0; i < b.length; i += 32768) s += String.fromCharCode(...b.subarray(i, i + 32768)); return btoa(s); };
  const append = SourceBuffer.prototype.appendBuffer;
  SourceBuffer.prototype.appendBuffer = function (d) {
    const film = buffers.get(this);
    append.call(this, d);
    if (film) tell({ film, shift: this.timestampOffset, data: text(ArrayBuffer.isView(d) ? new Uint8Array(d.buffer, d.byteOffset, d.byteLength) : new Uint8Array(d)) });
  };
  const abort = SourceBuffer.prototype.abort;
  SourceBuffer.prototype.abort = function () { const film = buffers.get(this); if (film) tell({ film, abort: true }); return abort.call(this); };
  const last = new Map();
  const clock = () => {
    for (const v of document.querySelectorAll('video')) {
      const film = direct.get(v) ?? links.get(v.src);
      if (!film) { if (v.dataset.grytFilm) delete v.dataset.grytFilm; continue; }
      if (v.dataset.grytFilm !== film) v.dataset.grytFilm = film;
      const now = performance.timeOrigin + performance.now(), rate = v.paused || v.seeking || v.ended || v.readyState < 3 ? 0 : v.playbackRate, was = last.get(film);
      if (was && was.rate === rate && Math.abs(was.at + ((now - was.now) / 1000) * rate - v.currentTime) < 0.04) continue;
      last.set(film, { at: v.currentTime, rate, now });
      tell({ film, at: v.currentTime, rate, now });
    }
  };
  setInterval(clock, 200);
  for (const e of ['play', 'playing', 'pause', 'seeking', 'seeked', 'ratechange', 'waiting', 'ended', 'loadeddata']) document.addEventListener(e, clock, true);
})();
"#;

struct Kept {
    part: Part,
    bytes: Arc<Vec<u8>>,
}

#[derive(Default)]
struct Reel {
    cutter: Cutter,
    // The one the next parts belong to. A site changes it when it changes how sharp the film is.
    head: Option<(String, fmp4::Head)>,
    heads: HashMap<String, Arc<Vec<u8>>>,
    parts: Vec<Kept>,
    clock: Clock,
    made: u32,
    heard: u64,
}

impl Reel {
    fn take(&mut self, id: &str, piece: Piece, shift: f64) {
        self.made += 1;
        let name = format!("film:{id}:{}", self.made);
        match piece {
            Piece::Head(b) => {
                self.head = fmp4::head(&b).map(|h| (name.clone(), h));
                if self.head.is_some() {
                    self.heads.insert(name, Arc::new(b));
                }
            }
            Piece::Part(b) => {
                let Some((head, h)) = &self.head else { return };
                let Some((from, to)) = fmp4::samples(h, &b).as_deref().and_then(fmp4::span) else { return };
                let part = Part { name, head: head.clone(), from: from + shift, to: to + shift, shift };
                // What comes again is newer, often sharper, and takes the place of what was there.
                self.parts.retain(|k| k.part.to <= part.from + 0.05 || k.part.from >= part.to - 0.05);
                let at = self.parts.partition_point(|k| k.part.from < part.from);
                self.parts.insert(at, Kept { part, bytes: Arc::new(b) });
                self.trim();
            }
        }
    }

    // The parts furthest from what's shown go first.
    fn trim(&mut self) {
        while self.parts.iter().map(|k| k.bytes.len()).sum::<usize>() > MAX_KEPT {
            let far = |k: &Kept| if k.part.to < self.clock.at { (self.clock.at - k.part.to) * 2.0 } else { k.part.from - self.clock.at };
            let Some(worst) = (0..self.parts.len()).max_by(|a, b| far(&self.parts[*a]).total_cmp(&far(&self.parts[*b]))) else { return };
            self.parts.remove(worst);
        }
        let used: Vec<&String> = self.parts.iter().map(|k| &k.part.head).chain(self.head.as_ref().map(|h| &h.0)).collect();
        self.heads.retain(|n, _| used.contains(&n));
    }

    fn near(&self) -> impl Iterator<Item = &Kept> {
        let at = self.clock.at;
        self.parts.iter().filter(move |k| k.part.to > at - BEFORE && k.part.from < at + AHEAD)
    }
}

// The films of every tab, whether somebody looks at it or not: a player won't hand over a piece twice.
#[derive(Default)]
pub struct Films {
    tabs: HashMap<u32, HashMap<String, Reel>>,
    heard: u64,
}

pub type Shared = Arc<Mutex<Films>>;

impl Films {
    pub fn hear(&mut self, tab: u32, said: &str) {
        let Ok(v) = serde_json::from_str::<Value>(said) else { return };
        let Some(id) = v["film"].as_str().filter(|i| i.len() <= 20 && i.bytes().all(|b| b.is_ascii_alphanumeric())) else { return };
        self.heard += 1;
        let films = self.tabs.entry(tab).or_default();
        if !films.contains_key(id) && films.len() >= MAX_FILMS {
            let old = films.iter().min_by_key(|(_, r)| r.heard).map(|(i, _)| i.clone());
            old.map(|i| films.remove(&i));
        }
        let reel = films.entry(id.into()).or_default();
        reel.heard = self.heard;
        if v["abort"] == true {
            reel.cutter.clear();
        } else if let Some(at) = v["at"].as_f64() {
            reel.clock = Clock { at, rate: v["rate"].as_f64().unwrap_or(0.0) as f32, when: (v["now"].as_f64().unwrap_or(0.0) * 1000.0) as u64 as u32 };
        } else if let Some(b) = v["data"].as_str().and_then(|d| base64::engine::general_purpose::STANDARD.decode(d).ok()) {
            for piece in reel.cutter.push(&b) {
                reel.take(id, piece, v["shift"].as_f64().unwrap_or(0.0));
            }
        }
    }

    pub fn forget(&mut self, tab: u32) {
        self.tabs.remove(&tab);
    }

    // What's worth telling the apps now, soonest first.
    pub fn of(&self, tab: u32) -> Vec<Film> {
        let mut out: Vec<Film> = self.tabs.get(&tab).into_iter().flatten().map(|(id, r)| Film { id: id.clone(), clock: r.clock, parts: r.near().map(|k| k.part.clone()).collect() }).filter(|f| !f.parts.is_empty()).collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    // A head or a part, by its name.
    pub fn bytes(&self, tab: u32, name: &str) -> Option<Arc<Vec<u8>>> {
        let reel = self.tabs.get(&tab)?.get(name.split(':').nth(1)?)?;
        reel.heads.get(name).cloned().or_else(|| reel.parts.iter().find(|k| k.part.name == name).map(|k| k.bytes.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const FILM: &[u8] = include_bytes!("../../gryt-core/tests/film.mp4");

    fn data(b: &[u8], shift: f64) -> String {
        json!({ "film": "abc", "shift": shift, "data": base64::engine::general_purpose::STANDARD.encode(b) }).to_string()
    }

    #[test]
    fn a_film_is_offered_around_what_is_shown() {
        let mut f = Films::default();
        FILM.chunks(900).for_each(|b| f.hear(1, &data(b, 0.0)));
        FILM.chunks(900).for_each(|b| f.hear(1, &data(b, 100.0)));
        f.hear(1, &json!({ "film": "abc", "at": 0.5, "rate": 1, "now": 1000.0 }).to_string());
        let film = &f.of(1)[0];
        assert_eq!((film.parts.len(), film.clock.at, film.clock.when), (2, 0.5, 1_000_000));
        assert!(film.parts.iter().all(|p| f.bytes(1, &p.name).is_some() && fmp4::head(&f.bytes(1, &p.head).unwrap()).is_some()));
        f.hear(1, &json!({ "film": "abc", "at": 101.0, "rate": 0, "now": 0 }).to_string());
        assert!(f.of(1)[0].parts.iter().all(|p| p.from > 99.0));
        assert!(f.of(2).is_empty());
        f.forget(1);
        assert!(f.of(1).is_empty());
    }

    #[test]
    fn the_same_seconds_again_replace_what_was_there() {
        let mut f = Films::default();
        f.hear(1, &data(FILM, 0.0));
        let before = f.of(1)[0].parts.clone();
        f.hear(1, &data(FILM, 0.0));
        let after = &f.of(1)[0].parts;
        assert!(after.len() == before.len() && after.iter().all(|p| !before.contains(p)));
    }

    #[test]
    fn nonsense_is_left_alone() {
        let mut f = Films::default();
        for said in ["", "{}", r#"{"film":"../x","at":1}"#, r#"{"film":"abc","data":"%"}"#, r#"{"film":"abc","data":"AAAA"}"#] {
            f.hear(1, said);
        }
        assert!(f.of(1).is_empty() && f.bytes(1, "film:abc:1").is_none() && f.bytes(1, "x").is_none());
    }
}
