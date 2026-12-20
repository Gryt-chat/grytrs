// Formats a player may hand to the OS decoder, judged by their first bytes rather than by name or MIME type.
pub fn allowed(head: &[u8]) -> bool {
    let at = |i: usize, s: &[u8]| head.get(i..i + s.len()) == Some(s);
    let iso = [b"ftyp", b"moov", b"mdat", b"wide", b"free"].iter().any(|b| at(4, *b));
    let mpeg_audio = head.len() >= 2 && head[0] == 0xff && head[1] & 0xe0 == 0xe0;
    iso || mpeg_audio
        || at(0, b"ID3")
        || (at(0, b"RIFF") && at(8, b"WAVE"))
        || at(0, b"OggS")
        || at(0, b"fLaC")
        || at(0, &[0x1a, 0x45, 0xdf, 0xa3])
}

#[cfg(test)]
mod tests {
    use super::allowed;

    #[test]
    fn known_formats_pass() {
        assert!(allowed(b"\0\0\0\x20ftypisom\0\0\x02\0"));
        assert!(allowed(b"\0\0\0\x14ftypqt  "));
        assert!(allowed(b"\0\0\x01\x2cmoov"));
        assert!(allowed(b"ID3\x04\0\0\0\0"));
        assert!(allowed(&[0xff, 0xfb, 0x90, 0x64]));
        assert!(allowed(&[0xff, 0xf1, 0x50, 0x80]));
        assert!(allowed(b"RIFF\x24\0\0\0WAVEfmt "));
        assert!(allowed(b"OggS\0\x02"));
        assert!(allowed(b"fLaC\0\0\0\x22"));
        assert!(allowed(&[0x1a, 0x45, 0xdf, 0xa3, 0x9f, 0x42]));
    }

    #[test]
    fn everything_else_is_refused() {
        assert!(!allowed(b""));
        assert!(!allowed(b"RIFF\x24\0\0\0AVI LIST"));
        assert!(!allowed(&[0x30, 0x26, 0xb2, 0x75, 0x8e, 0x66, 0xcf, 0x11]));
        assert!(!allowed(&[0, 0, 1, 0xba, 0x44]));
        assert!(!allowed(b"<html><body>"));
        assert!(!allowed(b"\x89PNG\r\n\x1a\n"));
        assert!(!allowed(b"\0\0\0\x20ftz"));
    }
}
