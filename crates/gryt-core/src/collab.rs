// Offsets count chars, not bytes, so every app agrees on them whatever the encoding.

use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Retain(usize),
    Insert(String),
    Delete(usize),
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Op {
    pub parts: Vec<Part>,
    pub base: usize,
    pub target: usize,
}

fn chars(s: &str) -> usize {
    s.chars().count()
}

impl Op {
    pub fn retain(&mut self, n: usize) -> &mut Self {
        if n == 0 {
            return self;
        }
        self.base += n;
        self.target += n;
        match self.parts.last_mut() {
            Some(Part::Retain(m)) => *m += n,
            _ => self.parts.push(Part::Retain(n)),
        }
        self
    }

    // An insert always sits before a delete at the same spot, so equal edits come out equal.
    pub fn insert(&mut self, s: &str) -> &mut Self {
        if s.is_empty() {
            return self;
        }
        self.target += chars(s);
        let n = self.parts.len();
        match self.parts.as_mut_slice() {
            [.., Part::Insert(t)] => t.push_str(s),
            [.., Part::Insert(t), Part::Delete(_)] => t.push_str(s),
            [.., Part::Delete(_)] => self.parts.insert(n - 1, Part::Insert(s.to_string())),
            _ => self.parts.push(Part::Insert(s.to_string())),
        }
        self
    }

    pub fn delete(&mut self, n: usize) -> &mut Self {
        if n == 0 {
            return self;
        }
        self.base += n;
        match self.parts.last_mut() {
            Some(Part::Delete(m)) => *m += n,
            _ => self.parts.push(Part::Delete(n)),
        }
        self
    }

    pub fn is_noop(&self) -> bool {
        self.parts.iter().all(|p| matches!(p, Part::Retain(_)))
    }

    pub fn inserts_only(&self) -> bool {
        self.parts.iter().all(|p| !matches!(p, Part::Delete(_)))
    }

    pub fn deletes_only(&self) -> bool {
        self.parts.iter().all(|p| !matches!(p, Part::Insert(_)))
    }

    // The one splice that turns `old` into `new`.
    pub fn diff(old: &str, new: &str) -> Op {
        let (a, b): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
        let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
        let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(x, y)| x == y).count();
        let mut op = Op::default();
        op.retain(head).delete(a.len() - head - tail).insert(&b[head..b.len() - tail].iter().collect::<String>()).retain(tail);
        op
    }

    pub fn apply(&self, doc: &str) -> Option<String> {
        if chars(doc) != self.base {
            return None;
        }
        let mut it = doc.chars();
        let mut out = String::with_capacity(doc.len());
        for p in &self.parts {
            match p {
                Part::Retain(n) => out.extend(it.by_ref().take(*n)),
                Part::Insert(s) => out.push_str(s),
                Part::Delete(n) => {
                    it.by_ref().take(*n).for_each(drop);
                }
            }
        }
        Some(out)
    }

    // What undoes this op, given the text it was applied to.
    pub fn invert(&self, doc: &str) -> Op {
        let mut it = doc.chars();
        let mut out = Op::default();
        for p in &self.parts {
            match p {
                Part::Retain(n) => {
                    out.retain(*n);
                    it.by_ref().take(*n).for_each(drop);
                }
                Part::Insert(s) => {
                    out.delete(chars(s));
                }
                Part::Delete(n) => {
                    out.insert(&it.by_ref().take(*n).collect::<String>());
                }
            }
        }
        out
    }

    // `self` then `next`, as one op.
    pub fn compose(&self, next: &Op) -> Option<Op> {
        if self.target != next.base {
            return None;
        }
        let mut out = Op::default();
        let (mut xs, mut ys) = (self.parts.iter().cloned(), next.parts.iter().cloned());
        let (mut a, mut b) = (xs.next(), ys.next());
        loop {
            match (a.take(), b.take()) {
                (None, None) => return Some(out),
                (Some(Part::Delete(n)), y) => {
                    out.delete(n);
                    (a, b) = (xs.next(), y);
                }
                (x, Some(Part::Insert(s))) => {
                    out.insert(&s);
                    (a, b) = (x, ys.next());
                }
                (None, _) | (_, None) => return None,
                (Some(Part::Retain(n)), Some(Part::Retain(m))) => {
                    out.retain(n.min(m));
                    (a, b) = rest(n, m, Part::Retain, Part::Retain, &mut xs, &mut ys);
                }
                (Some(Part::Insert(s)), Some(Part::Delete(m))) => {
                    let n = chars(&s);
                    (a, b) = match n.cmp(&m) {
                        std::cmp::Ordering::Greater => (Some(Part::Insert(s.chars().skip(m).collect())), ys.next()),
                        std::cmp::Ordering::Equal => (xs.next(), ys.next()),
                        std::cmp::Ordering::Less => (xs.next(), Some(Part::Delete(m - n))),
                    };
                }
                (Some(Part::Insert(s)), Some(Part::Retain(m))) => {
                    let n = chars(&s);
                    if n > m {
                        out.insert(&s.chars().take(m).collect::<String>());
                        (a, b) = (Some(Part::Insert(s.chars().skip(m).collect())), ys.next());
                    } else {
                        out.insert(&s);
                        (a, b) = (xs.next(), if n == m { ys.next() } else { Some(Part::Retain(m - n)) });
                    }
                }
                (Some(Part::Retain(n)), Some(Part::Delete(m))) => {
                    out.delete(n.min(m));
                    (a, b) = rest(n, m, Part::Retain, Part::Delete, &mut xs, &mut ys);
                }
            }
        }
    }

    // Returns (self', other'): self' applies after other, other' after self. On a tie, self's insert goes first.
    pub fn transform(&self, other: &Op) -> Option<(Op, Op)> {
        if self.base != other.base {
            return None;
        }
        let (mut x, mut y) = (Op::default(), Op::default());
        let (mut xs, mut ys) = (self.parts.iter().cloned(), other.parts.iter().cloned());
        let (mut a, mut b) = (xs.next(), ys.next());
        loop {
            match (a.take(), b.take()) {
                (None, None) => return Some((x, y)),
                (Some(Part::Insert(s)), q) => {
                    x.insert(&s);
                    y.retain(chars(&s));
                    (a, b) = (xs.next(), q);
                }
                (p, Some(Part::Insert(s))) => {
                    x.retain(chars(&s));
                    y.insert(&s);
                    (a, b) = (p, ys.next());
                }
                (None, _) | (_, None) => return None,
                (Some(Part::Retain(n)), Some(Part::Retain(m))) => {
                    x.retain(n.min(m));
                    y.retain(n.min(m));
                    (a, b) = rest(n, m, Part::Retain, Part::Retain, &mut xs, &mut ys);
                }
                (Some(Part::Delete(n)), Some(Part::Delete(m))) => {
                    (a, b) = rest(n, m, Part::Delete, Part::Delete, &mut xs, &mut ys);
                }
                (Some(Part::Delete(n)), Some(Part::Retain(m))) => {
                    x.delete(n.min(m));
                    (a, b) = rest(n, m, Part::Delete, Part::Retain, &mut xs, &mut ys);
                }
                (Some(Part::Retain(n)), Some(Part::Delete(m))) => {
                    y.delete(n.min(m));
                    (a, b) = rest(n, m, Part::Retain, Part::Delete, &mut xs, &mut ys);
                }
            }
        }
    }

    // Where a caret at `index` ends up after this op. A caret at an insert moves past it.
    pub fn move_index(&self, index: usize) -> usize {
        self.shift_index(index, false)
    }

    // Your own caret stays in front of text somebody else typed right at it, so two people typing at one spot don't interleave.
    pub fn move_caret(&self, index: usize) -> usize {
        self.shift_index(index, true)
    }

    fn shift_index(&self, index: usize, sticky: bool) -> usize {
        let (mut left, mut at) = (index as isize, index);
        for p in &self.parts {
            if sticky && left <= 0 && matches!(p, Part::Insert(_)) {
                break;
            }
            match p {
                Part::Retain(n) => left -= *n as isize,
                Part::Insert(s) => at += chars(s),
                Part::Delete(n) => {
                    at -= (*n).min(left.max(0) as usize);
                    left -= *n as isize;
                }
            }
            if left < 0 {
                break;
            }
        }
        at
    }

    // Retains as positive numbers, deletes as negative ones, inserts as strings.
    pub fn to_json(&self) -> Value {
        json!(self.parts.iter().map(|p| match p {
            Part::Retain(n) => json!(n),
            Part::Insert(s) => json!(s),
            Part::Delete(n) => json!(-(*n as i64)),
        }).collect::<Vec<_>>())
    }

    pub fn from_json(v: &Value) -> Option<Op> {
        let mut op = Op::default();
        for p in v.as_array()? {
            match p {
                Value::String(s) => op.insert(s),
                Value::Number(_) => match p.as_i64()? {
                    n if n > 0 => op.retain(n as usize),
                    n if n < 0 => op.delete(n.unsigned_abs() as usize),
                    _ => return None,
                },
                _ => return None,
            };
        }
        Some(op)
    }
}

// Every changed run of lines on its own, so edits far apart don't replace what's between them.
fn by_lines(old: &str, new: &str) -> Op {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.split_inclusive('\n').collect(), new.split_inclusive('\n').collect());
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (x, y) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    if x.len() * y.len() > 4_000_000 {
        return Op::diff(old, new);
    }
    let wide = y.len() + 1;
    let mut same = vec![0u32; (x.len() + 1) * wide];
    for i in (0..x.len()).rev() {
        for j in (0..y.len()).rev() {
            same[i * wide + j] = if x[i] == y[j] { same[(i + 1) * wide + j + 1] + 1 } else { same[(i + 1) * wide + j].max(same[i * wide + j + 1]) };
        }
    }
    let mut op = Op::default();
    op.retain(chars(&a[..head].concat()));
    let (mut i, mut j) = (0, 0);
    while i < x.len() || j < y.len() {
        let (from, to) = (i, j);
        while (i < x.len() || j < y.len()) && !(i < x.len() && j < y.len() && x[i] == y[j]) {
            if j == y.len() || (i < x.len() && same[(i + 1) * wide + j] >= same[i * wide + j + 1]) { i += 1 } else { j += 1 }
        }
        for p in Op::diff(&x[from..i].concat(), &y[to..j].concat()).parts {
            match p {
                Part::Retain(n) => op.retain(n),
                Part::Insert(s) => op.insert(&s),
                Part::Delete(n) => op.delete(n),
            };
        }
        while i < x.len() && j < y.len() && x[i] == y[j] {
            op.retain(chars(x[i]));
            (i, j) = (i + 1, j + 1);
        }
    }
    op.retain(chars(&a[a.len() - tail..].concat()));
    op
}

// What turns `theirs` into both people's work, when each started from `base`.
pub fn merge(base: &str, mine: &str, theirs: &str) -> Option<Op> {
    let (a, b) = (by_lines(base, mine), by_lines(base, theirs));
    let ways = [a.transform(&b)?.0, b.transform(&a)?.1];
    // At one spot either text can go first. A line and half a line have only one order that keeps both whole.
    let whole = |op: &Op| op.apply(theirs).map_or(0, |out| out.lines().filter(|l| mine.lines().chain(theirs.lines()).any(|m| m == *l)).count());
    ways.into_iter().rev().max_by_key(whole)
}

fn rest(n: usize, m: usize, left: fn(usize) -> Part, right: fn(usize) -> Part, xs: &mut impl Iterator<Item = Part>, ys: &mut impl Iterator<Item = Part>) -> (Option<Part>, Option<Part>) {
    match n.cmp(&m) {
        std::cmp::Ordering::Greater => (Some(left(n - m)), ys.next()),
        std::cmp::Ordering::Equal => (xs.next(), ys.next()),
        std::cmp::Ordering::Less => (xs.next(), Some(right(m - n))),
    }
}

// Typing that lands within this long of the last edit undoes together with it.
const GROUP_MS: u64 = 1_000;
const UNDO_MAX: usize = 200;

// One editor's side: the text as they see it, what the server hasn't confirmed yet, and their own undo.
#[derive(Debug, Default)]
pub struct Session {
    pub rev: u64,
    pub doc: String,
    pending: Option<Op>,
    buffer: Option<Op>,
    undo: Vec<Op>,
    redo: Vec<Op>,
    last: Option<(u64, bool)>,
}

impl Session {
    pub fn new(rev: u64, doc: String) -> Self {
        Session { rev, doc, ..Default::default() }
    }

    pub fn synced(&self) -> bool {
        self.pending.is_none()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    // The editor changed its text to `new`. Returns the op to send now, if nothing is already on its way.
    pub fn edit(&mut self, new: &str, now_ms: u64) -> Option<Op> {
        let op = Op::diff(&self.doc, new);
        if op.is_noop() {
            return None;
        }
        let back = op.invert(&self.doc);
        let typing = op.inserts_only();
        let group = matches!(self.last, Some((at, kind)) if now_ms.saturating_sub(at) < GROUP_MS && kind == typing && (typing || op.deletes_only()));
        match self.undo.last().filter(|_| group).and_then(|top| back.compose(top)) {
            Some(both) => *self.undo.last_mut().expect("checked") = both,
            None => self.undo.push(back),
        }
        if self.undo.len() > UNDO_MAX {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.last = Some((now_ms, typing));
        self.doc = new.to_string();
        self.queue(op)
    }

    pub fn undo(&mut self) -> Option<Op> {
        self.step(true)
    }

    pub fn redo(&mut self) -> Option<Op> {
        self.step(false)
    }

    // Returns the op to send. The new text is in `doc`.
    fn step(&mut self, back: bool) -> Option<Op> {
        loop {
            let op = if back { self.undo.pop()? } else { self.redo.pop()? };
            if op.is_noop() {
                continue;
            }
            let other = op.invert(&self.doc);
            self.doc = op.apply(&self.doc)?;
            if back { self.redo.push(other) } else { self.undo.push(other) }
            self.last = None;
            return self.queue(op).or(Some(Op::default()));
        }
    }

    fn queue(&mut self, op: Op) -> Option<Op> {
        if self.pending.is_none() {
            self.pending = Some(op.clone());
            return Some(op);
        }
        self.buffer = Some(match self.buffer.take() {
            Some(b) => b.compose(&op)?,
            None => op,
        });
        None
    }

    // The server took our op. Returns the next one to send, if edits piled up meanwhile.
    pub fn ack(&mut self, rev: u64) -> Option<Op> {
        self.rev = rev;
        self.pending = self.buffer.take();
        self.pending.clone()
    }

    // Somebody else's op. Returns it as it applies to our text, which is already updated, or None if we're out of step.
    pub fn remote(&mut self, op: &Op, rev: u64) -> Option<Op> {
        let mut op = op.clone();
        if let Some(p) = &self.pending {
            let (p2, o2) = p.transform(&op)?;
            self.pending = Some(p2);
            op = o2;
        }
        if let Some(b) = &self.buffer {
            let (b2, o2) = b.transform(&op)?;
            self.buffer = Some(b2);
            op = o2;
        }
        self.undo = shift(&self.undo, &op)?;
        self.redo = shift(&self.redo, &op)?;
        self.doc = op.apply(&self.doc)?;
        self.rev = rev;
        Some(op)
    }

    // A caret the server reported, moved past our own edits it hasn't seen.
    pub fn from_server(&self, index: usize) -> usize {
        let i = self.pending.as_ref().map_or(index, |p| p.move_index(index));
        self.buffer.as_ref().map_or(i, |b| b.move_index(i))
    }
}

// Each step applies to the text after the ones above it are undone, so `op` is moved down the stack as it goes.
fn shift(stack: &[Op], op: &Op) -> Option<Vec<Op>> {
    let mut op = op.clone();
    let mut out = Vec::with_capacity(stack.len());
    for s in stack.iter().rev() {
        let (s2, o2) = s.transform(&op)?;
        if !s2.is_noop() {
            out.push(s2);
        }
        op = o2;
    }
    out.reverse();
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn op(old: &str, new: &str) -> Op {
        Op::diff(old, new)
    }

    #[test]
    fn two_people_who_edited_apart_keep_each_others_changes() {
        let both = |base: &str, mine: &str, theirs: &str| merge(base, mine, theirs).unwrap().apply(theirs).unwrap();
        let base = "# Rules\none\ntwo\nthree\nend";
        assert_eq!(both(base, "# My rules\none\ntwo\nthree\nthe end", "# Rules\none\n2\nthree\nmore\nend"), "# My rules\none\n2\nthree\nmore\nthe end");
        assert_eq!(both("a\nend", "a\nmore\nend", "a\nthe end"), "a\nmore\nthe end");
        assert_eq!(both(base, base, "gone"), "gone");
        assert_eq!(both(base, "# Rules\none\nthree\nend", base), "# Rules\none\nthree\nend");
        assert_eq!(both("", "\u{e6}\n", "b\n"), "\u{e6}\nb\n");
        assert_eq!(both("say hello there", "say hello there you", "please say hello there"), "please say hello there you");
    }

    #[test]
    fn diff_apply_and_invert_round_trip() {
        let o = op("hello world", "hello brave world");
        assert_eq!(o.apply("hello world").as_deref(), Some("hello brave world"));
        assert_eq!(o.invert("hello world").apply("hello brave world").as_deref(), Some("hello world"));
        let o = op("bl\u{e5}b\u{e6}r", "bl\u{e6}r");
        assert_eq!(o.apply("bl\u{e5}b\u{e6}r").as_deref(), Some("bl\u{e6}r"));
        assert_eq!(Op::from_json(&o.to_json()), Some(o));
    }

    #[test]
    fn compose_matches_applying_both() {
        let (a, b) = (op("abc", "aXbc"), op("aXbc", "aXc"));
        assert_eq!(a.compose(&b).unwrap().apply("abc").as_deref(), Some("aXc"));
    }

    #[test]
    fn transform_converges_both_ways() {
        let doc = "the quick fox";
        let cases = [("the very quick fox", "the quick brown fox"), ("he quick fox", "the quick"), ("the slow fox", "the quick dog"), ("X the quick fox", "Y the quick fox")];
        for (l, r) in cases {
            let (a, b) = (op(doc, l), op(doc, r));
            let (a2, b2) = a.transform(&b).unwrap();
            let one = b2.apply(&a.apply(doc).unwrap()).unwrap();
            let two = a2.apply(&b.apply(doc).unwrap()).unwrap();
            assert_eq!(one, two, "{l} / {r}");
        }
    }

    #[test]
    fn a_caret_moves_with_the_text_around_it() {
        assert_eq!(op("abcdef", "XXabcdef").move_index(3), 5);
        assert_eq!(op("abcdef", "abcdefXX").move_index(3), 3);
        assert_eq!(op("abcdef", "af").move_index(3), 1);
        assert_eq!(op("abcdef", "abcXXdef").move_index(3), 5);
        assert_eq!(op("abcdef", "abcXXdef").move_caret(3), 3);
        assert_eq!(op("abcdef", "XXabcdef").move_caret(3), 5);
    }

    // A tiny server: puts ops in order and moves late ones past what they missed.
    struct Server {
        doc: String,
        log: Vec<Op>,
    }

    impl Server {
        fn take(&mut self, rev: u64, op: Op) -> Op {
            let mut op = op;
            for seen in &self.log[rev as usize..] {
                op = op.transform(seen).unwrap().0;
            }
            self.doc = op.apply(&self.doc).unwrap();
            self.log.push(op.clone());
            op
        }
    }

    #[test]
    fn two_editors_typing_at_once_end_up_with_the_same_text() {
        let start = "Rules\n";
        let mut server = Server { doc: start.into(), log: Vec::new() };
        let (mut a, mut b) = (Session::new(0, start.into()), Session::new(0, start.into()));
        let sa = a.edit("Rules\nBe kind.\n", 0).unwrap();
        let sb = b.edit("Server rules\n", 0).unwrap();
        let (ra, rb) = (a.rev, b.rev);
        let oa = server.take(ra, sa);
        let ob = server.take(rb, sb);
        assert!(a.ack(1).is_none());
        a.remote(&ob, 2).unwrap();
        b.remote(&oa, 1).unwrap();
        assert!(b.ack(2).is_none());
        assert_eq!(a.doc, server.doc);
        assert_eq!(b.doc, server.doc);
        assert_eq!(server.doc, "Server rules\nBe kind.\n");
    }

    #[test]
    fn undo_only_takes_back_your_own_typing() {
        let mut server = Server { doc: String::new(), log: Vec::new() };
        let (mut a, mut b) = (Session::new(0, String::new()), Session::new(0, String::new()));
        let o = a.edit("hello", 0).unwrap();
        let o = server.take(0, o);
        a.ack(1);
        b.remote(&o, 1).unwrap();
        let o = b.edit("hello world", 10).unwrap();
        let o = server.take(1, o);
        b.ack(2);
        a.remote(&o, 2).unwrap();
        let o = a.undo().unwrap();
        assert_eq!(a.doc, " world");
        let o = server.take(2, o);
        a.ack(3);
        b.remote(&o, 3).unwrap();
        assert_eq!(b.doc, " world");
        assert!(b.can_undo());
        let o = a.redo().unwrap();
        assert_eq!(a.doc, "hello world");
        server.take(3, o);
        assert_eq!(server.doc, "hello world");
    }

    fn rand(seed: &mut u64) -> usize {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (*seed >> 33) as usize
    }

    fn scribble(doc: &str, seed: &mut u64) -> String {
        let c: Vec<char> = doc.chars().collect();
        let at = rand(seed) % (c.len() + 1);
        let cut = (rand(seed) % 4).min(c.len() - at);
        let put: String = (0..rand(seed) % 4).map(|_| ['a', 'b', '\u{e6}', '\n', ' '][rand(seed) % 5]).collect();
        c[..at].iter().chain(put.chars().collect::<Vec<_>>().iter()).chain(c[at + cut..].iter()).collect()
    }

    // Three editors typing, undoing and redoing at random, with the server's messages arriving late and in bursts.
    #[test]
    fn random_editing_always_converges() {
        for round in 0..200u64 {
            let mut seed = round + 1;
            let mut server = Server { doc: "start".into(), log: Vec::new() };
            let mut eds: Vec<Session> = (0..3).map(|_| Session::new(0, "start".into())).collect();
            let mut inbox: Vec<std::collections::VecDeque<(usize, Op)>> = vec![Default::default(); 3];
            let mut outbox: Vec<Option<(u64, Op)>> = vec![None; 3];
            for step in 0..60 {
                let who = rand(&mut seed) % 3;
                match rand(&mut seed) % 6 {
                    0 | 1 | 2 => {
                        let next = scribble(&eds[who].doc, &mut seed);
                        if let Some(o) = eds[who].edit(&next, step * 300) {
                            outbox[who] = Some((eds[who].rev, o));
                        }
                    }
                    3 => {
                        if let Some(o) = eds[who].undo().filter(|o| !o.is_noop()) {
                            outbox[who] = Some((eds[who].rev, o));
                        }
                    }
                    4 => {
                        if let Some((rev, o)) = outbox[who].take() {
                            let o = server.take(rev, o);
                            for (i, q) in inbox.iter_mut().enumerate() {
                                q.push_back((if i == who { usize::MAX } else { server.log.len() }, o.clone()));
                            }
                        }
                    }
                    _ => deliver(&mut eds[who], &mut inbox[who], &mut outbox[who]),
                }
            }
            loop {
                let mut busy = false;
                for who in 0..3 {
                    if let Some((rev, o)) = outbox[who].take() {
                        let o = server.take(rev, o);
                        for (i, q) in inbox.iter_mut().enumerate() {
                            q.push_back((if i == who { usize::MAX } else { server.log.len() }, o.clone()));
                        }
                        busy = true;
                    }
                }
                for who in 0..3 {
                    busy |= !inbox[who].is_empty();
                    deliver(&mut eds[who], &mut inbox[who], &mut outbox[who]);
                }
                if !busy {
                    break;
                }
            }
            for e in &eds {
                assert_eq!(e.doc, server.doc, "round {round}");
            }
        }
    }

    // usize::MAX marks the sender's own op coming back as an ack.
    fn deliver(ed: &mut Session, inbox: &mut std::collections::VecDeque<(usize, Op)>, out: &mut Option<(u64, Op)>) {
        let mut rev = ed.rev;
        while let Some((tag, o)) = inbox.pop_front() {
            rev += 1;
            if tag == usize::MAX {
                if let Some(next) = ed.ack(rev) {
                    *out = Some((rev, next));
                }
            } else {
                ed.remote(&o, rev).unwrap();
            }
        }
    }

    #[test]
    fn quick_typing_undoes_as_one_step() {
        let mut s = Session::new(0, String::new());
        s.edit("h", 0);
        s.ack(1);
        s.edit("hi", 200);
        s.ack(2);
        s.edit("hi there", 2_000);
        s.ack(3);
        s.undo();
        assert_eq!(s.doc, "hi");
        s.ack(4);
        s.undo();
        assert_eq!(s.doc, "");
    }
}
