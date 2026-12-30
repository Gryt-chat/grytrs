use std::collections::HashMap;

use crate::channel_browser::TRACK;
use crate::shared_input::{Head, MAX_PAYLOAD, STATE, write};

pub const MAX_ICON: usize = 4 * MAX_PAYLOAD;
const MAX_KEPT: usize = 64;

// Names a site's icon in the page's state. 0 is no icon.
pub fn key_of(png: &[u8]) -> u16 {
    let hash = png.iter().fold(0x811c_9dc5u32, |h, b| (h ^ u32::from(*b)).wrapping_mul(0x0100_0193));
    ((hash >> 16) as u16 ^ hash as u16).max(1)
}

// Sent as state, which the SFU passes on already. An older app finds no JSON in it and drops it.
pub fn pieces(png: &[u8]) -> Vec<Vec<u8>> {
    let all = png.len().div_ceil(MAX_PAYLOAD);
    if png.len() > MAX_ICON {
        return vec![];
    }
    png.chunks(MAX_PAYLOAD).enumerate().map(|(i, part)| write(Head { kind: STATE, track: TRACK, to: 0, seq: u32::from(key_of(png)), x: all as u16, y: i as u16 }, part)).collect()
}

#[derive(Default)]
pub struct Icons {
    whole: HashMap<u16, Vec<u8>>,
    parts: HashMap<u16, Vec<Option<Vec<u8>>>>,
}

impl Icons {
    // Returns whether an icon is whole now. A state without pieces isn't one.
    pub fn take(&mut self, h: &Head, body: &[u8]) -> bool {
        let (key, all, i) = (h.seq as u16, usize::from(h.x), usize::from(h.y));
        if key == 0 || all == 0 || all > MAX_ICON / MAX_PAYLOAD || i >= all || self.whole.contains_key(&key) {
            return false;
        }
        if self.whole.len() + self.parts.len() >= MAX_KEPT {
            *self = Icons::default();
        }
        let parts = self.parts.entry(key).or_default();
        parts.resize(all, None);
        parts[i] = Some(body.to_vec());
        let Some(png) = parts.iter().cloned().collect::<Option<Vec<_>>>().map(|p| p.concat()) else { return false };
        self.parts.remove(&key);
        if key_of(&png) != key {
            return false;
        }
        self.whole.insert(key, png);
        true
    }

    pub fn get(&self, key: u16) -> Option<&[u8]> {
        self.whole.get(&key).map(Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared_input::parse;

    #[test]
    fn an_icon_arrives_whole_in_any_order_and_a_wrong_one_never() {
        let png: Vec<u8> = (0..2500u32).map(|i| (i * 7) as u8).collect();
        let mut icons = Icons::default();
        let sent = pieces(&png);
        let took: Vec<bool> = sent.iter().rev().map(|b| parse(b).map(|(h, body)| icons.take(&h, body)).unwrap()).collect();
        assert_eq!((took, icons.get(key_of(&png))), (vec![false, false, true], Some(&png[..])));
        let (mut head, body) = parse(&sent[0]).map(|(h, b)| (h, b.to_vec())).unwrap();
        assert!(serde_json::from_slice::<serde_json::Value>(&body).is_err(), "an older app drops it");
        head.seq += 1;
        (head.x, head.y) = (1, 0);
        assert!(!icons.take(&head, &body) && icons.get(head.seq as u16).is_none());
        assert!(!icons.take(&Head { x: 0, ..head }, b"{}") && !icons.take(&Head { x: 900, ..head }, b"x"));
        assert!(pieces(&vec![1; MAX_ICON + 1]).is_empty() && pieces(&[]).is_empty());
    }
}
