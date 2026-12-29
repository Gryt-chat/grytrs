// Reads what the bundle scripts write: one stream, CRC32 checks, LZMA2 with or without the arm64 or x86 filter.
mod filters;
mod lzma2;

const HEADER: [u8; 12] = [0xfd, b'7', b'z', b'X', b'Z', 0, 0, 1, 0x69, 0x22, 0xde, 0x36];

pub fn is_xz(bytes: &[u8]) -> bool {
    bytes.starts_with(&HEADER[..6])
}

#[derive(Clone, Copy)]
enum Filter {
    X86,
    Arm64,
}

pub fn unpack(packed: &[u8], max: usize) -> Result<Vec<u8>, &'static str> {
    if !packed.starts_with(&HEADER) {
        return Err("not an xz file with CRC32 checks");
    }
    let (mut at, mut out) = (HEADER.len(), Vec::new());
    loop {
        let size = *packed.get(at).ok_or("cut short")? as usize * 4 + 4;
        if size == 4 {
            return Ok(out);
        }
        let header = packed.get(at..at + size).ok_or("cut short")?;
        let filter = read_header(header)?;
        at += size;
        let from = out.len();
        at += lzma2::unpack(&packed[at..], &mut out, max)?;
        match filter {
            Some(Filter::X86) => filters::x86(&mut out[from..]),
            Some(Filter::Arm64) => filters::arm64(&mut out[from..]),
            None => {}
        }
        at = at.next_multiple_of(4);
        if packed.get(at..at + 4).ok_or("cut short")? != crc32(&out[from..]).to_le_bytes() {
            return Err("the checksum is wrong");
        }
        at += 4;
    }
}

fn read_header(header: &[u8]) -> Result<Option<Filter>, &'static str> {
    let (body, sum) = header.split_at(header.len() - 4);
    if crc32(body).to_le_bytes() != sum {
        return Err("a block header is broken");
    }
    let mut at = 2;
    let mut number = || {
        let mut n = 0u64;
        for shift in (0..63).step_by(7) {
            let b = *body.get(at)?;
            at += 1;
            n |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return Some(n);
            }
        }
        None
    };
    let flags = body[1];
    for bit in [0x40, 0x80] {
        if flags & bit != 0 {
            number();
        }
    }
    let filter = match flags & 0x3f {
        0 => None,
        1 => Some(match (number(), number()) {
            (Some(4), Some(0)) => Filter::X86,
            (Some(10), Some(0)) => Filter::Arm64,
            _ => return Err("an unknown filter"),
        }),
        _ => return Err("too many filters"),
    };
    if (number(), number()) != (Some(0x21), Some(1)) {
        return Err("not LZMA2");
    }
    Ok(filter)
}

fn crc32(bytes: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut i = 0;
        while i < 256 {
            let (mut c, mut k) = (i as u32, 0);
            while k < 8 {
                c = if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
                k += 1;
            }
            table[i] = c;
            i += 1;
        }
        table
    };
    !bytes.iter().fold(!0, |c, b| TABLE[(c as u8 ^ b) as usize] ^ (c >> 8))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAX: usize = 1 << 20;
    const NOISE: usize = 1_000;

    // Text, a long run, and calls and page addresses for the filters. xz made testdata from the same bytes, and noise.xz from the end.
    fn sample() -> Vec<u8> {
        let mut out = Vec::new();
        let mut seed = 1u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed >> 8
        };
        for i in 0..700u32 {
            out.extend(format!("line {} of {}\n", i % 97, next() % 50).into_bytes());
            while out.len() % 4 != 0 {
                out.push(0);
            }
            out.extend((0x9400_0000 | (next() & 0x3ff)).wrapping_sub(i / 8 & 0x3ff).to_le_bytes());
            out.extend((0x9000_0000 | (next() & 3) << 29 | (next() & 0xf) << 5).to_le_bytes());
            out.extend([0xe8, next() as u8, next() as u8, (next() & 1) as u8, 0, 0xe9, next() as u8, 0xff, 0xff, 0xff, 0x90, 0xe8]);
            out.push(next() as u8);
        }
        out.extend([7; 40_000]);
        out.extend((0..NOISE).map(|_| next() as u8));
        out
    }

    #[test]
    fn it_unpacks_what_xz_packed() {
        let want = sample();
        let files: [(&str, &[u8]); 4] = [
            ("plain", include_bytes!("../testdata/plain.xz")),
            ("arm64", include_bytes!("../testdata/arm64.xz")),
            ("x86", include_bytes!("../testdata/x86.xz")),
            ("blocks", include_bytes!("../testdata/blocks.xz")),
        ];
        for (name, packed) in files {
            assert!(is_xz(packed) && unpack(packed, want.len()).is_ok_and(|got| got == want), "{name}");
            assert_eq!(unpack(packed, want.len() - 1), Err("larger than expected"), "{name}");
        }
        assert_eq!(unpack(include_bytes!("../testdata/noise.xz"), NOISE).as_deref(), Ok(&want[want.len() - NOISE..]), "kept as it was");
    }

    #[test]
    fn a_broken_file_is_refused_and_never_panics() {
        let packed = include_bytes!("../testdata/arm64.xz");
        for cut in (0..packed.len() - 40).step_by(97) {
            assert!(unpack(&packed[..cut], MAX).is_err(), "cut at {cut}");
        }
        for at in (0..packed.len() - 40).step_by(101).chain(0..40) {
            let mut bad = packed.to_vec();
            bad[at] ^= 0x15;
            assert!(unpack(&bad, MAX).is_err(), "changed at {at}");
        }
        assert!(unpack(b"PK\x03\x04", MAX).is_err() && !is_xz(b"PK\x03\x04"));
    }
}
