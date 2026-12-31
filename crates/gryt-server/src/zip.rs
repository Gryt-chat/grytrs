use std::io::Read;

const ENTRY_MAX: u64 = 256 * 1024 * 1024;
const TOTAL_MAX: u64 = 256 * 1024 * 1024;
const ENTRIES_MAX: u64 = 10_000;

fn b2(d: &[u8], at: usize) -> Option<usize> {
    d.get(at..at + 2).map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])))
}

fn b4(d: &[u8], at: usize) -> Option<u64> {
    d.get(at..at + 4).map(|b| u64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])))
}

fn b8(d: &[u8], at: usize) -> Option<u64> {
    d.get(at..at + 8).map(|b| u64::from_le_bytes(b.try_into().expect("eight bytes")))
}

pub(crate) fn unzip(d: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    unzip_capped(d, TOTAL_MAX, ENTRIES_MAX)
}

pub(crate) fn unzip_capped(d: &[u8], total_max: u64, entries_max: u64) -> Option<Vec<(String, Vec<u8>)>> {
    let mut e = d.len().checked_sub(22)?;
    while b4(d, e)? != 0x0605_4b50 {
        if e == 0 || d.len() - e > 65558 {
            return None;
        }
        e -= 1;
    }
    let mut count = b2(d, e + 8)? as u64;
    if count == 0 {
        return Some(Vec::new());
    }
    let mut at = b4(d, e + 16)? as usize;
    let mut z64 = e >= 20 && b4(d, e - 20) == Some(0x0706_4b50);
    if z64 {
        let ze = b4(d, e - 12)? as usize;
        z64 = b4(d, ze) == Some(0x0606_4b50);
        if z64 {
            count = b8(d, ze + 32)?;
            at = b8(d, ze + 48)? as usize;
        }
    }
    if count > entries_max {
        return None;
    }
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    let mut total: u64 = 0;
    for _ in 0..count {
        let name_len = b2(d, at + 28)?;
        let extra_len = b2(d, at + 30)?;
        let raw_name = d.get(at + 46..at + 46 + name_len)?;
        // Bit 11 says UTF-8; without it fflate reads the name a byte per character.
        let name = if b2(d, at + 8)? & 2048 != 0 { String::from_utf8_lossy(raw_name).into_owned() } else { raw_name.iter().map(|&c| char::from(c)).collect() };
        let method = b2(d, at + 10)?;
        let (mut sc, mut su, mut off) = (b4(d, at + 20)?, b4(d, at + 24)?, b4(d, at + 42)?);
        let start = at + 46 + name_len;
        let (nsc, nsu, noff) = (sc == 0xffff_ffff, su == 0xffff_ffff, off == 0xffff_ffff);
        if z64 && (nsc || nsu || noff) {
            let mut b = start;
            let end = start + extra_len;
            let mut found = false;
            while b + 4 < end {
                if b2(d, b)? == 1 {
                    let (cu, cc) = (u64::from(nsu), u64::from(nsc));
                    if nsc {
                        sc = b8(d, b + 4 + 8 * cu as usize)?;
                    }
                    if nsu {
                        su = b8(d, b + 4)?;
                    }
                    if noff {
                        off = b8(d, b + 4 + 8 * (cu + cc) as usize)?;
                    }
                    found = true;
                    break;
                }
                b += 4 + b2(d, b + 2)?;
            }
            if !found {
                return None;
            }
        }
        at = start + extra_len + b2(d, at + 32)?;
        let off = off as usize;
        let body = off + 30 + b2(d, off + 26)? + b2(d, off + 28)?;
        let packed = d.get(body..body.checked_add(sc as usize)?)?;
        // Entries can share one stored body, so the cap counts what each one unpacks to.
        total = total.checked_add(if method == 0 { sc } else { su })?;
        if total > total_max {
            return None;
        }
        let data = match method {
            0 => packed.to_vec(),
            8 => {
                if su > ENTRY_MAX {
                    return None;
                }
                let mut buf = Vec::with_capacity(su as usize);
                flate2::read::DeflateDecoder::new(packed).take(su).read_to_end(&mut buf).ok()?;
                buf
            }
            _ => return None,
        };
        match out.iter_mut().find(|(n, _)| *n == name) {
            Some(entry) => entry.1 = data,
            None => out.push((name, data)),
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_what_zipfile_writes() {
        const Z: &[u8] = &[80, 75, 3, 4, 20, 0, 0, 0, 0, 0, 0, 0, 33, 0, 172, 42, 147, 216, 2, 0, 0, 0, 2, 0, 0, 0, 5, 0, 0, 0, 97, 46, 112, 110, 103, 104, 105, 80, 75, 3, 4, 20, 0, 0, 0, 8, 0, 229, 144, 122, 93, 50, 138, 28, 118, 8, 0, 0, 0, 150, 0, 0, 0, 9, 0, 0, 0, 100, 105, 114, 47, 98, 46, 103, 105, 102, 75, 207, 76, 75, 31, 124, 8, 0, 80, 75, 3, 4, 20, 0, 0, 8, 0, 0, 0, 0, 33, 0, 131, 22, 220, 140, 1, 0, 0, 0, 1, 0, 0, 0, 9, 0, 0, 0, 98, 108, 195, 165, 46, 119, 101, 98, 112, 120, 80, 75, 1, 2, 20, 3, 20, 0, 0, 0, 0, 0, 0, 0, 33, 0, 172, 42, 147, 216, 2, 0, 0, 0, 2, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 128, 1, 0, 0, 0, 0, 97, 46, 112, 110, 103, 80, 75, 1, 2, 20, 3, 20, 0, 0, 0, 8, 0, 229, 144, 122, 93, 50, 138, 28, 118, 8, 0, 0, 0, 150, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 128, 1, 37, 0, 0, 0, 100, 105, 114, 47, 98, 46, 103, 105, 102, 80, 75, 1, 2, 20, 3, 20, 0, 0, 8, 0, 0, 0, 0, 33, 0, 131, 22, 220, 140, 1, 0, 0, 0, 1, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 128, 1, 84, 0, 0, 0, 98, 108, 195, 165, 46, 119, 101, 98, 112, 80, 75, 5, 6, 0, 0, 0, 0, 3, 0, 3, 0, 161, 0, 0, 0, 124, 0, 0, 0, 0, 0];
        let got: Vec<(String, usize)> = super::unzip(Z).unwrap().into_iter().map(|(n, d)| (n, d.len())).collect();
        assert_eq!(got, vec![("a.png".into(), 2), ("dir/b.gif".into(), 150), ("bl\u{e5}.webp".into(), 1)]);
        assert_eq!(super::unzip(b"not a zip"), None);
        assert!(super::unzip_capped(Z, 153, 3).is_some());
        assert_eq!(super::unzip_capped(Z, 152, 3), None);
        assert_eq!(super::unzip_capped(Z, 153, 2), None);
    }
}
