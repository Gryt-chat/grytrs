use crate::trn;
use crate::lang::tr;
use crate::trf;

pub const DEFAULT_MAX_EMOJI_BYTES: u64 = 5 * 1024 * 1024;

pub const IMAGE_EXT: [&str; 8] = ["png", "jpg", "jpeg", "webp", "gif", "avif", "webm", "mp4"];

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

pub fn mime_of(name: &str) -> &'static str {
    match extension(name).as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "avif" => "image/avif",
        "webm" => "video/webm",
        "mp4" => "video/mp4",
        _ => "application/octet-stream",
    }
}

pub fn derive_name(filename: &str) -> String {
    let base = match filename.rsplit_once('.') {
        Some((stem, _)) => stem,
        None => filename,
    };
    let digits = base.bytes().take_while(u8::is_ascii_digit).count();
    let base = match base.as_bytes().get(digits) {
        Some(b'-') | Some(b'_') if digits > 0 => &base[digits + 1..],
        _ => base,
    };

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
        while out.chars().count() < 2 {
            out.push('_');
        }
        return out;
    }
    out.chars().take(32).collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NameCheck {
    pub error: Option<String>,
    pub warning: Option<String>,
}

pub fn valid_name(name: &str) -> bool {
    (2..=32).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

pub fn check_name(name: &str, existing: &[String], batch: &[String], self_at: usize) -> NameCheck {
    if name.is_empty() {
        return NameCheck { error: Some(tr("Name is required.").into()), warning: None };
    }
    if !valid_name(name) {
        return NameCheck {
            error: Some(tr("2-32 letters (case-sensitive), numbers, or underscores.").into()),
            warning: None,
        };
    }
    for (i, other) in batch.iter().enumerate() {
        if i != self_at && other == name {
            return NameCheck {
                error: None,
                warning: Some(tr("Duplicate in selection \u{2014} last one wins.").into()),
            };
        }
    }
    if existing.iter().any(|n| n == name) {
        return NameCheck {
            error: None,
            warning: Some(tr("Already exists \u{2014} will replace.").into()),
        };
    }
    NameCheck::default()
}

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

    pub fn line(&self) -> Option<String> {
        let total = self.total();
        if total == 0 {
            return None;
        }
        let mut parts: Vec<String> = Vec::new();
        if !self.too_large_examples.is_empty() {
            parts.push(trf!("Too large: {files}", files = self.too_large_examples.join(", ")));
        }
        if !self.unsupported_examples.is_empty() {
            parts.push(trf!(
                "Unsupported: {files}",
                files = self.unsupported_examples.join(", ")
            ));
        }
        Some(if parts.is_empty() {
            trn!(total, "Skipped {count} item from your selection.", "Skipped {count} items from your selection.")
        } else {
            trn!(total, "Skipped {count} item from your selection ({reasons}).", "Skipped {count} items from your selection ({reasons}).", reasons = parts.join(" \u{b7} "))
        })
    }
}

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

pub fn images_from_zip<S: crate::zip::Source + ?Sized>(zip: &crate::zip::Zip<S>, max_bytes: u64) -> Result<ZipImages, crate::zip::ZipError> {
    let mut out = ZipImages::default();
    for path in zip.names() {
        if path.starts_with("__MACOSX/") {
            continue;
        }
        let name = match path.rsplit('/').next() {
            Some(n) if !n.is_empty() => n,
            _ => path,
        };
        if !is_image(name) {
            out.skipped_non_image += 1;
            continue;
        }
        if zip.size(path).is_some_and(|n| n > max_bytes) {
            out.skipped_too_large += 1;
            continue;
        }
        let bytes = zip.read_bytes(path)?;
        if bytes.is_empty() {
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
        assert!(is_image("a.avif") && is_image("a.webm"));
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
        assert!(line.starts_with("Skipped 2 items from your selection ("));
        assert!(line.contains("Too large: big.gif"));
        assert!(line.contains("Unsupported: notes.txt"));
    }

    #[test]
    fn nothing_skipped_is_no_line() {
        assert_eq!(Skipped::default().line(), None);
    }
}
