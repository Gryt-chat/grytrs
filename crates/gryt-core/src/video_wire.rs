//! The video hub's datagrams (sfu `internal/audiotransport`, limits.go and video.go): a 16-byte clear
//! header on each piece of an encoded frame, and the viewer's requests back to the SFU.

pub const VERSION: u8 = 2;
pub const HEADER: usize = 16;
pub const MAX_PIECE: usize = 1100;
pub const MAX_PIECES: usize = 4096;
/// What the SFU puts in front of everything it forwards. Zero means the SFU itself asked.
pub const SENDER_BYTES: usize = 4;

pub const CONTROL_VERSION: u8 = 3;
pub const CONTROL_KEYFRAME: u8 = 1;
pub const CONTROL_RESEND: u8 = 2;
pub const CONTROL_LAYERS: u8 = 3;
pub const CONTROL_DEMAND: u8 = 4;
pub const MAX_RESEND: usize = 32;
pub const LAYERS_ALL: u8 = 0xff;
pub const LAYERS_NONE: u8 = 0xfe;

pub const FLAG_KEYFRAME: u8 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Codec {
    H264 = 1,
    Av1 = 2,
    Vp9 = 3,
    Vp8 = 4,
    /// A share's sound: one 2.5 ms CELT frame per datagram, `frame` its sequence number, always a keyframe.
    Opus = 5,
}

impl Codec {
    pub fn from_byte(b: u8) -> Option<Codec> {
        match b {
            1 => Some(Codec::H264),
            2 => Some(Codec::Av1),
            3 => Some(Codec::Vp9),
            4 => Some(Codec::Vp8),
            5 => Some(Codec::Opus),
            _ => None,
        }
    }
}

/// A share's sound rides on its screen track with this bit set, so watching one asks for both.
pub const AUDIO_TRACK: u8 = 0x80;

/// The id a share's sound plays under in the voice engine: the hub's sender id with the top bit set,
/// clear of the engine's own voice senders.
pub fn share_audio_id(sender: u32) -> u32 {
    sender | 0x8000_0000
}

/// One frame of a share's sound as the voice engine takes a forwarded packet: the id, then its own
/// 8-byte header (version 1, flags, seq, 48 kHz timestamp) and the Opus frame.
pub fn share_audio_for_engine(sender: u32, seq: u16, opus: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(12 + opus.len());
    b.extend_from_slice(&share_audio_id(sender).to_be_bytes());
    b.extend_from_slice(&[1, 0]);
    b.extend_from_slice(&seq.to_be_bytes());
    b.extend_from_slice(&(seq as u32 * 120).to_be_bytes());
    b.extend_from_slice(opus);
    b
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub keyframe: bool,
    pub track: u8,
    pub codec: u8,
    pub frame: u16,
    pub piece: u16,
    pub pieces: u16,
    pub layer: u8,
    /// 90 kHz, as RTP has it.
    pub timestamp: u32,
}

impl Header {
    /// The same checks the SFU makes, so a piece it would drop is dropped here too.
    pub fn parse(b: &[u8]) -> Option<Header> {
        if b.len() <= HEADER || b.len() > HEADER + MAX_PIECE || b[0] != VERSION {
            return None;
        }
        let h = Header {
            keyframe: b[1] & FLAG_KEYFRAME != 0,
            track: b[2],
            codec: b[3],
            frame: u16::from_be_bytes([b[4], b[5]]),
            piece: u16::from_be_bytes([b[6], b[7]]),
            pieces: u16::from_be_bytes([b[8], b[9]]),
            layer: b[10],
            timestamp: u32::from_be_bytes([b[12], b[13], b[14], b[15]]),
        };
        (h.pieces > 0 && h.pieces as usize <= MAX_PIECES && h.piece < h.pieces).then_some(h)
    }

    pub fn write(&self, out: &mut [u8]) {
        out[0] = VERSION;
        out[1] = if self.keyframe { FLAG_KEYFRAME } else { 0 };
        out[2] = self.track;
        out[3] = self.codec;
        out[4..6].copy_from_slice(&self.frame.to_be_bytes());
        out[6..8].copy_from_slice(&self.piece.to_be_bytes());
        out[8..10].copy_from_slice(&self.pieces.to_be_bytes());
        out[10] = self.layer;
        out[11] = 0;
        out[12..16].copy_from_slice(&self.timestamp.to_be_bytes());
    }
}

/// One encoded frame cut into pieces, each with its header. None for an empty frame or one past MAX_PIECES pieces.
pub fn split(head: Header, data: &[u8]) -> Option<Vec<Vec<u8>>> {
    let count = data.len().div_ceil(MAX_PIECE);
    if count == 0 || count > MAX_PIECES {
        return None;
    }
    let pieces = data
        .chunks(MAX_PIECE)
        .enumerate()
        .map(|(i, chunk)| {
            let mut b = vec![0; HEADER + chunk.len()];
            Header { piece: i as u16, pieces: count as u16, ..head }.write(&mut b);
            b[HEADER..].copy_from_slice(chunk);
            b
        })
        .collect();
    Some(pieces)
}

fn control(kind: u8, sender: u32, track: u8, count: u8) -> Vec<u8> {
    let mut b = vec![0; HEADER];
    b[..4].copy_from_slice(&[CONTROL_VERSION, kind, track, count]);
    b[4..8].copy_from_slice(&sender.to_be_bytes());
    b
}

pub fn keyframe_request(sender: u32, track: u8) -> Vec<u8> {
    control(CONTROL_KEYFRAME, sender, track, 0)
}

/// Up to 32 (frame, piece) pairs; the rest are left off.
pub fn resend_request(sender: u32, track: u8, pieces: &[(u16, u16)]) -> Vec<u8> {
    let pieces = &pieces[..pieces.len().min(MAX_RESEND)];
    let mut b = control(CONTROL_RESEND, sender, track, pieces.len() as u8);
    for (frame, piece) in pieces {
        b.extend_from_slice(&frame.to_be_bytes());
        b.extend_from_slice(&piece.to_be_bytes());
    }
    b
}

pub fn layers_request(sender: u32, track: u8, top: u8) -> Vec<u8> {
    let mut b = control(CONTROL_LAYERS, sender, track, 0);
    b[8] = top;
    b
}

/// What a viewer draws and how the stream reaches it (SFU.md, "Video control datagrams"). From the SFU,
/// the largest over the viewers that draw it, with the worst loss and delay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Demand {
    /// All three 0: not drawn. `0xffff`: no limit.
    pub width: u16,
    pub height: u16,
    pub fps: u16,
    /// Share of pieces asked for again, out of 255.
    pub loss: u8,
    /// Queueing delay in 4 ms steps.
    pub delay: u8,
}

pub fn demand_request(sender: u32, track: u8, d: &Demand) -> Vec<u8> {
    let mut b = control(CONTROL_DEMAND, sender, track, 0);
    b[8..10].copy_from_slice(&d.width.to_be_bytes());
    b[10..12].copy_from_slice(&d.height.to_be_bytes());
    b[12..14].copy_from_slice(&d.fps.to_be_bytes());
    b[14..16].copy_from_slice(&[d.loss, d.delay]);
    b
}

/// The SFU's sum of our viewers' demands: (track, how many draw it, the sum) when it is one.
pub fn demanded(forwarded: &[u8]) -> Option<(u8, u8, Demand)> {
    let b = forwarded.get(SENDER_BYTES..)?;
    if forwarded[..SENDER_BYTES] != [0; 4] || b.len() != HEADER || b[0] != CONTROL_VERSION || b[1] != CONTROL_DEMAND {
        return None;
    }
    let u = |at: usize| u16::from_be_bytes([b[at], b[at + 1]]);
    Some((b[2], b[3], Demand { width: u(8), height: u(10), fps: u(12), loss: b[14], delay: b[15] }))
}

/// A keyframe request the SFU passed on to us as a sender: (track) when it is one.
pub fn asked_for_keyframe(forwarded: &[u8]) -> Option<u8> {
    let b = forwarded.get(SENDER_BYTES..)?;
    (forwarded[..SENDER_BYTES] == [0; 4] && b.len() == HEADER && b[0] == CONTROL_VERSION && b[1] == CONTROL_KEYFRAME)
        .then_some(b[2])
}

/// Whether frame a comes after b, across the u16 wrap.
pub fn after(a: u16, b: u16) -> bool {
    (a.wrapping_sub(b) as i16) > 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head() -> Header {
        Header { keyframe: true, track: 1, codec: Codec::H264 as u8, frame: 7, piece: 0, pieces: 1, layer: 0, timestamp: 90_000 }
    }

    #[test]
    fn share_audio_reaches_the_engine_as_a_forwarded_voice_packet() {
        let b = share_audio_for_engine(7, 3, &[0xaa, 0xbb]);
        assert_eq!(b, [0x80, 0, 0, 7, 1, 0, 0, 3, 0, 0, 1, 104, 0xaa, 0xbb]);
        assert_eq!(Codec::from_byte(5), Some(Codec::Opus));
        assert_eq!(1 | AUDIO_TRACK, 0x81);
    }

    /// Byte for byte what the SFU's video_test.go builds with videoPacket(2, 5, 3).
    #[test]
    fn a_piece_is_laid_out_as_the_sfu_reads_it() {
        let mut b = vec![0; HEADER + 3];
        Header { piece: 2, pieces: 5, ..head() }.write(&mut b);
        assert_eq!(&b[..HEADER], &[2, 1, 1, 1, 0, 7, 0, 2, 0, 5, 0, 0, 0, 1, 0x5f, 0x90]);
        assert_eq!(Header::parse(&b), Some(Header { piece: 2, pieces: 5, ..head() }));
    }

    #[test]
    fn parse_drops_what_the_sfu_drops() {
        let ok = split(head(), &[1; 10]).unwrap().remove(0);
        assert!(Header::parse(&ok).is_some());
        assert!(Header::parse(&ok[..HEADER]).is_none(), "no payload");
        let mut long = ok.clone();
        long.resize(HEADER + MAX_PIECE + 1, 0);
        assert!(Header::parse(&long).is_none(), "too long");
        let mut past = ok.clone();
        past[6..8].copy_from_slice(&1u16.to_be_bytes());
        assert!(Header::parse(&past).is_none(), "piece past the count");
        let mut none = ok.clone();
        none[8..10].copy_from_slice(&0u16.to_be_bytes());
        assert!(Header::parse(&none).is_none(), "no pieces");
        let mut audio = ok;
        audio[0] = 1;
        assert!(Header::parse(&audio).is_none(), "an audio packet");
    }

    #[test]
    fn split_cuts_at_1100_and_numbers_the_pieces() {
        let data: Vec<u8> = (0..2500u32).map(|i| i as u8).collect();
        let pieces = split(head(), &data).unwrap();
        assert_eq!(pieces.iter().map(Vec::len).collect::<Vec<_>>(), vec![HEADER + 1100, HEADER + 1100, HEADER + 300]);
        let joined: Vec<u8> = pieces.iter().flat_map(|p| p[HEADER..].to_vec()).collect();
        assert_eq!(joined, data);
        let last = Header::parse(&pieces[2]).unwrap();
        assert_eq!((last.piece, last.pieces), (2, 3));
        assert!(split(head(), &[]).is_none());
        assert!(split(head(), &vec![0; MAX_PIECE * MAX_PIECES]).is_some());
        assert!(split(head(), &vec![0; MAX_PIECE * MAX_PIECES + 1]).is_none());
    }

    /// The same bytes as keyframeRequest, resendRequest and layersRequest in the SFU's control_test.go.
    #[test]
    fn requests_match_the_sfu() {
        assert_eq!(keyframe_request(5, 1), vec![3, 1, 1, 0, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 0]);
        let r = resend_request(5, 1, &[(7, 1), (8, 0)]);
        assert_eq!(&r[..4], &[3, 2, 1, 2]);
        assert_eq!(&r[HEADER..], &[0, 7, 0, 1, 0, 8, 0, 0]);
        assert_eq!(resend_request(5, 1, &[(0, 0); 40]).len(), HEADER + 4 * MAX_RESEND);
        assert_eq!(layers_request(5, 1, LAYERS_NONE)[..9], [3, 3, 1, 0, 0, 0, 0, 5, 0xfe]);
    }

    /// The bytes gryt-sfu's video tests send and get back, and demandRequest in @gryt/voice makes.
    #[test]
    fn demands_match_the_sfu() {
        let d = Demand { width: 1280, height: 720, fps: 30, loss: 10, delay: 3 };
        assert_eq!(demand_request(5, 1, &d), vec![3, 4, 1, 0, 0, 0, 0, 5, 5, 0, 2, 208, 0, 30, 10, 3]);
        let sum = [0, 0, 0, 0, 3, 4, 1, 2, 0, 0, 0, 0, 5, 0, 4, 56, 0, 60, 40, 3];
        assert_eq!(demanded(&sum), Some((1, 2, Demand { width: 1280, height: 1080, fps: 60, loss: 40, delay: 3 })));
        assert_eq!(demanded(&sum[..19]), None);
        let mut keyframe = vec![0; SENDER_BYTES];
        keyframe.extend(keyframe_request(5, 1));
        assert_eq!(demanded(&keyframe), None);
    }

    #[test]
    fn a_keyframe_request_from_the_sfu_is_recognised() {
        let mut from_sfu = vec![0; SENDER_BYTES];
        from_sfu.extend(keyframe_request(5, 2));
        assert_eq!(asked_for_keyframe(&from_sfu), Some(2));
        from_sfu[3] = 9;
        assert_eq!(asked_for_keyframe(&from_sfu), None, "from another member");
    }

    #[test]
    fn frame_order_survives_the_wrap() {
        assert!(after(1, 0));
        assert!(after(0, 65535));
        assert!(!after(65535, 0));
        assert!(!after(4, 4));
    }
}
