use unicode_width::UnicodeWidthChar;

fn escape_len(s: &[u8]) -> usize {
    match s.get(1) {
        Some(b'[') => s[2..].iter().position(|b| (0x40..=0x7e).contains(b)).map_or(s.len(), |i| i + 3),
        Some(b']') => s[2..].iter().position(|&b| b == 7).map_or(s.len(), |i| i + 3),
        Some(&b) => 1 + (b.leading_ones() as usize).max(1),
        None => 1,
    }
}

pub fn width(s: &str) -> usize {
    let bytes = s.as_bytes();
    let (mut i, mut w) = (0, 0);
    while i < bytes.len() {
        if bytes[i] == 0x1b {
            i += escape_len(&bytes[i..]);
            continue;
        }
        let c = s[i..].chars().next().unwrap_or(' ');
        w += c.width().unwrap_or(0);
        i += c.len_utf8();
    }
    w
}

#[derive(Clone, Copy)]
pub struct Style(pub &'static str);

pub const BRAND: Style = Style("1;34");
pub const BOLD: Style = Style("1");
pub const MUTED: Style = Style("90");
pub const ACCENT: Style = Style("34");
pub const SUCCESS: Style = Style("32");
pub const WARNING: Style = Style("33");
pub const DANGER: Style = Style("31");

impl Style {
    pub fn render(self, text: &str) -> String {
        if self.0.is_empty() {
            return text.to_string();
        }
        let styled: Vec<String> = text.split('\n').map(|l| format!("\x1b[{}m{l}\x1b[m", self.0)).collect();
        align(&styled.join("\n"), 0)
    }
}

pub fn block(text: &str, w: usize, h: usize) -> String {
    let mut text = if w > 0 { wrap(text, w) } else { text.to_string() };
    let lines = text.matches('\n').count() + 1;
    if h > lines {
        text += &"\n".repeat(h - lines);
    }
    if text.contains('\n') || w > 0 { align(&text, w) } else { text }
}

fn align(text: &str, w: usize) -> String {
    let widest = text.split('\n').map(width).max().unwrap_or(0).max(w);
    let lines: Vec<String> = text.split('\n').map(|l| format!("{l}{}", " ".repeat(widest - width(l)))).collect();
    lines.join("\n")
}

pub fn place_center(w: usize, h: usize, text: &str) -> String {
    let content = text.split('\n').map(width).max().unwrap_or(0);
    let mut text = text.to_string();
    if w > content {
        let lines: Vec<String> = text
            .split('\n')
            .map(|l| {
                let gap = w - content + content - width(l);
                let left = gap - (gap as f64 * 0.5).round() as usize;
                format!("{}{l}{}", " ".repeat(left), " ".repeat(gap - left))
            })
            .collect();
        text = lines.join("\n");
    }
    let height = text.matches('\n').count() + 1;
    if h > height {
        let gap = h - height;
        let top = gap - (gap as f64 * 0.5).round() as usize;
        let empty = " ".repeat(text.split('\n').map(width).max().unwrap_or(0));
        let mut out = format!("{empty}\n").repeat(top) + &text;
        for _ in 0..gap - top {
            out += &format!("\n{empty}");
        }
        text = out;
    }
    text
}

pub fn wrap(s: &str, limit: usize) -> String {
    reopen_styles(&ansi_wrap(s, limit))
}

fn reopen_styles(s: &str) -> String {
    let (bytes, mut out, mut style, mut i) = (s.as_bytes(), String::new(), None::<String>, 0);
    while i < bytes.len() {
        if bytes[i] == 0x1b {
            let n = escape_len(&bytes[i..]);
            let seq = &s[i..i + n];
            if seq.ends_with('m') && seq.starts_with("\x1b[") {
                let params = &seq[2..seq.len() - 1];
                style = (params != "" && params != "0").then(|| seq.to_string());
            }
            out += seq;
            i += n;
            continue;
        }
        let c = s[i..].chars().next().unwrap_or(' ');
        if c == '\n' && style.is_some() {
            out += "\x1b[m";
        }
        out.push(c);
        if c == '\n' {
            if let Some(st) = &style {
                out += st;
            }
        }
        i += c.len_utf8();
    }
    if style.is_some() {
        out += "\x1b[m";
    }
    out
}

fn ansi_wrap(s: &str, limit: usize) -> String {
    if limit < 1 {
        return s.to_string();
    }
    struct W {
        buf: String,
        word: String,
        space: String,
        space_w: usize,
        cur: usize,
        word_len: usize,
    }
    impl W {
        fn add_space(&mut self) {
            if self.space_w == 0 && self.space.is_empty() {
                return;
            }
            self.cur += self.space_w;
            self.buf += &self.space;
            self.space.clear();
            self.space_w = 0;
        }
        fn add_word(&mut self) {
            if self.word.is_empty() {
                return;
            }
            self.add_space();
            self.cur += self.word_len;
            self.buf += &self.word;
            self.word.clear();
            self.word_len = 0;
        }
        fn add_newline(&mut self) {
            self.buf.push('\n');
            self.cur = 0;
            self.space.clear();
            self.space_w = 0;
        }
        fn flush_spaces(&mut self, limit: usize) {
            if self.word_len == 0 {
                if self.cur + self.space_w > limit {
                    self.cur = 0;
                } else {
                    self.buf += &self.space;
                }
                self.space.clear();
                self.space_w = 0;
            }
        }
    }
    let mut w = W { buf: String::new(), word: String::new(), space: String::new(), space_w: 0, cur: 0, word_len: 0 };
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x1b {
            let n = escape_len(&bytes[i..]);
            w.word += &s[i..i + n];
            i += n;
            continue;
        }
        let c = s[i..].chars().next().unwrap_or(' ');
        i += c.len_utf8();
        if c.is_ascii() {
            match c {
                '\n' => {
                    w.flush_spaces(limit);
                    w.add_word();
                    w.add_newline();
                }
                c if c.is_ascii_whitespace() || c == '\x0b' => {
                    w.add_word();
                    w.space.push(c);
                    w.space_w += 1;
                }
                '-' => {
                    w.add_space();
                    if w.cur + w.word_len >= limit {
                        w.word.push(c);
                        w.word_len += 1;
                    } else {
                        w.add_word();
                        w.buf.push(c);
                        w.cur += 1;
                    }
                }
                c => {
                    if w.cur == limit {
                        w.add_newline();
                    }
                    w.word.push(c);
                    w.word_len += 1;
                    if w.word_len == limit {
                        w.add_word();
                    }
                    if w.cur + w.word_len + w.space_w > limit {
                        w.add_newline();
                    }
                }
            }
            continue;
        }
        let cw = c.width().unwrap_or(0);
        if c.is_whitespace() && c != '\u{a0}' {
            w.add_word();
            w.space.push(c);
            w.space_w += cw;
            continue;
        }
        if w.word_len + cw > limit {
            w.add_word();
        }
        w.word.push(c);
        w.word_len += cw;
        if w.cur + w.word_len + w.space_w > limit {
            w.add_newline();
        }
        if w.word_len == limit {
            w.add_word();
        }
    }
    w.flush_spaces(limit);
    w.add_word();
    w.buf
}

// Drops escape sequences and control characters (keeps \n and \t) so logs can't drive the terminal.
pub fn strip_controls(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        let introducer = match (c, it.peek()) {
            ('\x1b', Some('[' | ']')) => it.next(),
            ('\x1b', Some('\x30'..='\x7e')) => {
                it.next();
                continue;
            }
            ('\u{9b}' | '\u{9d}', _) => Some(if c == '\u{9b}' { '[' } else { ']' }),
            ('\n' | '\t', _) => {
                out.push(c);
                continue;
            }
            (c, _) if c.is_control() => continue,
            (c, _) => {
                out.push(c);
                continue;
            }
        };
        if introducer == Some('[') {
            it.by_ref().find(|n| ('\x40'..='\x7e').contains(n));
            continue;
        }
        while let Some(n) = it.next() {
            if n == '\x07' || n == '\u{9c}' || (n == '\x1b' && it.next_if_eq(&'\\').is_some()) {
                break;
            }
        }
    }
    out
}

pub fn pad(text: &str, w: usize) -> String {
    format!("{text}{} ", " ".repeat(w.saturating_sub(width(text))))
}

pub fn truncate(text: &str, w: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if width(text) <= w || w < 2 || chars.len() < 2 {
        return text.to_string();
    }
    chars[..(w - 1).min(chars.len())].iter().collect::<String>() + "…"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_before_a_multibyte_char_is_not_a_panic() {
        assert_eq!(width("a\x1bé b"), 3);
        assert_eq!(wrap("\x1bé\x1b", 4), "\x1bé\x1b");
    }

    #[test]
    fn matches_lipgloss() {
        assert_eq!(MUTED.render(""), "\x1b[90m\x1b[m");
        assert_eq!(MUTED.render("a\n\nb"), "\x1b[90ma\x1b[m\n\x1b[90m\x1b[m \n\x1b[90mb\x1b[m");
        assert_eq!(
            block(&BRAND.render("gryt server manager"), 6, 0),
            "\x1b[1;34mgryt\x1b[m  \n\x1b[1;34mserver\x1b[m\n\x1b[1;34mmanage\x1b[m\n\x1b[1;34mr\x1b[m     "
        );
        assert_eq!(block(&BOLD.render("› abc defgh"), 6, 0), "\x1b[1m› abc\x1b[m \n\x1b[1mdefgh\x1b[m ");
        assert_eq!(block("abcdefghij k", 4, 0), "abcd\nefgh\nij k");
        assert_eq!(place_center(10, 3, "ab\ncdef"), "    ab    \n   cdef   \n          ");
        assert_eq!(block("ab\nc", 0, 3), "ab\nc \n  ");
        assert_eq!(block("ab", 5, 0), "ab   ");
        assert_eq!(block("ab    cd   ", 5, 0), "ab   \ncd   ");
        assert_eq!(block("   abcdefg", 5, 0), "     \nabcde\nfg   ");
    }

    #[test]
    fn strips_terminal_controls() {
        let raw = "a\x1b[31mred\x1b[m\x1b]0;title\x07b\x1b]52;c;eA==\x1b\\c\r\x1bé\u{9b}2Jd\te\nf\x08";
        assert_eq!(strip_controls(raw), "aredbcéd\te\nf");
    }
}
