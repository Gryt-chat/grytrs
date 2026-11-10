//! `emojiFileUtils.ts`: what a file has to be to become an emoji, and what
//! its shortcode is called before anybody edits it.

/// `DEFAULT_MAX_EMOJI_BYTES`. The server sends its own in `server:settings`,
/// and this is what stands in until it does.
pub const DEFAULT_MAX_EMOJI_BYTES: u64 = 5 * 1024 * 1024;

/// `IMAGE_EXT_RE`. SVG is deliberately absent, and the file's own comment says
/// why: the server refuses it, because an SVG is a document and can carry a
/// script.
pub const IMAGE_EXT: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "avif"];

fn extension(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((_, ext)) => ext.to_lowercase(),
        None => String::new(),
    }
}

pub fn is_image(name: &str) -> bool {
    IMAGE_EXT.contains(&extension(name).as_str())
}

pub fn is_zip(name: &str) -> bool {
    extension(name) == "zip"
}

/// `extToMime`, which is what a zip entry's bytes are labelled with. A picked
/// file carries the same labelling here, since nothing on disk tells us more.
pub fn mime_of(name: &str) -> &'static str {
    match extension(name).as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "avif" => "image/avif",
        _ => "application/octet-stream",
    }
}

/// `deriveEmojiName`: the filename without its extension and without a leading
/// `12-` or `12_`, anything else folded to `_`, the runs squeezed, the ends
/// trimmed, padded to two and cut at thirty-two.
pub fn derive_name(filename: &str) -> String {
    let base = match filename.rsplit_once('.') {
        Some((stem, _)) => stem,
        None => filename,
    };
    // `^\d+[-_]`.
    let digits = base.bytes().take_while(u8::is_ascii_digit).count();
    let base = match base.as_bytes().get(digits) {
        Some(b'-') | Some(b'_') if digits > 0 => &base[digits + 1..],
        _ => base,
    };

    // Anything else to `_`, then the ends trimmed and the runs squeezed,
    // which is the same three steps in the same order.
    let folded: String = base
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() || ch == '_' { ch } else { '_' })
        .collect();
    let mut out = String::with_capacity(folded.len());
    let mut run = false;
    for ch in folded.trim_matches('_').chars() {
        if ch == '_' {
            if run {
                continue;
            }
            run = true;
        } else {
            run = false;
        }
        out.push(ch);
    }

    if out.chars().count() < 2 {
        // `padEnd(2, "_")`.
        while out.chars().count() < 2 {
            out.push('_');
        }
        return out;
    }
    out.chars().take(32).collect()
}

/// `validateName`'s answer: what stops the upload, and what only warns.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NameCheck {
    pub error: Option<String>,
    pub warning: Option<String>,
}

/// `EMOJI_NAME_RE`.
pub fn valid_name(name: &str) -> bool {
    (2..=32).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// `validateName`, in its order: required, the shape, a twin in this batch,
/// then a name the server already has.
pub fn check_name(name: &str, existing: &[String], batch: &[String], self_at: usize) -> NameCheck {
    if name.is_empty() {
        return NameCheck { error: Some("Name is required.".into()), warning: None };
    }
    if !valid_name(name) {
        return NameCheck {
            error: Some("2-32 letters (case-sensitive), numbers, or underscores.".into()),
            warning: None,
        };
    }
    for (i, other) in batch.iter().enumerate() {
        if i != self_at && other == name {
            return NameCheck {
                error: None,
                warning: Some("Duplicate in selection \u{2014} last one wins.".into()),
            };
        }
    }
    if existing.iter().any(|n| n == name) {
        return NameCheck {
            error: None,
            warning: Some("Already exists \u{2014} will replace.".into()),
        };
    }
    NameCheck::default()
}

/// What a selection left behind, which the tab shows in one line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Skipped {
    pub too_large: usize,
    pub unsupported: usize,
    pub too_large_examples: Vec<String>,
    pub unsupported_examples: Vec<String>,
}

impl Skipped {
    pub fn total(&self) -> usize {
        self.too_large + self.unsupported
    }

    /// The sentence under the button. `skippedTotal === 0` draws nothing.
    pub fn line(&self) -> Option<String> {
        let total = self.total();
        if total == 0 {
            return None;
        }
        let mut parts: Vec<String> = Vec::new();
        if !self.too_large_examples.is_empty() {
            parts.push(format!("Too large: {}", self.too_large_examples.join(", ")));
        }
        if !self.unsupported_examples.is_empty() {
            parts.push(format!(
                "Unsupported: {}",
                self.unsupported_examples.join(", ")
            ));
        }
        let tail = if parts.is_empty() {
            String::new()
        } else {
            format!(" ({})", parts.join(" \u{b7} "))
        };
        Some(format!(
            "Skipped {total} item(s) from your selection{tail}."
        ))
    }
}

/// `handleFileSelect`'s sort, without the zip half. Three examples at most of
/// each, which is what the summary keeps.
pub fn sort_selection(files: &[(String, u64)], max_bytes: u64) -> (Vec<String>, Skipped) {
    let mut taken = Vec::new();
    let mut skipped = Skipped::default();
    for (name, size) in files {
        if is_image(name) {
            if *size > max_bytes {
                skipped.too_large += 1;
                if skipped.too_large_examples.len() < 3 {
                    skipped.too_large_examples.push(name.clone());
                }
                continue;
            }
            taken.push(name.clone());
        } else {
            skipped.unsupported += 1;
            if skipped.unsupported_examples.len() < 3 {
                skipped.unsupported_examples.push(name.clone());
            }
        }
    }
    (taken, skipped)
}

/// One picture out of a zip: its own filename, the type its extension gives, and its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipImage {
    pub name: String,
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZipImages {
    pub images: Vec<ZipImage>,
    pub skipped_non_image: usize,
    pub skipped_too_large: usize,
    pub skipped_empty: usize,
}

/// `extractImagesFromZip`. fflate unpacks every entry first, so one broken entry refuses
/// the zip. macOS's `__MACOSX/` copies and folders are passed over uncounted.
pub fn images_from_zip<S: crate::zip::Source + ?Sized>(zip: &crate::zip::Zip<S>, max_bytes: u64) -> Result<ZipImages, crate::zip::ZipError> {
    let entries = zip.names().into_iter().map(|path| zip.read_bytes(path).map(|b| (path, b))).collect::<Result<Vec<_>, _>>()?;
    let mut out = ZipImages::default();
    for (path, bytes) in entries {
        if path.starts_with("__MACOSX/") {
            continue;
        }
        let name = match path.rsplit('/').next() {
            Some(n) if !n.is_empty() => n,
            _ => path,
        };
        if !is_image(name) {
            out.skipped_non_image += 1;
        } else if bytes.is_empty() {
            out.skipped_empty += 1;
        } else if bytes.len() as u64 > max_bytes {
            out.skipped_too_large += 1;
        } else {
            out.images.push(ZipImage { name: name.to_string(), mime: mime_of(name), bytes });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filename_becomes_a_shortcode() {
        assert_eq!(derive_name("partyparrot.png"), "partyparrot");
        assert_eq!(derive_name("01-party parrot.gif"), "party_parrot");
        assert_eq!(derive_name("a..b.png"), "a_b");
        assert_eq!(derive_name("---.png"), "__", "padded to two");
        assert_eq!(derive_name("_lead_and_trail_.png"), "lead_and_trail");
        assert_eq!(derive_name(&format!("{}.png", "x".repeat(40))).len(), 32);
    }

    #[test]
    fn a_leading_number_goes_only_with_its_separator() {
        assert_eq!(derive_name("12_cat.png"), "cat");
        assert_eq!(derive_name("12cat.png"), "12cat", "no separator, no strip");
    }

    #[test]
    fn the_extension_decides_what_a_file_is() {
        assert!(is_image("a.PNG"));
        assert!(is_image("a.avif"));
        assert!(!is_image("a.svg"), "the server refuses it");
        assert!(is_zip("pack.ZIP"));
        assert_eq!(mime_of("a.jpeg"), "image/jpeg");
        assert_eq!(mime_of("a.bin"), "application/octet-stream");
    }

    #[test]
    fn a_name_is_checked_in_order() {
        let existing = vec!["taken".to_string()];
        let batch = vec!["aa".to_string(), "aa".to_string()];
        assert_eq!(
            check_name("", &existing, &batch, 0).error.as_deref(),
            Some("Name is required.")
        );
        assert!(check_name("!!", &existing, &batch, 0).error.is_some());
        assert!(check_name("a", &existing, &batch, 0).error.is_some(), "one letter");
        // A twin in the batch warns rather than stopping it.
        let twin = check_name("aa", &existing, &batch, 0);
        assert!(twin.error.is_none());
        assert!(twin.warning.unwrap().starts_with("Duplicate in selection"));
        let replacing = check_name("taken", &existing, &["taken".to_string()], 0);
        assert!(replacing.error.is_none());
        assert!(replacing.warning.unwrap().starts_with("Already exists"));
        assert_eq!(
            check_name("fine", &existing, &["fine".to_string()], 0),
            NameCheck::default()
        );
    }

    #[test]
    fn a_selection_is_sorted_and_counted() {
        let files = vec![
            ("ok.png".to_string(), 10),
            ("big.gif".to_string(), DEFAULT_MAX_EMOJI_BYTES + 1),
            ("notes.txt".to_string(), 10),
        ];
        let (taken, skipped) = sort_selection(&files, DEFAULT_MAX_EMOJI_BYTES);
        assert_eq!(taken, vec!["ok.png"]);
        assert_eq!(skipped.too_large, 1);
        assert_eq!(skipped.unsupported, 1);
        let line = skipped.line().expect("two were skipped");
        assert!(line.starts_with("Skipped 2 item(s) from your selection ("));
        assert!(line.contains("Too large: big.gif"));
        assert!(line.contains("Unsupported: notes.txt"));
    }

    #[test]
    fn nothing_skipped_is_no_line() {
        assert_eq!(Skipped::default().line(), None);
    }
}
