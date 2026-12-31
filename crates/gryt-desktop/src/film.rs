use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gryt_core::fmp4;
use gryt_core::http::get_with;
use gryt_core::page_list::{Film, Part};
use gryt_core::video_wire::Codec;
use gryt_core::webm;

use crate::video_presenter::Presenter;

#[cfg(target_os = "macos")]
type Frame = crate::h264::Picture;
#[cfg(not(target_os = "macos"))]
type Frame = crate::h264::Nv12;

// The bit that says a surface belongs to a film.
pub const FILM: u64 = 1 << 55;
const SURFACES: u64 = 16;
const UNSEEN: Duration = Duration::from_secs(2);
// The tab's sound comes through the call and is this far behind. The film's own is played from here.
const BEHIND: f64 = 0.12;
const OWN_BEHIND: f64 = 0.02;
// How far ahead sound is handed to the speakers.
const LEAD: f64 = 0.08;
// The bit that says a sound in the call is a film's.
const SOUND: u32 = 1 << 30;
const READY: usize = 8;
const MAX_PART: usize = 32 << 20;
// Further off than this and it's quicker to start from a whole picture.
const JUMP: f64 = 1.5;

type Site = (String, String);
type Bytes = Arc<Vec<u8>>;

struct Player {
    surface: u64,
    film: Film,
    site: Site,
    seen: Instant,
    size: Option<(u32, u32)>,
    tab: u32,
    // Its own sound is playing.
    heard: bool,
}

// The tab whose films may be heard here, 0 for none.
static ALLOWED: AtomicU32 = AtomicU32::new(0);

pub fn allow(tab: u32) {
    ALLOWED.store(tab, Ordering::Relaxed);
}

fn sound_id(surface: u64) -> u32 {
    SOUND | (surface >> 8 & 0xff) as u32
}

// The films that are heard by their own sound: which tab, what the call knows them as, and how loud the page has them.
pub fn heard() -> Vec<(u32, u32, f32)> {
    PLAYERS.lock().unwrap().iter().flatten().filter(|(_, p)| p.heard).map(|(_, p)| (p.tab, sound_id(p.surface), p.film.loud)).collect()
}

static PLAYERS: Mutex<Option<HashMap<String, Player>>> = Mutex::new(None);

// Plays it for as long as somebody asks. Gives the surface it's on, and how big it is once that's known.
pub fn show(film: &Film, site: &Site) -> Option<(u64, (u32, u32))> {
    let mut all = PLAYERS.lock().unwrap();
    let all = all.get_or_insert_with(Default::default);
    if let Some(p) = all.get_mut(&film.id) {
        if p.film != *film {
            p.film = film.clone();
        }
        (p.site, p.seen) = (site.clone(), Instant::now());
        return p.size.map(|s| (p.surface, s));
    }
    let surface = (1..=SURFACES).map(|n| FILM | n << 8 | 1).find(|s| all.values().all(|p| p.surface != *s))?;
    all.insert(film.id.clone(), Player { surface, film: film.clone(), site: site.clone(), seen: Instant::now(), size: None, tab: crate::drawn_page::tab(), heard: false });
    let id = film.id.clone();
    let _ = std::thread::Builder::new().name("film-sound".into()).spawn(move || speak(&id, sound_id(surface)));
    let id = film.id.clone();
    std::thread::Builder::new()
        .name("film".into())
        .spawn(move || {
            if let Err(e) = play(&id, surface) {
                eprintln!("film     {e}");
            }
            if let Some(all) = PLAYERS.lock().unwrap().as_mut() {
                all.remove(&id);
            }
        })
        .ok()?;
    None
}

// The pieces that are here or on their way. An empty one couldn't be had.
#[derive(Clone, Default)]
struct Store(Arc<Mutex<HashMap<String, Option<Bytes>>>>);

impl Store {
    fn get(&self, name: &str, site: &Site) -> Option<Bytes> {
        let mut all = self.0.lock().unwrap();
        if let Some(known) = all.get(name) {
            return known.clone().filter(|b| !b.is_empty());
        }
        all.insert(name.into(), None);
        let (store, name, (base, token)) = (self.clone(), name.to_string(), site.clone());
        std::thread::spawn(move || {
            let got = crate::updater::block_on(get_with(&crate::shared_browser::page_url(&base, &format!("/{name}")), MAX_PART, Some(&token)));
            let bytes = got.ok().filter(|r| r.status == 200).map(|r| r.body.to_vec()).unwrap_or_default();
            if bytes.is_empty() {
                // It can still come. Asking again right away would only be asking a lot.
                std::thread::sleep(Duration::from_millis(500));
                store.0.lock().unwrap().remove(&name);
            } else {
                store.0.lock().unwrap().insert(name, Some(Arc::new(bytes)));
            }
        });
        None
    }

    fn keep(&self, wanted: &[&str]) {
        self.0.lock().unwrap().retain(|n, b| b.is_none() || wanted.contains(&n.as_str()));
    }
}

fn micros(t: f64) -> i64 {
    (t * 1e6).round() as i64
}

// Which part has this moment, or the one right after a small gap.
fn part_at(parts: &[Part], t: f64) -> Option<usize> {
    parts.iter().position(|p| t >= p.from - 0.3 && t < p.to)
}

fn tell(id: u32, packet: &[u8]) {
    use base64::Engine as _;
    crate::voice::command(format!("film {id} {}", base64::engine::general_purpose::STANDARD.encode(packet)));
}

// The sound of one part, ready to be handed over.
struct Spoken {
    name: String,
    shift: f64,
    bytes: Bytes,
    packets: Vec<webm::Packet>,
}

impl Spoken {
    fn open(part: &Part, store: &Store, site: &Site) -> Option<Spoken> {
        let (head, bytes) = (store.get(&part.head, site)?, store.get(&part.name, site)?);
        let packets = webm::packets(&webm::head(&head)?, &bytes)?;
        Some(Spoken { name: part.name.clone(), shift: part.shift, bytes, packets })
    }
}

// Hands over what's heard from here until then, and says how far it got.
fn hand_over(parts: &[Part], now: &mut Option<Spoken>, store: &Store, site: &Site, mut from: f64, until: f64, mut give: impl FnMut(&[u8])) -> f64 {
    while from < until {
        let Some(part) = parts.iter().find(|p| from >= p.from - 0.03 && from < p.to - 0.005) else { return from };
        if now.as_ref().is_none_or(|s| s.name != part.name) {
            *now = Spoken::open(part, store, site);
        }
        let Some(s) = now else { return from };
        // The times are rounded to a thousandth of a second.
        let Some(p) = s.packets.iter().find(|p| p.time + s.shift >= from - 0.005) else { return from };
        give(&s.bytes[p.bytes.clone()]);
        from = p.time + s.shift + p.long;
    }
    from
}

fn speak(id: &str, sound: u32) {
    let (store, mut now, mut next, mut woke) = (Store::default(), None::<Spoken>, None::<f64>, Instant::now());
    loop {
        // A film moves without the window being drawn again, so it asks whether it's still there.
        if woke.elapsed() > UNSEEN / 4 {
            woke = Instant::now();
            crate::wake();
        }
        let film = {
            let mut all = PLAYERS.lock().unwrap();
            all.as_mut().and_then(|a| a.get_mut(id)).filter(|p| p.seen.elapsed() < UNSEEN).map(|p| {
                // At another speed it comes with the tab's sound, which the site has changed to fit.
                let may = p.tab == ALLOWED.load(Ordering::Relaxed) && p.film.clock.rate == 1.0 && !p.film.sound.is_empty();
                p.heard = may && next.is_some();
                (may, p.film.clone(), p.site.clone())
            })
        };
        let Some((may, film, site)) = film else { break };
        let t = film.clock.now(crate::video_receive::server_now_us());
        if !may {
            if next.take().is_some() {
                tell(sound, &[]);
            }
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }
        if let Some(i) = film.sound.iter().position(|p| t >= p.from - 0.3 && t < p.to) {
            let near = &film.sound[i..film.sound.len().min(i + 2)];
            let names: Vec<&str> = near.iter().flat_map(|p| [p.head.as_str(), p.name.as_str()]).collect();
            store.keep(&names);
            names.iter().for_each(|n| drop(store.get(n, &site)));
        }
        // Somebody skipped, or this computer was held up.
        if next.is_some_and(|n| n < t - 0.05 || n > t + 1.0) {
            tell(sound, &[]);
            next = None;
        }
        let from = next.unwrap_or(t);
        let got = hand_over(&film.sound, &mut now, &store, &site, from, t + LEAD, |p| tell(sound, p));
        if next.is_some() || got > from {
            next = Some(got);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    if next.is_some() {
        tell(sound, &[]);
    }
}

struct Reading {
    part: Part,
    bytes: Bytes,
    samples: Vec<fmp4::Sample>,
    next: usize,
}

// H.264 goes to the system. Only a Mac gives each picture back at once, so elsewhere the earliest time that's owed is taken.
enum Decoder {
    Site(crate::h264::Decoder, BTreeSet<i64>),
    Av1(crate::av1::Decoder),
}

impl Decoder {
    fn new(codec: Codec) -> Result<Decoder, String> {
        if codec == Codec::Av1 {
            return crate::av1::Decoder::new().map(Decoder::Av1);
        }
        crate::h264::Decoder::film(codec as u8).map(|d| Decoder::Site(d, BTreeSet::new())).map_err(|e| e.to_string())
    }

    fn decode(&mut self, data: &[u8], at: i64) -> Result<Vec<(i64, Frame)>, String> {
        match self {
            Decoder::Av1(d) => d.decode(data, at),
            Decoder::Site(d, owed) => {
                owed.insert(at);
                let frames = d.decode(data).map_err(|e| e.to_string())?;
                Ok(frames.into_iter().map(|f| (if cfg!(target_os = "macos") { owed.take(&at) } else { owed.pop_first() }.unwrap_or(at), f)).collect())
            }
        }
    }

    fn finish(&mut self) -> Result<Vec<(i64, Frame)>, String> {
        match self {
            Decoder::Av1(d) => d.finish(),
            Decoder::Site(d, owed) => Ok(d.finish().map_err(|e| e.to_string())?.into_iter().filter_map(|f| Some((owed.pop_first()?, f))).collect()),
        }
    }
}

struct Reel {
    head_name: String,
    head: fmp4::Head,
    decoder: Decoder,
    reading: Reading,
    // It gave up what it held, so the next part needs a new decoder.
    finished: bool,
    ready: BTreeMap<i64, Frame>,
}

impl Reel {
    fn open(film: &Film, t: f64, store: &Store, site: &Site) -> Option<Result<Reel, String>> {
        let part = &film.parts[part_at(&film.parts, t)?];
        let (head, bytes) = (store.get(&part.head, site)?, store.get(&part.name, site)?);
        let head = fmp4::head(&head)?;
        let mut reading = Reading::new(&head, part, bytes)?;
        let whole = reading.samples.iter().rposition(|s| s.whole && s.time + part.shift <= t).or(reading.samples.iter().position(|s| s.whole))?;
        reading.next = whole;
        Some(Decoder::new(head.codec).map(|decoder| Reel { head_name: part.head.clone(), head, decoder, reading, finished: false, ready: BTreeMap::new() }))
    }

    // How far it has read, in the order pictures are stored.
    fn at(&self) -> f64 {
        self.reading.samples.get(self.reading.next).map_or(self.reading.part.to, |s| s.time + self.reading.part.shift)
    }

    // One more picture. False when the next part isn't here yet, or belongs to another head.
    fn step(&mut self, film: &Film, store: &Store, site: &Site) -> Result<bool, String> {
        if self.reading.next >= self.reading.samples.len() {
            let end = self.reading.part.to;
            let Some(next) = film.parts.iter().find(|p| p.from >= end - 0.05 && p.from < end + 0.5) else { return self.finish() };
            if next.head != self.head_name {
                let Some(head) = store.get(&next.head, site).as_deref().and_then(|h| fmp4::head(h)) else { return Ok(false) };
                // Sharper can also be another way of packing it.
                if head.codec != self.head.codec {
                    self.ready.extend(self.decoder.finish()?);
                    self.finished = true;
                }
                (self.head, self.head_name) = (head, next.head.clone());
            }
            let Some(bytes) = store.get(&next.name, site) else { return Ok(false) };
            self.reading = Reading::new(&self.head, next, bytes).ok_or("a part that can't be read")?;
            if std::mem::take(&mut self.finished) {
                self.decoder = Decoder::new(self.head.codec)?;
            }
        }
        let r = &mut self.reading;
        let s = &r.samples[r.next];
        r.next += 1;
        let data = fmp4::picture(&self.head, &r.bytes, s).ok_or("a picture that's cut short")?;
        let at = micros(s.time + r.part.shift);
        self.ready.extend(self.decoder.decode(&data, at)?);
        Ok(true)
    }

    // At the end, once everything else has been shown.
    fn finish(&mut self) -> Result<bool, String> {
        if self.ready.is_empty() && !std::mem::replace(&mut self.finished, true) {
            self.ready.extend(self.decoder.finish()?);
        }
        Ok(false)
    }

    // The picture for this moment, when it's another one than last time.
    fn due(&mut self, t: f64) -> Option<Frame> {
        let later = self.ready.split_off(&(micros(t) + 1));
        std::mem::replace(&mut self.ready, later).pop_last().map(|(_, f)| f)
    }
}

impl Reading {
    fn new(head: &fmp4::Head, part: &Part, bytes: Bytes) -> Option<Reading> {
        let samples = fmp4::samples(head, &bytes).filter(|s| !s.is_empty())?;
        Some(Reading { part: part.clone(), bytes, samples, next: 0 })
    }
}

fn play(id: &str, surface: u64) -> Result<(), String> {
    let mut presenter = Presenter::new(surface).map_err(|e| e.to_string())?;
    let (store, mut reel, mut shown) = (Store::default(), None::<Reel>, None::<f64>);
    static ONCE: AtomicBool = AtomicBool::new(false);
    loop {
        let Some((film, site, own)) = PLAYERS.lock().unwrap().as_ref().and_then(|a| a.get(id)).filter(|p| p.seen.elapsed() < UNSEEN).map(|p| (p.film.clone(), p.site.clone(), p.heard)) else { return Ok(()) };
        let mut t = film.clock.now(crate::video_receive::server_now_us());
        if film.clock.rate > 0.0 {
            t -= if own { OWN_BEHIND } else { BEHIND } * f64::from(film.clock.rate);
        }
        // The part that's shown and the two after it are always fetched ahead of time.
        if let Some(i) = part_at(&film.parts, t) {
            let near = &film.parts[i..film.parts.len().min(i + 3)];
            let names: Vec<&str> = near.iter().flat_map(|p| [p.head.as_str(), p.name.as_str()]).collect();
            store.keep(&names);
            names.iter().for_each(|n| drop(store.get(n, &site)));
        }
        let lost = reel.as_ref().is_none_or(|r| {
            let first = r.ready.first_key_value().map_or(r.at(), |(k, _)| *k as f64 / 1e6);
            shown.map_or(t < first - 0.1, |s| t < s - 0.2) || t > r.at() + JUMP
        });
        if lost {
            match Reel::open(&film, t.max(0.0), &store, &site) {
                Some(Ok(r)) => {
                    let size = r.head.size;
                    if let Some(p) = PLAYERS.lock().unwrap().as_mut().and_then(|a| a.get_mut(id)) {
                        p.size = Some(size);
                    }
                    if !ONCE.swap(true, Ordering::Relaxed) {
                        eprintln!("film     playing the site's own {}x{}", size.0, size.1);
                    }
                    (reel, shown) = (Some(r), None);
                    crate::wake();
                }
                Some(Err(e)) => return Err(e),
                None => {
                    std::thread::sleep(Duration::from_millis(30));
                    continue;
                }
            }
        }
        let Some(r) = &mut reel else { continue };
        let mut more = true;
        while more && (r.ready.len() < READY || r.at() < t) && r.at() < t + 2.0 {
            more = r.step(&film, &store, &site)?;
            // On the way to where it should be, only the last one matters.
            if r.ready.len() > READY * 2 {
                let last = r.due(t);
                if let Some(f) = last {
                    presenter.present(&f).map_err(|e| e.to_string())?;
                }
            }
        }
        // The very first one is shown even if it's a little early, so there's never a black box.
        let due = r.due(t).or_else(|| if shown.is_none() { r.ready.pop_first().map(|(_, f)| f) } else { None });
        if let Some(f) = due {
            presenter.present(&f).map_err(|e| e.to_string())?;
            shown = Some(t);
        }
        let next = r.ready.first_key_value().map_or(0.01, |(k, _)| (*k as f64 / 1e6 - t) / f64::from(film.clock.rate.max(0.1)));
        std::thread::sleep(Duration::from_secs_f64(next.clamp(0.001, if film.clock.rate > 0.0 { 0.02 } else { 0.05 })));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILM: &[u8] = include_bytes!("../../gryt-core/tests/film.mp4");

    const AV1: &[u8] = include_bytes!("../../gryt-core/tests/av1.mp4");

    fn film(bytes: &[u8]) -> (Film, Store) {
        let store = Store::default();
        let pieces = fmp4::Cutter::default().push(bytes);
        let mut parts = vec![];
        let mut head = None;
        for (i, p) in pieces.into_iter().enumerate() {
            let (name, bytes) = match p {
                fmp4::Piece::Head(b) => {
                    head = fmp4::head(&b);
                    ("head".to_string(), b)
                }
                fmp4::Piece::Part(b) => {
                    let (from, to) = fmp4::span(&fmp4::samples(head.as_ref().unwrap(), &b).unwrap()).unwrap();
                    parts.push(Part { name: i.to_string(), head: "head".into(), from: from + 10.0, to: to + 10.0, shift: 10.0 });
                    (i.to_string(), b)
                }
            };
            store.0.lock().unwrap().insert(name, Some(Arc::new(bytes)));
        }
        (Film { id: "a".into(), clock: Default::default(), parts, sound: vec![], loud: 1.0 }, store)
    }

    #[test]
    fn every_picture_comes_out_once_and_in_order() {
        for bytes in [FILM, AV1] {
            in_order(film(bytes));
        }
    }

    fn in_order((film, store): (Film, Store)) {
        let site = Site::default();
        let mut r = Reel::open(&film, 10.0, &store, &site).unwrap().unwrap();
        let mut all = BTreeMap::new();
        for _ in 0..2 {
            while r.step(&film, &store, &site).unwrap() {}
            all.append(&mut r.ready);
        }
        let times: Vec<i64> = all.keys().copied().collect();
        r.ready = all;
        r.step(&film, &store, &site).unwrap();
        assert!(times.len() == 20 && times.windows(2).all(|p| (p[1] - p[0] - 100_000).abs() < 2_000), "{times:?}");
        assert!(r.due(9.0).is_none());
        assert!(r.due(film.parts[0].from + 0.55).is_some() && r.ready.len() == times.len() - 6, "only the last one due is shown");
    }

    #[test]
    fn every_packet_of_the_sound_is_handed_over_once() {
        const SOUND: &[u8] = include_bytes!("../../gryt-core/tests/sound.webm");
        let (store, mut parts, mut head) = (Store::default(), vec![], None);
        for (i, p) in webm::Cutter::default().push(SOUND).into_iter().enumerate() {
            let (name, bytes) = match p {
                fmp4::Piece::Head(b) => {
                    head = webm::head(&b);
                    ("head".to_string(), b)
                }
                fmp4::Piece::Part(b) => {
                    let (from, to) = webm::span(&webm::packets(head.as_ref().unwrap(), &b).unwrap()).unwrap();
                    parts.push(Part { name: i.to_string(), head: "head".into(), from: from + 5.0, to: to + 5.0, shift: 5.0 });
                    (i.to_string(), b)
                }
            };
            store.0.lock().unwrap().insert(name, Some(Arc::new(bytes)));
        }
        let (mut now, mut given, mut at) = (None, 0, 5.0);
        for ms in (0..2200).step_by(10) {
            at = hand_over(&parts, &mut now, &store, &Site::default(), at, 5.0 + f64::from(ms) / 1000.0, |p| given += usize::from(!p.is_empty()));
        }
        assert!((100..=102).contains(&given) && (at - 7.0).abs() < 0.03, "{given} {at}");
        let half = hand_over(&parts, &mut now, &store, &Site::default(), 6.0, 6.08, |_| given += 1);
        assert!((half - 6.08).abs() < 0.021 && (103..=107).contains(&given), "{half} {given}");
        assert_eq!(hand_over(&parts, &mut now, &store, &Site::default(), 99.0, 100.0, |_| panic!()), 99.0);
    }

    #[test]
    fn it_starts_from_the_whole_picture_before_the_moment() {
        let (film, store) = film(FILM);
        let r = Reel::open(&film, film.parts[1].from + 0.5, &store, &Site::default()).unwrap().unwrap();
        assert_eq!((r.reading.part.name.as_str(), r.reading.next), (film.parts[1].name.as_str(), 0));
        assert!(Reel::open(&film, 99.0, &store, &Site::default()).is_none());
    }
}
