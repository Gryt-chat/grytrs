// xz's branch filters, backwards: packed code has absolute addresses in its calls, since those repeat.
pub fn arm64(code: &mut [u8]) {
    for (i, word) in code.chunks_exact_mut(4).enumerate() {
        let was = u32::from_le_bytes(word.try_into().unwrap());
        let pc = (i as u32) * 4;
        let now = if was >> 26 == 0x25 {
            0x9400_0000 | (was.wrapping_sub(pc >> 2) & 0x03ff_ffff)
        } else if was & 0x9f00_0000 == 0x9000_0000 {
            let page = (was >> 29 & 3) | (was >> 3 & 0x001f_fffc);
            if page.wrapping_add(0x0002_0000) & 0x001c_0000 != 0 {
                continue;
            }
            let page = page.wrapping_sub(pc >> 12);
            (was & 0x9000_001f) | (page & 3) << 29 | (page & 0x0003_fffc) << 3 | (0u32.wrapping_sub(page & 0x0002_0000) & 0x00e0_0000)
        } else {
            continue;
        };
        word.copy_from_slice(&now.to_le_bytes());
    }
}

pub fn x86(code: &mut [u8]) {
    let end = |b: u8| b == 0 || b == 0xff;
    let (mut i, mut last, mut mask) = (0usize, -5i64, 0u32);
    while i + 5 <= code.len() {
        if code[i] & 0xfe != 0xe8 {
            i += 1;
            continue;
        }
        let gap = i as i64 - last;
        last = i as i64;
        mask = if gap > 5 { 0 } else { (0..gap).fold(mask, |m, _| (m & 0x77) << 1) };
        let top = code[i + 4];
        if !end(top) || mask >> 1 > 4 || mask >> 1 == 3 {
            mask |= 1 | if end(top) { 0x10 } else { 0 };
            i += 1;
            continue;
        }
        let mut from = u32::from_le_bytes(code[i + 1..i + 5].try_into().unwrap());
        let to = loop {
            let to = from.wrapping_sub(i as u32 + 5);
            if mask == 0 {
                break to;
            }
            let bits = [0, 1, 2, 2, 3][(mask >> 1) as usize] * 8;
            if !end((to >> (24 - bits)) as u8) {
                break to;
            }
            from = to ^ (1u32.wrapping_shl(32 - bits).wrapping_sub(1));
        };
        let sign = if to >> 24 & 1 == 1 { 0xff00_0000 } else { 0 };
        code[i + 1..i + 5].copy_from_slice(&(to & 0x00ff_ffff | sign).to_le_bytes());
        i += 5;
        mask = 0;
    }
}
