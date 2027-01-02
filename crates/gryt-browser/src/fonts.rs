use std::collections::BTreeMap;

use gryt_core::page_list::{Face, Item, What};
use serde_json::Value;
use skrifa::instance::Size;
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::{FileRef, TableProvider};
use skrifa::{FontRef, GlyphId, MetadataProvider, Tag};

const MOST: usize = 8 << 20;
// After the font names, the width the page asks for.
pub const WIDTH: &str = "wdth";
const MAX_FACES: usize = 40;

// One of the site's own fonts that Chromium has loaded, as it tells about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Loaded {
    family: String,
    weight: (u16, u16),
    italic: bool,
    // How far the file itself can go, when it holds more than one weight.
    axis: Option<(u16, u16)>,
    // The same for how wide its letters are.
    widths: Option<(u16, u16)>,
    // Has the ordinary letters, and not only those of some other script.
    plain: bool,
    src: String,
}

impl Loaded {
    pub fn read(v: &Value) -> Option<Loaded> {
        let src = v["src"].as_str().filter(|s| !s.is_empty())?;
        let named = |w: &str| match w {
            "normal" => 400,
            "bold" => 700,
            w => w.parse::<f32>().map_or(400, |w| w as u16),
        };
        let mut weights = v["fontWeight"].as_str().unwrap_or("400").split_whitespace().map(named);
        let from = weights.next().unwrap_or(400);
        let axis = |tag: &str| v["fontVariationAxes"].as_array().into_iter().flatten().find(|a| a["tag"] == tag);
        let end = |a: &Value, k: &str| a[k].as_f64().unwrap_or(400.0) as u16;
        Some(Loaded {
            family: v["fontFamily"].as_str()?.trim_matches(['"', '\'']).into(),
            weight: (from, weights.next().unwrap_or(from).max(from)),
            italic: v["fontStyle"].as_str().is_some_and(|s| s != "normal"),
            axis: axis("wght").map(|a| (end(a, "minValue"), end(a, "maxValue"))),
            widths: axis(WIDTH).map(|a| (end(a, "minValue"), end(a, "maxValue"))),
            plain: covers(v["unicodeRange"].as_str().unwrap_or_default(), 'e' as u32),
            src: src.into(),
        })
    }

    // The weight this file is asked for. 0 when it only has the one.
    fn at(&self, weight: u16) -> u16 {
        self.axis.map_or(0, |(from, to)| weight.clamp(self.weight.0, self.weight.1).clamp(from, to))
    }

    fn wide(&self, family: &str) -> String {
        let asked = family.rsplit_once(", ").and_then(|(_, last)| last.strip_prefix(WIDTH)?.trim().parse::<f32>().ok());
        asked.zip(self.widths).map_or(String::new(), |(w, (from, to))| format!("w{}", (w as u16).clamp(from, to)))
    }
}

// "U+0-FF, U+131, U+4??"
fn covers(range: &str, c: u32) -> bool {
    let all = range.split(',').filter_map(|r| r.trim().strip_prefix("U+").or(r.trim().strip_prefix("u+")));
    let mut none = true;
    for r in all {
        none = false;
        let (from, to) = r.split_once('-').map_or((r.replace('?', "0"), r.replace('?', "F")), |(a, b)| (a.into(), b.into()));
        if let (Ok(a), Ok(b)) = (u32::from_str_radix(&from, 16), u32::from_str_radix(&to, 16))
            && (a..=b).contains(&c)
        {
            return true;
        }
    }
    none
}

// The site's own font for these words, if that's what they're in. A font from the system before it in the list wins.
fn pick<'a>(css: &str, weight: u16, italic: bool, all: &'a [Loaded]) -> Vec<&'a Loaded> {
    let names = css.split(',').map(|n| n.trim().trim_matches(['"', '\'']));
    let system = ["system-ui", "-apple-system", "BlinkMacSystemFont", "sans-serif", "serif", "monospace", "ui-sans-serif", "ui-serif", "ui-monospace"];
    let Some(name) = names.take_while(|n| !system.contains(n)).find(|n| all.iter().any(|l| l.family.eq_ignore_ascii_case(n))) else { return vec![] };
    let of: Vec<&Loaded> = all.iter().filter(|l| l.family.eq_ignore_ascii_case(name)).collect();
    let slant = if of.iter().any(|l| l.italic == italic) { italic } else { !italic };
    let far = |l: &Loaded| {
        let (from, to) = l.weight;
        if (from..=to).contains(&weight) {
            return 0;
        }
        let near = if weight < from { from } else { to };
        // Below 400 lighter ones come first, and above it heavier ones.
        let wrong = if weight <= 500 { near > weight } else { near < weight };
        i32::from(near).abs_diff(weight.into()) + if wrong { 1000 } else { 0 }
    };
    let Some(best) = of.iter().filter(|l| l.italic == slant).map(|l| far(l)).min() else { return vec![] };
    let mut found: Vec<&Loaded> = of.into_iter().filter(|l| l.italic == slant && far(l) == best).collect();
    found.sort_by_key(|l| !l.plain);
    found
}

// What the words on a page need, by names that say where each comes from.
pub fn wanted(items: &[Item], all: &[Loaded]) -> Vec<Face> {
    let mut out: BTreeMap<(String, u16, bool), Vec<String>> = BTreeMap::new();
    for item in items {
        let What::Text(t) = &item.what else { continue };
        out.entry((t.family.clone(), t.weight, t.italic)).or_insert_with(|| pick(&t.family, t.weight, t.italic, all).into_iter().map(|l| format!("font:{}{}:{}", l.at(t.weight), l.wide(&t.family), l.src)).collect());
    }
    out.into_iter().filter(|(_, files)| !files.is_empty()).take(MAX_FACES).map(|((family, weight, italic), files)| Face { family, weight, italic, files }).collect()
}

// How thick and how wide the letters are to be. 0 is as they come.
pub type Cut = (u16, u16);

// The cut and the address in a name made above.
pub fn parts(name: &str) -> Option<(Cut, &str)> {
    let (cut, src) = name.strip_prefix("font:")?.split_once(':')?;
    let (weight, width) = cut.split_once('w').unwrap_or((cut, "0"));
    Some(((weight.parse().ok()?, width.parse().ok()?), src))
}

#[derive(Default)]
struct Outline {
    lines: Vec<Vec<(i16, i16, bool)>>,
    // Shapes that this kind of font can't have.
    odd: bool,
}

impl Outline {
    fn point(&mut self, x: f32, y: f32, on: bool) {
        let p = (x.round() as i16, y.round() as i16, on);
        match self.lines.last_mut() {
            Some(l) => l.push(p),
            None => self.odd = true,
        }
    }
}

impl OutlinePen for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.lines.push(vec![]);
        self.point(x, y, true);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.point(x, y, true);
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.point(cx, cy, false);
        self.point(x, y, true);
    }

    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
        self.odd = true;
    }

    fn close(&mut self) {
        if let Some(l) = self.lines.last_mut()
            && l.len() > 1
            && l.first() == l.last()
        {
            l.pop();
        }
    }
}

impl Outline {
    // As the glyf table has it: plain points, each with its whole step from the one before.
    fn pack(&self) -> (Vec<u8>, i16) {
        let points: Vec<_> = self.lines.iter().flatten().copied().collect();
        if points.is_empty() {
            return (vec![], 0);
        }
        let (xs, ys) = (points.iter().map(|p| p.0), points.iter().map(|p| p.1));
        let left = xs.clone().min().unwrap_or(0);
        let mut out = vec![];
        for v in [self.lines.len() as i16, left, ys.clone().min().unwrap_or(0), xs.clone().max().unwrap_or(0), ys.clone().max().unwrap_or(0)] {
            out.extend(v.to_be_bytes());
        }
        let mut last = 0;
        for l in &self.lines {
            last += l.len();
            out.extend((last as u16 - 1).to_be_bytes());
        }
        out.extend([0, 0]);
        // The first point also says that lines may lie over each other.
        out.extend(points.iter().enumerate().map(|(i, p)| u8::from(p.2) | if i == 0 { 0x40 } else { 0 }));
        for all in [xs.collect::<Vec<_>>(), ys.collect()] {
            let mut at = 0i16;
            for v in all {
                out.extend(v.wrapping_sub(at).to_be_bytes());
                at = v;
            }
        }
        out.resize(out.len().next_multiple_of(4), 0);
        (out, left)
    }
}

type Tables = BTreeMap<[u8; 4], Vec<u8>>;

// What the apps need to draw letters. Programs that fonts carry along are left out.
const KEPT: [&[u8; 4]; 14] = [b"head", b"hhea", b"maxp", b"OS/2", b"cmap", b"glyf", b"loca", b"hmtx", b"post", b"GSUB", b"GPOS", b"GDEF", b"kern", b"CFF "];

fn put(b: &mut [u8], at: usize, v: u16) {
    if let Some(to) = b.get_mut(at..at + 2) {
        to.copy_from_slice(&v.to_be_bytes());
    }
}

// Draws every letter at this weight and writes them down as an ordinary font's.
fn bake(font: &FontRef, (weight, width): Cut, t: &mut Tables) -> Option<()> {
    let at = font.axes().location([("wght", weight), (WIDTH, width)].into_iter().filter(|(_, v)| *v > 0).map(|(k, v)| (k, f32::from(v))));
    let (letters, widths) = (font.outline_glyphs(), font.glyph_metrics(Size::unscaled(), &at));
    let many = font.maxp().ok()?.num_glyphs();
    let (mut glyf, mut loca, mut hmtx) = (vec![], vec![], vec![]);
    let (mut points, mut lines) = (0, 0);
    for g in 0..many {
        let mut o = Outline::default();
        if let Some(l) = letters.get(GlyphId::from(g)) {
            l.draw(DrawSettings::unhinted(Size::unscaled(), &at), &mut o).ok()?;
        }
        if o.odd {
            return None;
        }
        points = points.max(o.lines.iter().map(Vec::len).sum());
        lines = lines.max(o.lines.len());
        loca.extend((glyf.len() as u32).to_be_bytes());
        let (b, left) = o.pack();
        glyf.extend(b);
        hmtx.extend((widths.advance_width(GlyphId::from(g))?.round() as u16).to_be_bytes());
        hmtx.extend(left.to_be_bytes());
    }
    loca.extend((glyf.len() as u32).to_be_bytes());
    put(t.get_mut(b"head")?, 50, 1);
    put(t.get_mut(b"hhea")?, 34, many);
    let maxp = t.get_mut(b"maxp")?;
    maxp.resize(32, 0);
    maxp[..4].copy_from_slice(&[0, 1, 0, 0]);
    for (at, v) in [(6, points as u16), (8, lines as u16), (10, 0), (12, 0), (14, 2), (16, 0), (18, 0), (20, 0), (22, 0), (24, 0), (26, 0), (28, 0), (30, 0)] {
        put(maxp, at, v);
    }
    t.extend([(*b"glyf", glyf), (*b"loca", loca), (*b"hmtx", hmtx)]);
    Some(())
}

fn named(name: &str) -> Vec<u8> {
    let (plain, wide): (Vec<u8>, Vec<u8>) = (name.bytes().collect(), name.encode_utf16().flat_map(u16::to_be_bytes).collect());
    let (regular, regular_wide) = (b"Regular".to_vec(), "Regular".encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<u8>>());
    let mut text = vec![];
    let mut place = |b: &[u8]| {
        text.extend_from_slice(b);
        [b.len() as u16, (text.len() - b.len()) as u16]
    };
    let mut rows: Vec<[u16; 6]> = vec![];
    for (system, kind, language, own, style) in [(1, 0, 0, plain, regular), (3, 1, 0x409, wide, regular_wide)] {
        for id in [1, 2, 4, 6] {
            let [long, at] = place(if id == 2 { &style } else { &own });
            rows.push([system, kind, language, id, long, at]);
        }
    }
    let head = [0, rows.len() as u16, 6 + 12 * rows.len() as u16];
    head.into_iter().chain(rows.into_iter().flatten()).flat_map(u16::to_be_bytes).chain(text).collect()
}

fn sum(b: &[u8]) -> u32 {
    b.chunks(4).fold(0u32, |n, c| n.wrapping_add(u32::from_be_bytes(std::array::from_fn(|i| c.get(i).copied().unwrap_or(0)))))
}

fn written(mut t: Tables) -> Vec<u8> {
    if let Some(head) = t.get_mut(b"head").and_then(|h| h.get_mut(8..12)) {
        head.fill(0);
    }
    let many = t.len() as u16;
    let near = 1u16 << many.ilog2();
    let mut out: Vec<u8> = if t.contains_key(b"CFF ") { b"OTTO".to_vec() } else { vec![0, 1, 0, 0] };
    out.extend([many, near * 16, many.ilog2() as u16, (many - near) * 16].into_iter().flat_map(u16::to_be_bytes));
    let mut at = out.len() + 16 * t.len();
    let mut head = 0;
    for (tag, b) in &t {
        if tag == b"head" {
            head = at;
        }
        out.extend_from_slice(tag);
        out.extend([sum(b), at as u32, b.len() as u32].into_iter().flat_map(u32::to_be_bytes));
        at += b.len().next_multiple_of(4);
    }
    for b in t.values() {
        out.extend_from_slice(b);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    let whole = 0xb1b0_afba_u32.wrapping_sub(sum(&out));
    if let Some(to) = out.get_mut(head + 8..head + 12).filter(|_| head > 0) {
        to.copy_from_slice(&whole.to_be_bytes());
    }
    out
}

// An ordinary font under a name of its own, from what the site sent. A cut of 0 takes it as it is.
pub fn plain(file: &[u8], cut: Cut, name: &str) -> Option<Vec<u8>> {
    let open = match file.get(..4)? {
        b"wOF2" => wuff::decompress_woff2(file).ok()?,
        b"wOFF" => wuff::decompress_woff1(file).ok()?,
        _ => file.to_vec(),
    };
    if open.len() > MOST * 4 {
        return None;
    }
    let FileRef::Font(font) = FileRef::new(&open).ok()? else { return None };
    let mut t: Tables = KEPT.iter().filter_map(|k| Some((**k, font.table_data(Tag::new(k))?.as_bytes().to_vec()))).collect();
    if cut != (0, 0) && t.contains_key(b"glyf") {
        bake(&font, cut, &mut t)?;
    }
    if !(t.contains_key(b"glyf") || t.contains_key(b"CFF ")) || !t.contains_key(b"cmap") {
        return None;
    }
    // Each file is a family with one font in it, so the system never has to choose.
    if let Some(os2) = t.get_mut(b"OS/2") {
        put(os2, 4, 400);
        put(os2, 62, 0x40);
    }
    put(t.get_mut(b"head")?, 44, 0);
    t.insert(*b"name", named(name));
    Some(written(t)).filter(|b| b.len() <= MOST)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryt_core::page_list::Text;
    use serde_json::json;

    const STILL: &[u8] = include_bytes!("../../gryt-desktop/assets/fonts/AtkinsonHyperlegibleNext-Regular.ttf");

    fn loaded(family: &str, weight: &str, style: &str, range: &str, src: &str, axis: Option<(u16, u16)>) -> Loaded {
        let axes = axis.map(|(a, b)| json!([{ "tag": "wght", "minValue": a, "maxValue": b }]));
        Loaded::read(&json!({ "fontFamily": family, "fontWeight": weight, "fontStyle": style, "unicodeRange": range, "src": src, "fontVariationAxes": axes })).unwrap()
    }

    #[test]
    fn words_get_the_file_the_browser_would_pick() {
        let all = [
            loaded("Inter", "100 900", "normal", "U+400-4FF", "cyrillic", Some((100, 900))),
            loaded("Inter", "100 900", "normal", "U+0-FF, U+131", "latin", Some((100, 900))),
            loaded("Inter", "100 900", "italic", "U+0-FF", "slanted", Some((100, 900))),
            loaded("Reith", "400", "normal", "U+0-10FFFF", "r4", None),
            loaded("Reith", "bold", "normal", "U+0-10FFFF", "r7", None),
        ];
        let text = |family: &str, weight: u16, italic: bool| Item { at: [0.0; 4], clip: [0.0; 4], fade: 1.0, fixed: false, sticky: None, turn: None, inner: None, thing: None, what: What::Text(Text { text: "x".into(), family: family.into(), size: 16.0, weight, italic, color: 0, under: None, cut: false, loose: false }) };
        let files = |family: &str, weight: u16, italic: bool| wanted(&[text(family, weight, italic)], &all).pop().map(|f| f.files).unwrap_or_default();
        assert_eq!(files("\"Inter\", sans-serif", 650, false), ["font:650:latin", "font:650:cyrillic"]);
        assert_eq!((files("inter", 400, true), files("Reith", 600, false), files("Reith", 500, false), files("Reith", 300, false)), (vec!["font:400:slanted".to_string()], vec!["font:0:r7".to_string()], vec!["font:0:r4".to_string()], vec!["font:0:r4".to_string()]));
        assert!(files("Arial, sans-serif", 400, false).is_empty() && files("system-ui, Inter", 400, false).is_empty());
        assert_eq!((parts("font:650:https://a.example/x.woff2"), parts("film:1")), (Some(((650, 0), "https://a.example/x.woff2")), None));
        let mut narrow = loaded("Marquee", "100 900", "normal", "U+0-FF", "m", Some((100, 900)));
        narrow.widths = Some((25, 151));
        let made = wanted(&[text("Marquee, sans-serif, wdth 10", 600, false)], &[narrow]).pop().unwrap().files;
        assert_eq!((made[0].as_str(), parts(&made[0])), ("font:600w25:m", Some(((600, 25), "m"))));
    }

    #[test]
    fn a_font_keeps_its_letters_and_gets_a_name_of_its_own() {
        let made = plain(STILL, (0, 0), "Gryt page abc").unwrap();
        let (old, new) = (FontRef::new(STILL).unwrap(), FontRef::new(&made).unwrap());
        let widths = |f: &FontRef| ['A', 'e', '9'].map(|c| f.glyph_metrics(Size::unscaled(), skrifa::instance::LocationRef::default()).advance_width(f.charmap().map(c).unwrap()));
        assert_eq!(widths(&old), widths(&new));
        let name = new.localized_strings(skrifa::string::StringId::FAMILY_NAME).next().unwrap().to_string();
        assert_eq!((name.as_str(), sum(&made)), ("Gryt page abc", 0xb1b0_afba));
    }

    #[test]
    fn letters_written_down_again_look_the_same() {
        // As if it held several weights, which makes every letter go through `bake`.
        let made = plain(STILL, (400, 0), "x").unwrap();
        let (old, new) = (FontRef::new(STILL).unwrap(), FontRef::new(&made).unwrap());
        let area = |f: &FontRef, c: char| {
            let mut o = Outline::default();
            f.outline_glyphs().get(f.charmap().map(c).unwrap()).unwrap().draw(DrawSettings::unhinted(Size::unscaled(), skrifa::instance::LocationRef::default()), &mut o).unwrap();
            let edge = |l: &Vec<(i16, i16, bool)>| (0..l.len()).map(|i| (l[i], l[(i + 1) % l.len()])).map(|(a, b)| i64::from(a.0) * i64::from(b.1) - i64::from(b.0) * i64::from(a.1)).sum::<i64>();
            (o.lines.len(), o.lines.iter().map(edge).sum::<i64>())
        };
        for c in ['A', 'g', '8', '\u{e5}', '%'] {
            assert_eq!(area(&old, c), area(&new, c), "{c}");
        }
    }

    #[test]
    fn nonsense_is_no_font() {
        assert!([&b""[..], b"wOF2", b"wOF2aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", b"\0\x01\0\0", &STILL[..400]].iter().all(|b| plain(b, (400, 0), "x").is_none()));
        assert!(Loaded::read(&json!({ "src": "" })).is_none() && covers("", 65) && covers("U+4?", 65) && !covers("U+5?", 65));
    }
}
