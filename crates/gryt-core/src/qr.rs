
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ecc {
    Low,
    Medium,
    Quartile,
    High,
}

impl Ecc {
    fn index(self) -> usize {
        self as usize
    }
    fn format_bits(self) -> u32 {
        match self {
            Ecc::Low => 1,
            Ecc::Medium => 0,
            Ecc::Quartile => 3,
            Ecc::High => 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Qr {
    pub version: usize,
    pub mask: u8,
    pub size: usize,
    pub modules: Vec<bool>,
}

impl Qr {
    pub fn dark(&self, x: usize, y: usize) -> bool {
        self.modules[y * self.size + x]
    }
}

const ECC_PER_BLOCK: [[u8; 41]; 4] = [
    [0, 7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28, 28, 28, 30, 30, 26, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
    [0, 10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26, 26, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28],
    [0, 13, 22, 18, 26, 18, 24, 18, 22, 20, 24, 28, 26, 24, 20, 30, 24, 28, 28, 26, 30, 28, 30, 30, 30, 30, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
    [0, 17, 28, 22, 16, 22, 28, 26, 26, 24, 28, 24, 28, 22, 24, 24, 30, 28, 28, 26, 28, 30, 24, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
];

const BLOCKS: [[u8; 41]; 4] = [
    [0, 1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8, 8, 9, 9, 10, 12, 12, 12, 13, 14, 15, 16, 17, 18, 19, 19, 20, 21, 22, 24, 25],
    [0, 1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16, 17, 17, 18, 20, 21, 23, 25, 26, 28, 29, 31, 33, 35, 37, 38, 40, 43, 45, 47, 49],
    [0, 1, 1, 2, 2, 4, 4, 6, 6, 8, 8, 8, 10, 12, 16, 12, 17, 16, 18, 21, 20, 23, 23, 25, 27, 29, 34, 34, 35, 38, 40, 43, 45, 48, 51, 53, 56, 59, 62, 65, 68],
    [0, 1, 1, 2, 4, 4, 4, 5, 6, 8, 8, 11, 11, 16, 16, 18, 16, 19, 21, 25, 25, 25, 34, 30, 32, 35, 37, 40, 42, 45, 48, 51, 54, 57, 60, 63, 66, 70, 74, 77, 81],
];

const ALPHANUMERIC: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";

#[derive(Clone, Copy)]
enum Mode {
    Numeric,
    Alphanumeric,
    Byte,
}

impl Mode {
    fn indicator(self) -> u32 {
        match self {
            Mode::Numeric => 1,
            Mode::Alphanumeric => 2,
            Mode::Byte => 4,
        }
    }
    fn count_bits(self, version: usize) -> usize {
        let at = match version {
            1..=9 => 0,
            10..=26 => 1,
            _ => 2,
        };
        match self {
            Mode::Numeric => [10, 12, 14][at],
            Mode::Alphanumeric => [9, 11, 13][at],
            Mode::Byte => [8, 16, 16][at],
        }
    }
}

struct Bits(Vec<bool>);

impl Bits {
    fn push(&mut self, value: u32, len: usize) {
        for i in (0..len).rev() {
            self.0.push((value >> i) & 1 == 1);
        }
    }
}

fn segment(text: &str) -> (Mode, usize, Vec<bool>) {
    let mut bits = Bits(Vec::new());
    if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) {
        let digits = text.as_bytes();
        for chunk in digits.chunks(3) {
            let value = chunk.iter().fold(0u32, |n, d| n * 10 + u32::from(d - b'0'));
            bits.push(value, chunk.len() * 3 + 1);
        }
        return (Mode::Numeric, digits.len(), bits.0);
    }
    if !text.is_empty() && text.chars().all(|c| ALPHANUMERIC.contains(c)) {
        let values: Vec<u32> = text.chars().map(|c| ALPHANUMERIC.find(c).unwrap_or(0) as u32).collect();
        for pair in values.chunks(2) {
            match pair {
                [a, b] => bits.push(a * 45 + b, 11),
                [a] => bits.push(*a, 6),
                _ => {}
            }
        }
        return (Mode::Alphanumeric, values.len(), bits.0);
    }
    for b in text.bytes() {
        bits.push(u32::from(b), 8);
    }
    (Mode::Byte, text.len(), bits.0)
}

fn raw_modules(version: usize) -> usize {
    let mut n = (16 * version + 128) * version + 64;
    if version >= 2 {
        let align = version / 7 + 2;
        n -= (25 * align - 10) * align - 55;
        if version >= 7 {
            n -= 36;
        }
    }
    n
}

fn data_codewords(version: usize, ecc: Ecc) -> usize {
    raw_modules(version) / 8 - usize::from(ECC_PER_BLOCK[ecc.index()][version]) * usize::from(BLOCKS[ecc.index()][version])
}

fn gf_mul(x: u8, y: u8) -> u8 {
    let mut z: u32 = 0;
    for i in (0..8).rev() {
        z = (z << 1) ^ ((z >> 7) * 0x11d);
        z ^= ((u32::from(y) >> i) & 1) * u32::from(x);
    }
    z as u8
}

fn rs_divisor(degree: usize) -> Vec<u8> {
    let mut result = vec![0u8; degree];
    result[degree - 1] = 1;
    let mut root = 1u8;
    for _ in 0..degree {
        for j in 0..degree {
            result[j] = gf_mul(result[j], root);
            if j + 1 < degree {
                result[j] ^= result[j + 1];
            }
        }
        root = gf_mul(root, 0x02);
    }
    result
}

fn rs_remainder(data: &[u8], divisor: &[u8]) -> Vec<u8> {
    let mut result = vec![0u8; divisor.len()];
    for &b in data {
        let factor = b ^ result[0];
        result.remove(0);
        result.push(0);
        for (r, &d) in result.iter_mut().zip(divisor) {
            *r ^= gf_mul(d, factor);
        }
    }
    result
}

fn with_ecc(data: &[u8], version: usize, ecc: Ecc) -> Vec<u8> {
    let blocks = usize::from(BLOCKS[ecc.index()][version]);
    let ecc_len = usize::from(ECC_PER_BLOCK[ecc.index()][version]);
    let raw = raw_modules(version) / 8;
    let short_count = blocks - raw % blocks;
    let short_len = raw / blocks;
    let divisor = rs_divisor(ecc_len);
    let mut all: Vec<Vec<u8>> = Vec::with_capacity(blocks);
    let mut k = 0;
    for i in 0..blocks {
        let len = short_len - ecc_len + usize::from(i >= short_count);
        let mut block = data[k..k + len].to_vec();
        k += len;
        let rem = rs_remainder(&block, &divisor);
        if i < short_count {
            block.push(0);
        }
        block.extend(rem);
        all.push(block);
    }
    let mut out = Vec::with_capacity(raw);
    for i in 0..all[0].len() {
        for (j, block) in all.iter().enumerate() {
            if i != short_len - ecc_len || j >= short_count {
                out.push(block[i]);
            }
        }
    }
    out
}

struct Grid {
    size: usize,
    modules: Vec<bool>,
    function: Vec<bool>,
}

impl Grid {
    fn get(&self, x: usize, y: usize) -> bool {
        self.modules[y * self.size + x]
    }
    fn set_function(&mut self, x: usize, y: usize, dark: bool) {
        self.modules[y * self.size + x] = dark;
        self.function[y * self.size + x] = true;
    }

    fn draw_function_patterns(&mut self, version: usize, ecc: Ecc) {
        let size = self.size;
        for i in 0..size {
            self.set_function(6, i, i % 2 == 0);
            self.set_function(i, 6, i % 2 == 0);
        }
        self.finder(3, 3);
        self.finder(size as i32 - 4, 3);
        self.finder(3, size as i32 - 4);
        let align = alignment_positions(version);
        let n = align.len();
        for i in 0..n {
            for j in 0..n {
                let corner = (i == 0 && j == 0) || (i == 0 && j == n - 1) || (i == n - 1 && j == 0);
                if !corner {
                    self.alignment(align[i], align[j]);
                }
            }
        }
        self.draw_format(ecc, 0);
        self.draw_version(version);
    }

    fn finder(&mut self, x: i32, y: i32) {
        for dy in -4i32..=4 {
            for dx in -4i32..=4 {
                let dist = dx.abs().max(dy.abs());
                let (xx, yy) = (x + dx, y + dy);
                if (0..self.size as i32).contains(&xx) && (0..self.size as i32).contains(&yy) {
                    self.set_function(xx as usize, yy as usize, dist != 2 && dist != 4);
                }
            }
        }
    }

    fn alignment(&mut self, x: usize, y: usize) {
        for dy in -2i32..=2 {
            for dx in -2i32..=2 {
                let dark = dx.abs().max(dy.abs()) != 1;
                self.set_function((x as i32 + dx) as usize, (y as i32 + dy) as usize, dark);
            }
        }
    }

    fn draw_format(&mut self, ecc: Ecc, mask: u8) {
        let data = (ecc.format_bits() << 3) | u32::from(mask);
        let mut rem = data;
        for _ in 0..10 {
            rem = (rem << 1) ^ ((rem >> 9) * 0x537);
        }
        let bits = ((data << 10) | rem) ^ 0x5412;
        let bit = |i: usize| (bits >> i) & 1 == 1;
        for i in 0..=5 {
            self.set_function(8, i, bit(i));
        }
        self.set_function(8, 7, bit(6));
        self.set_function(8, 8, bit(7));
        self.set_function(7, 8, bit(8));
        for i in 9..15 {
            self.set_function(14 - i, 8, bit(i));
        }
        let size = self.size;
        for i in 0..8 {
            self.set_function(size - 1 - i, 8, bit(i));
        }
        for i in 8..15 {
            self.set_function(8, size - 15 + i, bit(i));
        }
        self.set_function(8, size - 8, true);
    }

    fn draw_version(&mut self, version: usize) {
        if version < 7 {
            return;
        }
        let mut rem = version as u32;
        for _ in 0..12 {
            rem = (rem << 1) ^ ((rem >> 11) * 0x1f25);
        }
        let bits = ((version as u32) << 12) | rem;
        for i in 0..18 {
            let dark = (bits >> i) & 1 == 1;
            let a = self.size - 11 + i % 3;
            let b = i / 3;
            self.set_function(a, b, dark);
            self.set_function(b, a, dark);
        }
    }

    fn draw_codewords(&mut self, data: &[u8]) {
        let size = self.size;
        let total = data.len() * 8;
        let mut i = 0;
        let mut right = size as i32 - 1;
        while right >= 1 {
            if right == 6 {
                right = 5;
            }
            for vert in 0..size {
                for j in 0..2 {
                    let x = (right - j) as usize;
                    let upward = (right + 1) & 2 == 0;
                    let y = if upward { size - 1 - vert } else { vert };
                    if !self.function[y * size + x] && i < total {
                        self.modules[y * size + x] = (data[i >> 3] >> (7 - (i & 7))) & 1 == 1;
                        i += 1;
                    }
                }
            }
            right -= 2;
        }
    }

    fn apply_mask(&mut self, mask: u8) {
        let size = self.size;
        for y in 0..size {
            for x in 0..size {
                let invert = match mask {
                    0 => (x + y) % 2 == 0,
                    1 => y % 2 == 0,
                    2 => x % 3 == 0,
                    3 => (x + y) % 3 == 0,
                    4 => (x / 3 + y / 2) % 2 == 0,
                    5 => x * y % 2 + x * y % 3 == 0,
                    6 => (x * y % 2 + x * y % 3) % 2 == 0,
                    _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
                };
                if invert && !self.function[y * size + x] {
                    self.modules[y * size + x] ^= true;
                }
            }
        }
    }

    fn penalty(&self) -> u64 {
        let size = self.size;
        let mut result = 0u64;
        for line in 0..2 {
            for a in 0..size {
                let mut colour = false;
                let mut run = 0usize;
                let mut history = [0usize; 7];
                for b in 0..size {
                    let dark = if line == 0 { self.get(b, a) } else { self.get(a, b) };
                    if dark == colour {
                        run += 1;
                        if run == 5 {
                            result += 3;
                        } else if run > 5 {
                            result += 1;
                        }
                    } else {
                        add_history(run, &mut history, size);
                        if !colour {
                            result += count_patterns(&history) * 40;
                        }
                        colour = dark;
                        run = 1;
                    }
                }
                if colour {
                    add_history(run, &mut history, size);
                    run = 0;
                }
                run += size;
                add_history(run, &mut history, size);
                result += count_patterns(&history) * 40;
            }
        }
        for y in 0..size - 1 {
            for x in 0..size - 1 {
                let c = self.get(x, y);
                if c == self.get(x + 1, y) && c == self.get(x, y + 1) && c == self.get(x + 1, y + 1) {
                    result += 3;
                }
            }
        }
        let dark = self.modules.iter().filter(|&&m| m).count() as i64;
        let total = (size * size) as i64;
        let off = (dark * 20 - total * 10).abs();
        let k = (off + total - 1) / total - 1;
        result + (k * 10) as u64
    }
}

fn add_history(mut run: usize, history: &mut [usize; 7], size: usize) {
    if history[0] == 0 {
        run += size;
    }
    history.copy_within(0..6, 1);
    history[0] = run;
}

fn count_patterns(h: &[usize; 7]) -> u64 {
    let n = h[1];
    let core = n > 0 && h[2] == n && h[3] == n * 3 && h[4] == n && h[5] == n;
    u64::from(core && h[0] >= n * 4 && h[6] >= n) + u64::from(core && h[6] >= n * 4 && h[0] >= n)
}

fn alignment_positions(version: usize) -> Vec<usize> {
    if version == 1 {
        return Vec::new();
    }
    let n = version / 7 + 2;
    let step = (version * 8 + n * 3 + 5) / (n * 4 - 4) * 2;
    let mut out = vec![6];
    let mut pos = version * 4 + 10;
    while out.len() < n {
        out.insert(1, pos);
        pos -= step;
    }
    out
}

pub fn encode(text: &str, ecc: Ecc) -> Option<Qr> {
    let (mode, count, data_bits) = segment(text);
    let mut version = 1;
    let used = loop {
        let count_bits = mode.count_bits(version);
        if count < (1 << count_bits) {
            let used = 4 + count_bits + data_bits.len();
            if used <= data_codewords(version, ecc) * 8 {
                break used;
            }
        }
        if version == 40 {
            return None;
        }
        version += 1;
    };
    let capacity = data_codewords(version, ecc) * 8;
    let mut bits = Bits(Vec::with_capacity(capacity));
    bits.push(mode.indicator(), 4);
    bits.push(count as u32, mode.count_bits(version));
    bits.0.extend(data_bits);
    debug_assert_eq!(bits.0.len(), used);
    bits.push(0, (capacity - bits.0.len()).min(4));
    let pad = (8 - bits.0.len() % 8) % 8;
    bits.push(0, pad);
    let mut fill = [0xecu32, 0x11].into_iter().cycle();
    while bits.0.len() < capacity {
        bits.push(fill.next().unwrap_or(0), 8);
    }
    let bytes: Vec<u8> = bits.0.chunks(8).map(|c| c.iter().fold(0u8, |b, &bit| (b << 1) | u8::from(bit))).collect();

    let size = version * 4 + 17;
    let mut grid = Grid { size, modules: vec![false; size * size], function: vec![false; size * size] };
    grid.draw_function_patterns(version, ecc);
    grid.draw_codewords(&with_ecc(&bytes, version, ecc));
    let mut best = (u64::MAX, 0u8);
    for mask in 0..8 {
        grid.apply_mask(mask);
        grid.draw_format(ecc, mask);
        let score = grid.penalty();
        if score < best.0 {
            best = (score, mask);
        }
        grid.apply_mask(mask);
    }
    grid.apply_mask(best.1);
    grid.draw_format(ecc, best.1);
    Some(Qr { version, mask: best.1, size, modules: grid.modules })
}

pub fn svg(art: &Art, logo: &str) -> String {
    let box_size = art.size + 6;
    let mark = art.logo.map(|l| format!(r#"<g transform="translate({} {}) scale({})">{logo}</g>"#, l.x, l.y, l.size / 1024.0)).unwrap_or_default();
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-3 -3 {box_size} {box_size}"><rect x="-3" y="-3" width="{box_size}" height="{box_size}" rx="3" fill="#fff"/><path d="{}{}" fill="#000"/>{mark}</svg>"##,
        art.finders, art.dots
    )
}

#[derive(Debug, Clone, PartialEq)]
pub struct Art {
    pub size: usize,
    pub dots: String,
    pub finders: String,
    pub logo: Option<ArtLogo>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArtLogo {
    pub x: f64,
    pub y: f64,
    pub size: f64,
}

const DOT_RADIUS: f64 = 0.45;
const LOGO_SHARE: f64 = 0.24;

pub fn art(qr: &Qr, logo: bool) -> Art {
    art_of(qr.size, |x, y| qr.dark(x, y), logo)
}

pub fn art_of(size: usize, dark: impl Fn(usize, usize) -> bool, logo: bool) -> Art {
    let in_finder = |x: usize, y: usize| (x < 7 && y < 7) || (x + 7 >= size && y < 7) || (x < 7 && y + 7 >= size);

    let mut hole = if logo { (size as f64 * LOGO_SHARE).round() as usize } else { 0 };
    if hole > 0 && hole % 2 != size % 2 {
        hole += 1;
    }
    let start = (size as f64 - hole as f64) / 2.0;
    let in_hole = |x: usize, y: usize| hole > 0 && x as f64 >= start && (x as f64) < start + hole as f64 && y as f64 >= start && (y as f64) < start + hole as f64;

    let mut dots = String::new();
    for y in 0..size {
        for x in 0..size {
            if !dark(x, y) || in_finder(x, y) || in_hole(x, y) {
                continue;
            }
            let top = y as f64 + 0.5 - DOT_RADIUS;
            let d = DOT_RADIUS * 2.0;
            let r = DOT_RADIUS;
            dots.push_str(&format!("M{} {top}a{r} {r} 0 1 1 0 {d}a{r} {r} 0 1 1 0 -{d}z", x as f64 + 0.5));
        }
    }

    let mut finders = String::new();
    if size >= 7 {
        for (x, y) in [(0, 0), (size - 7, 0), (0, size - 7)] {
            finders.push_str(&rounded_square(x, y, 7, 2.2, false));
            finders.push_str(&rounded_square(x + 1, y + 1, 5, 1.4, true));
            finders.push_str(&rounded_square(x + 2, y + 2, 3, 1.0, false));
        }
    }

    Art { size, dots, finders, logo: (hole > 0).then_some(ArtLogo { x: start, y: start, size: hole as f64 }) }
}

fn rounded_square(x: usize, y: usize, side: usize, r: f64, hole: bool) -> String {
    let s = side as f64 - 2.0 * r;
    let (x, y) = (x as f64, y as f64);
    if hole {
        format!("M{} {y}a{r} {r} 0 0 0 -{r} {r}v{s}a{r} {r} 0 0 0 {r} {r}h{s}a{r} {r} 0 0 0 {r} -{r}v-{s}a{r} {r} 0 0 0 -{r} -{r}z", x + r)
    } else {
        format!("M{} {y}h{s}a{r} {r} 0 0 1 {r} {r}v{s}a{r} {r} 0 0 1 -{r} {r}h-{s}a{r} {r} 0 0 1 -{r} -{r}v-{s}a{r} {r} 0 0 1 {r} -{r}z", x + r)
    }
}
