type Fail = &'static str;
const BROKEN: Fail = "the packed data is broken";

// Unpacks one LZMA2 stream onto the end of `out` and says how long it was.
pub fn unpack(packed: &[u8], out: &mut Vec<u8>, max: usize) -> Result<usize, Fail> {
    let mut at = 0;
    let mut start = out.len();
    let mut lzma: Option<Lzma> = None;
    loop {
        let byte = |i: usize| packed.get(i).copied().map(usize::from).ok_or("cut short");
        let control = byte(at)?;
        if control == 0 {
            return Ok(at + 1);
        }
        if at == 0 && control != 1 && control < 0xe0 {
            return Err(BROKEN);
        }
        if control == 1 || control >= 0xe0 {
            start = out.len();
        }
        if control < 0x80 {
            if control > 2 {
                return Err(BROKEN);
            }
            let len = (byte(at + 1)? << 8) + byte(at + 2)? + 1;
            let raw = packed.get(at + 3..at + 3 + len).ok_or("cut short")?;
            if out.len() + len > max {
                return Err("larger than expected");
            }
            out.extend_from_slice(raw);
            at += 3 + len;
            continue;
        }
        let size = ((control & 0x1f) << 16) + (byte(at + 1)? << 8) + byte(at + 2)? + 1;
        let len = (byte(at + 3)? << 8) + byte(at + 4)? + 1;
        at += 5;
        if control >= 0xc0 {
            lzma = Some(Lzma::new(byte(at)?)?);
            at += 1;
        } else if control >= 0xa0 {
            lzma.as_mut().ok_or(BROKEN)?.reset();
        }
        if out.len() + size > max {
            return Err("larger than expected");
        }
        let input = packed.get(at..at + len).ok_or("cut short")?;
        lzma.as_mut().ok_or(BROKEN)?.run(input, out, start, size)?;
        at += len;
    }
}

struct Input<'a> {
    bytes: &'a [u8],
    at: usize,
    range: u32,
    code: u32,
}

impl Input<'_> {
    fn normalize(&mut self) {
        if self.range < 1 << 24 {
            self.range <<= 8;
            // Running past the end reads zeros; the count is checked when the chunk is done.
            self.code = self.code << 8 | u32::from(self.bytes.get(self.at).copied().unwrap_or(0));
            self.at += 1;
        }
    }

    #[inline(always)]
    fn bit(&mut self, p: &mut u16) -> usize {
        self.normalize();
        let bound = (self.range >> 11) * u32::from(*p);
        if self.code < bound {
            self.range = bound;
            *p += (2048 - *p) >> 5;
            0
        } else {
            self.range -= bound;
            self.code -= bound;
            *p -= *p >> 5;
            1
        }
    }

    fn direct(&mut self, bits: usize) -> usize {
        (0..bits).fold(0, |n, _| {
            self.normalize();
            self.range >>= 1;
            let one = self.code >= self.range;
            if one {
                self.code -= self.range;
            }
            n << 1 | usize::from(one)
        })
    }

    fn tree(&mut self, probs: &mut [u16], bits: usize) -> usize {
        (0..bits).fold(1, |m, _| m << 1 | self.bit(&mut probs[m])) - (1 << bits)
    }

    fn reverse(&mut self, probs: &mut [u16], bits: usize) -> usize {
        let (mut m, mut n) = (1, 0);
        for i in 0..bits {
            let b = self.bit(&mut probs[m]);
            m = m << 1 | b;
            n |= b << i;
        }
        n
    }
}

const HALF: u16 = 1024;

#[derive(Clone)]
struct Lengths {
    choice: [u16; 2],
    low: [[u16; 8]; 16],
    mid: [[u16; 8]; 16],
    high: [u16; 256],
}

impl Lengths {
    const NEW: Lengths = Lengths { choice: [HALF; 2], low: [[HALF; 8]; 16], mid: [[HALF; 8]; 16], high: [HALF; 256] };

    fn read(&mut self, input: &mut Input, pos: usize) -> usize {
        if input.bit(&mut self.choice[0]) == 0 {
            return 2 + input.tree(&mut self.low[pos], 3);
        }
        if input.bit(&mut self.choice[1]) == 0 {
            return 10 + input.tree(&mut self.mid[pos], 3);
        }
        18 + input.tree(&mut self.high, 8)
    }
}

struct Lzma {
    lc: usize,
    lp: usize,
    pb: usize,
    state: usize,
    reps: [usize; 4],
    literals: Vec<[u16; 0x300]>,
    is_match: [[u16; 16]; 12],
    is_rep: [u16; 12],
    is_rep0: [u16; 12],
    is_rep1: [u16; 12],
    is_rep2: [u16; 12],
    is_long: [[u16; 16]; 12],
    slots: [[u16; 64]; 4],
    near: [u16; 128],
    align: [u16; 16],
    match_len: Lengths,
    rep_len: Lengths,
}

impl Lzma {
    fn new(props: usize) -> Result<Lzma, Fail> {
        let (lc, lp, pb) = (props % 9, props / 9 % 5, props / 45);
        if props >= 225 || lc + lp > 4 {
            return Err(BROKEN);
        }
        Ok(Lzma {
            lc,
            lp,
            pb,
            state: 0,
            reps: [0; 4],
            literals: vec![[HALF; 0x300]; 1 << (lc + lp)],
            is_match: [[HALF; 16]; 12],
            is_rep: [HALF; 12],
            is_rep0: [HALF; 12],
            is_rep1: [HALF; 12],
            is_rep2: [HALF; 12],
            is_long: [[HALF; 16]; 12],
            slots: [[HALF; 64]; 4],
            near: [HALF; 128],
            align: [HALF; 16],
            match_len: Lengths::NEW,
            rep_len: Lengths::NEW,
        })
    }

    fn reset(&mut self) {
        *self = Lzma::new((self.pb * 5 + self.lp) * 9 + self.lc).expect("the same settings as before");
    }

    fn run(&mut self, bytes: &[u8], out: &mut Vec<u8>, start: usize, size: usize) -> Result<(), Fail> {
        if bytes.len() < 5 || bytes[0] != 0 {
            return Err(BROKEN);
        }
        let code = u32::from_be_bytes(bytes[1..5].try_into().unwrap());
        let mut input = Input { bytes, at: 5, range: u32::MAX, code };
        let end = out.len() + size;
        while out.len() < end {
            let at = out.len() - start;
            let pos = at & ((1 << self.pb) - 1);
            let state = self.state;
            if input.bit(&mut self.is_match[state][pos]) == 0 {
                self.literal(&mut input, out, start)?;
                continue;
            }
            let len = if input.bit(&mut self.is_rep[state]) == 0 {
                let len = self.match_len.read(&mut input, pos);
                let distance = self.distance(&mut input, len);
                self.reps = [distance, self.reps[0], self.reps[1], self.reps[2]];
                self.state = if state < 7 { 7 } else { 10 };
                len
            } else {
                let [a, b, c, d] = self.reps;
                let mut one = false;
                if input.bit(&mut self.is_rep0[state]) == 0 {
                    one = input.bit(&mut self.is_long[state][pos]) == 0;
                } else if input.bit(&mut self.is_rep1[state]) == 0 {
                    self.reps = [b, a, c, d];
                } else if input.bit(&mut self.is_rep2[state]) == 0 {
                    self.reps = [c, a, b, d];
                } else {
                    self.reps = [d, a, b, c];
                }
                self.state = if state >= 7 { 11 } else if one { 9 } else { 8 };
                if one { 1 } else { self.rep_len.read(&mut input, pos) }
            };
            let back = self.reps[0] + 1;
            if back > at || out.len() + len > end {
                return Err(BROKEN);
            }
            let from = out.len() - back;
            if back >= len {
                out.extend_from_within(from..from + len);
            } else {
                (from..from + len).for_each(|i| out.push(out[i]));
            }
        }
        input.normalize();
        if input.at == bytes.len() && input.code == 0 { Ok(()) } else { Err(BROKEN) }
    }

    fn literal(&mut self, input: &mut Input, out: &mut Vec<u8>, start: usize) -> Result<(), Fail> {
        let at = out.len() - start;
        let before = if at == 0 { 0 } else { usize::from(out[out.len() - 1]) };
        let probs = &mut self.literals[((at & ((1 << self.lp) - 1)) << self.lc) + (before >> (8 - self.lc))];
        let mut m = 1;
        if self.state >= 7 {
            let mut same = usize::from(*(at > self.reps[0]).then(|| &out[out.len() - self.reps[0] - 1]).ok_or(BROKEN)?);
            while m < 0x100 {
                let want = same >> 7 & 1;
                same <<= 1;
                let b = input.bit(&mut probs[((1 + want) << 8) + m]);
                m = m << 1 | b;
                if b != want {
                    break;
                }
            }
        }
        while m < 0x100 {
            m = m << 1 | input.bit(&mut probs[m]);
        }
        out.push(m as u8);
        self.state = match self.state {
            0..4 => 0,
            s @ 4..10 => s - 3,
            s => s - 6,
        };
        Ok(())
    }

    fn distance(&mut self, input: &mut Input, len: usize) -> usize {
        let slot = input.tree(&mut self.slots[(len - 2).min(3)], 6);
        if slot < 4 {
            return slot;
        }
        let bits = (slot >> 1) - 1;
        let base = (2 | slot & 1) << bits;
        if slot < 14 {
            return base + input.reverse(&mut self.near[base - slot..], bits);
        }
        base + (input.direct(bits - 4) << 4) + input.reverse(&mut self.align, 4)
    }
}
