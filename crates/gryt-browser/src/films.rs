use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use gryt_core::fmp4::{self, Cutter, Piece};
use gryt_core::page_list::{Clock, Film, Part};
use gryt_core::webm;
use serde_json::Value;

// How much of a film is offered to the apps, around what's shown now, in seconds.
const BEFORE: f64 = 4.0;
const AHEAD: f64 = 40.0;
// How much is kept here for someone who skips back, in bytes.
const MAX_KEPT: usize = 160 << 20;
const MAX_FILMS: usize = 6;

// Catches a film's pieces as the site's player gets them. Sites are told only H.264 works, and AV1 for what H.264 is too small for.
pub const SCRIPT: &str = r#"(() => {
  const raw = window.grytFilm;
  if (!raw || !window.MediaSource) return;
  delete window.grytFilm;
  const tell = (v) => raw(JSON.stringify(v));
  const other = (t, wide) => {
    if (/vp0?[89]|hev1|hvc1|dvh/i.test(String(t))) return true;
    if (!/av01/i.test(String(t))) return false;
    wide ??= Number(/width=(\d+)/.exec(t)?.[1] ?? 0);
    return /av01\.\d\.\d\d.\.1[02]/i.test(t) || (wide > 0 && wide <= 1920);
  };
  const can = MediaSource.isTypeSupported;
  MediaSource.isTypeSupported = (t) => !other(t) && can.call(MediaSource, t);
  const play = HTMLMediaElement.prototype.canPlayType;
  HTMLMediaElement.prototype.canPlayType = function (t) { return other(t) ? '' : play.call(this, t); };
  const info = navigator.mediaCapabilities?.decodingInfo;
  if (info) navigator.mediaCapabilities.decodingInfo = (c) => (other(c?.video?.contentType, c?.video?.width) ? Promise.resolve({ supported: false, smooth: false, powerEfficient: false }) : info.call(navigator.mediaCapabilities, c));
  const films = new WeakMap(), links = new Map(), direct = new WeakMap(), buffers = new WeakMap();
  let ticking = null;
  const name = (m) => { ticking ??= setInterval(clock, 200); return known(m); };
  const known = (m) => films.get(m) ?? (films.set(m, Math.random().toString(36).slice(2, 12)), films.get(m));
  const link = URL.createObjectURL;
  URL.createObjectURL = function (o) { const u = link.call(this, o); if (o instanceof MediaSource) links.set(u, name(o)); return u; };
  const object = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, 'srcObject');
  Object.defineProperty(HTMLMediaElement.prototype, 'srcObject', { ...object, set(o) { if (o instanceof MediaSource) direct.set(this, name(o)); else direct.delete(this); object.set.call(this, o); } });
  const add = MediaSource.prototype.addSourceBuffer;
  MediaSource.prototype.addSourceBuffer = function (t) { const b = add.call(this, t); if (/^video\/mp4/i.test(t)) buffers.set(b, { film: name(this) }); if (/^audio\/webm.*opus/i.test(t)) buffers.set(b, { film: name(this), sound: true }); return b; };
  const text = (b) => { if (b.toBase64) return b.toBase64(); let s = ''; for (let i = 0; i < b.length; i += 32768) s += String.fromCharCode(...b.subarray(i, i + 32768)); return btoa(s); };
  const append = SourceBuffer.prototype.appendBuffer;
  SourceBuffer.prototype.appendBuffer = function (d) {
    const its = buffers.get(this);
    append.call(this, d);
    if (its) tell({ ...its, shift: this.timestampOffset, data: text(ArrayBuffer.isView(d) ? new Uint8Array(d.buffer, d.byteOffset, d.byteLength) : new Uint8Array(d)) });
  };
  const abort = SourceBuffer.prototype.abort;
  SourceBuffer.prototype.abort = function () { const its = buffers.get(this); if (its) tell({ ...its, abort: true }); return abort.call(this); };
  const last = new Map();
  const clock = () => {
    for (const v of document.querySelectorAll('video')) {
      const film = direct.get(v) ?? links.get(v.src);
      if (!film) { if (v.dataset.grytFilm) delete v.dataset.grytFilm; continue; }
      if (v.dataset.grytFilm !== film) v.dataset.grytFilm = film;
      const now = performance.timeOrigin + performance.now(), rate = v.paused || v.seeking || v.ended || v.readyState < 3 ? 0 : v.playbackRate, loud = v.muted ? 0 : v.volume, was = last.get(film);
      if (was && was.rate === rate && was.loud === loud && Math.abs(was.at + ((now - was.now) / 1000) * rate - v.currentTime) < 0.04) continue;
      last.set(film, { at: v.currentTime, rate, loud, now });
      tell({ film, at: v.currentTime, rate, loud, now });
    }
  };
  for (const e of ['play', 'playing', 'pause', 'seeking', 'seeked', 'ratechange', 'waiting', 'ended', 'loadeddata', 'volumechange']) document.addEventListener(e, clock, true);
})();
"#;

struct Kept {
    part: Part,
    bytes: Arc<Vec<u8>>,
}

// What a film's picture or sound comes in, and what's read out of its head.
trait Form: Default {
    const NAME: &str;
    type Head;
    fn clear(&mut self);
    fn push(&mut self, b: &[u8]) -> Vec<Piece>;
    fn head(b: &[u8]) -> Option<Self::Head>;
    fn span(h: &Self::Head, b: &[u8]) -> Option<(f64, f64)>;
}

impl Form for Cutter {
    const NAME: &str = "p";
    type Head = fmp4::Head;
    fn clear(&mut self) {
        Cutter::clear(self);
    }
    fn push(&mut self, b: &[u8]) -> Vec<Piece> {
        Cutter::push(self, b)
    }
    fn head(b: &[u8]) -> Option<fmp4::Head> {
        fmp4::head(b)
    }
    fn span(h: &fmp4::Head, b: &[u8]) -> Option<(f64, f64)> {
        fmp4::span(&fmp4::samples(h, b)?)
    }
}

impl Form for webm::Cutter {
    const NAME: &str = "s";
    type Head = webm::Head;
    fn clear(&mut self) {
        webm::Cutter::clear(self);
    }
    fn push(&mut self, b: &[u8]) -> Vec<Piece> {
        webm::Cutter::push(self, b)
    }
    fn head(b: &[u8]) -> Option<webm::Head> {
        webm::head(b)
    }
    fn span(h: &webm::Head, b: &[u8]) -> Option<(f64, f64)> {
        webm::span(&webm::packets(h, b)?)
    }
}

struct Reel<F: Form> {
    cutter: F,
    // The one the next parts belong to. A site changes it when it changes how sharp the film is.
    head: Option<(String, F::Head)>,
    heads: HashMap<String, Arc<Vec<u8>>>,
    parts: Vec<Kept>,
    made: u32,
}

impl<F: Form> Default for Reel<F> {
    fn default() -> Self {
        Reel { cutter: F::default(), head: None, heads: HashMap::new(), parts: vec![], made: 0 }
    }
}

#[derive(Default)]
struct Kino {
    picture: Reel<Cutter>,
    sound: Reel<webm::Cutter>,
    clock: Clock,
    // Where it was when the site last said so, and when that was. One that plays evenly says nothing more.
    told: Option<(f64, Instant)>,
    loud: f32,
    heard: u64,
}

// How often the apps get a fresh clock, in seconds. Its number starts over every 71 minutes.
const WIND: u32 = 60;

fn now_us() -> u32 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_micros() as u32)
}

impl Kino {
    fn now(&self) -> f64 {
        self.told.map_or(self.clock.at, |(at, when)| at + when.elapsed().as_secs_f64() * f64::from(self.clock.rate))
    }

    fn wound(&self) -> Clock {
        let winds = self.told.map_or(0, |(_, when)| when.elapsed().as_secs() as u32 / WIND);
        let c = self.clock;
        Clock { at: c.at + f64::from(winds * WIND) * f64::from(c.rate), when: c.when.wrapping_add(winds.wrapping_mul(WIND * 1_000_000)), ..c }
    }
}

impl<F: Form> Reel<F> {
    fn hear(&mut self, id: &str, v: &Value, at: f64) {
        if v["abort"] == true {
            self.cutter.clear();
        } else if let Some(b) = v["data"].as_str().and_then(|d| base64::engine::general_purpose::STANDARD.decode(d).ok()) {
            for piece in self.cutter.push(&b) {
                self.take(id, piece, v["shift"].as_f64().unwrap_or(0.0), at);
            }
        }
    }

    fn take(&mut self, id: &str, piece: Piece, shift: f64, now: f64) {
        self.made += 1;
        let name = format!("film:{id}:{}{}", F::NAME, self.made);
        match piece {
            Piece::Head(b) => {
                self.head = F::head(&b).map(|h| (name.clone(), h));
                if self.head.is_some() {
                    self.heads.insert(name, Arc::new(b));
                }
            }
            Piece::Part(b) => {
                let Some((head, h)) = &self.head else { return };
                let Some((from, to)) = F::span(h, &b) else { return };
                let part = Part { name, head: head.clone(), from: from + shift, to: to + shift, shift };
                // What comes again is newer, often sharper, and takes the place of what was there.
                self.parts.retain(|k| k.part.to <= part.from + 0.05 || k.part.from >= part.to - 0.05);
                let at = self.parts.partition_point(|k| k.part.from < part.from);
                self.parts.insert(at, Kept { part, bytes: Arc::new(b) });
                self.trim(now);
            }
        }
    }

    // The parts furthest from what's shown go first.
    fn trim(&mut self, now: f64) {
        while self.parts.iter().map(|k| k.bytes.len()).sum::<usize>() > MAX_KEPT {
            let far = |k: &Kept| if k.part.to < now { (now - k.part.to) * 2.0 } else { k.part.from - now };
            let Some(worst) = (0..self.parts.len()).max_by(|a, b| far(&self.parts[*a]).total_cmp(&far(&self.parts[*b]))) else { return };
            self.parts.remove(worst);
        }
        let used: Vec<&String> = self.parts.iter().map(|k| &k.part.head).chain(self.head.as_ref().map(|h| &h.0)).collect();
        self.heads.retain(|n, _| used.contains(&n));
    }

    fn near(&self, at: f64) -> Vec<Part> {
        self.parts.iter().filter(|k| k.part.to > at - BEFORE && k.part.from < at + AHEAD).map(|k| k.part.clone()).collect()
    }

    fn bytes(&self, name: &str) -> Option<Arc<Vec<u8>>> {
        self.heads.get(name).cloned().or_else(|| self.parts.iter().find(|k| k.part.name == name).map(|k| k.bytes.clone()))
    }
}

// The films of every tab, whether somebody looks at it or not: a player won't hand over a piece twice.
#[derive(Default)]
pub struct Films {
    tabs: HashMap<u32, HashMap<String, Kino>>,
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
        if let Some(at) = v["at"].as_f64() {
            reel.loud = v["loud"].as_f64().unwrap_or(1.0) as f32;
            reel.clock = Clock { at, rate: v["rate"].as_f64().unwrap_or(0.0) as f32, when: (v["now"].as_f64().unwrap_or(0.0) * 1000.0).round() as u64 as u32 };
            reel.told = Some((reel.clock.now(now_us()), Instant::now()));
        } else if v["sound"] == true {
            reel.sound.hear(id, &v, reel.now());
        } else {
            reel.picture.hear(id, &v, reel.now());
        }
    }

    pub fn forget(&mut self, tab: u32) {
        self.tabs.remove(&tab);
    }

    // What's worth telling the apps now, soonest first.
    pub fn of(&self, tab: u32) -> Vec<Film> {
        let mut out: Vec<Film> = self.tabs.get(&tab).into_iter().flatten().map(|(id, r)| Film { id: id.clone(), clock: r.wound(), parts: r.picture.near(r.now()), sound: r.sound.near(r.now()), loud: r.loud }).filter(|f| !f.parts.is_empty()).collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    // A head or a part, by its name.
    pub fn bytes(&self, tab: u32, name: &str) -> Option<Arc<Vec<u8>>> {
        let reel = self.tabs.get(&tab)?.get(name.split(':').nth(1)?)?;
        reel.picture.bytes(name).or_else(|| reel.sound.bytes(name))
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
        let now = now_us();
        f.hear(1, &json!({ "film": "abc", "at": 0.5, "rate": 1, "now": f64::from(now) / 1000.0 }).to_string());
        let film = &f.of(1)[0];
        assert_eq!((film.parts.len(), film.clock.at, film.clock.when), (2, 0.5, now));
        assert!(film.parts.iter().all(|p| f.bytes(1, &p.name).is_some() && fmp4::head(&f.bytes(1, &p.head).unwrap()).is_some()));
        f.hear(1, &json!({ "film": "abc", "at": 101.0, "rate": 0, "now": 0 }).to_string());
        assert!(f.of(1)[0].parts.iter().all(|p| p.from > 99.0));
        assert!(f.of(2).is_empty());
        f.forget(1);
        assert!(f.of(1).is_empty());
    }

    #[test]
    fn a_film_nobody_has_heard_from_for_a_while_has_gone_on() {
        let mut f = Films::default();
        for shift in [0.0, 100.0] {
            FILM.chunks(900).for_each(|b| f.hear(1, &data(b, shift)));
        }
        let now = now_us();
        f.hear(1, &json!({ "film": "abc", "at": 0.5, "rate": 1, "now": f64::from(now) / 1000.0 }).to_string());
        let reel = f.tabs.get_mut(&1).unwrap().get_mut("abc").unwrap();
        let (at, when) = reel.told.unwrap();
        reel.told = when.checked_sub(std::time::Duration::from_secs(100)).map(|w| (at, w));
        let film = &f.of(1)[0];
        assert!(film.parts.iter().all(|p| p.from > 99.0), "what was shown before is no use now");
        assert_eq!((film.clock.at, film.clock.when), (60.5, now.wrapping_add(60_000_000)), "the same clock, wound up");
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
    fn a_films_own_sound_goes_with_it() {
        const SOUND: &[u8] = include_bytes!("../../gryt-core/tests/sound.webm");
        let mut f = Films::default();
        f.hear(1, &data(FILM, 0.0));
        assert!(f.of(1)[0].sound.is_empty());
        SOUND.chunks(500).for_each(|b| f.hear(1, &json!({ "film": "abc", "sound": true, "shift": 0, "data": base64::engine::general_purpose::STANDARD.encode(b) }).to_string()));
        f.hear(1, &json!({ "film": "abc", "at": 0.5, "rate": 1, "loud": 0.25, "now": f64::from(now_us()) / 1000.0 }).to_string());
        let film = &f.of(1)[0];
        assert!(film.loud == 0.25 && film.sound.len() > 1 && film.sound.windows(2).all(|p| (p[0].to - p[1].from).abs() < 0.03));
        assert!(film.sound.iter().all(|p| film.parts.iter().all(|o| o.name != p.name) && webm::packets(&webm::head(&f.bytes(1, &p.head).unwrap()).unwrap(), &f.bytes(1, &p.name).unwrap()).is_some()));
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
