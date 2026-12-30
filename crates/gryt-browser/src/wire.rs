pub const HEADER: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Message<'a> {
    pub object: u32,
    pub opcode: u16,
    pub body: &'a [u8],
}

fn word(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_ne_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

pub fn split(b: &[u8]) -> Result<Option<(Message<'_>, usize)>, String> {
    let (Some(object), Some(second)) = (word(b, 0), word(b, 4)) else { return Ok(None) };
    let size = (second >> 16) as usize;
    if size < HEADER || !size.is_multiple_of(4) {
        return Err(format!("a message of {size} bytes"));
    }
    Ok((b.len() >= size).then(|| (Message { object, opcode: second as u16, body: &b[HEADER..size] }, size)))
}

pub struct Args<'a>(pub &'a [u8]);

impl<'a> Args<'a> {
    pub fn u32(&mut self) -> Result<u32, String> {
        let v = word(self.0, 0).ok_or("a request cut short")?;
        self.0 = &self.0[4..];
        Ok(v)
    }

    pub fn i32(&mut self) -> Result<i32, String> {
        self.u32().map(|v| v as i32)
    }

    pub fn fixed(&mut self) -> Result<f64, String> {
        self.i32().map(|v| f64::from(v) / 256.0)
    }

    pub fn string(&mut self) -> Result<String, String> {
        let len = self.u32()? as usize;
        let padded = len.checked_next_multiple_of(4).ok_or("a string too long")?;
        let b = self.0.get(..padded).ok_or("a string cut short")?;
        self.0 = &self.0[padded..];
        Ok(String::from_utf8_lossy(&b[..len.saturating_sub(1)]).into_owned())
    }
}

pub struct Event<'a> {
    out: &'a mut Vec<u8>,
    start: usize,
}

pub fn event(out: &mut Vec<u8>, object: u32, opcode: u16) -> Event<'_> {
    let start = out.len();
    out.extend_from_slice(&object.to_ne_bytes());
    out.extend_from_slice(&u32::from(opcode).to_ne_bytes());
    Event { out, start }
}

impl Event<'_> {
    pub fn u32(self, v: u32) -> Self {
        self.out.extend_from_slice(&v.to_ne_bytes());
        self
    }

    pub fn i32(self, v: i32) -> Self {
        self.u32(v as u32)
    }

    pub fn string(self, s: &str) -> Self {
        let e = self.u32(s.len() as u32 + 1);
        e.out.extend_from_slice(s.as_bytes());
        e.out.resize(e.out.len() + 4 - s.len() % 4, 0);
        e
    }

    pub fn words(self, list: &[u32]) -> Self {
        list.iter().fold(self.u32(list.len() as u32 * 4), |e, v| e.u32(*v))
    }
}

impl Drop for Event<'_> {
    fn drop(&mut self) {
        let opcode = word(self.out, self.start + 4).unwrap_or(0) & 0xffff;
        let size = (self.out.len() - self.start) as u32;
        self.out[self.start + 4..self.start + 8].copy_from_slice(&(size << 16 | opcode).to_ne_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_event_reads_back() {
        let mut out = Vec::new();
        event(&mut out, 7, 3).u32(9).string("wl_shm").i32(-2).words(&[1, 2]);
        let (m, size) = split(&out).unwrap().unwrap();
        assert_eq!((m.object, m.opcode, size), (7, 3, out.len()));
        let mut a = Args(m.body);
        assert_eq!((a.u32().unwrap(), a.string().unwrap(), a.i32().unwrap()), (9, "wl_shm".to_string(), -2));
        assert_eq!((a.u32().unwrap(), a.u32().unwrap(), a.u32().unwrap()), (8, 1, 2));
        assert!(a.u32().is_err());
    }

    #[test]
    fn strings_are_padded_past_their_nul() {
        for (s, body) in [("abc", 8), ("abcd", 12), ("", 8)] {
            let mut out = Vec::new();
            event(&mut out, 1, 0).string(s);
            assert_eq!(out.len(), HEADER + body, "{s}");
            assert_eq!(Args(&out[HEADER..]).string().unwrap(), s);
        }
    }

    #[test]
    fn half_a_message_waits_and_a_broken_one_is_refused() {
        let mut out = Vec::new();
        event(&mut out, 1, 0).u32(5);
        assert_eq!(split(&out[..6]), Ok(None));
        assert_eq!(split(&out[..10]), Ok(None));
        assert!(split(&[1, 0, 0, 0, 0, 0, 4, 0]).is_err());
        assert!(Args(&[255, 255, 255, 255]).string().is_err());
    }
}
