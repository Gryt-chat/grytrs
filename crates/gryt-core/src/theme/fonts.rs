use crate::lang::{Msg, msg, tr};
use super::document::{default_fonts, Palette};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FontChoice {
    pub label: Msg,
    pub stack: &'static str,
    pub remote: bool,
    pub note: Msg,
}

const fn choice(label: &'static str, stack: &'static str, remote: bool, note: Msg) -> FontChoice {
    named(msg(label), stack, remote, note)
}

const fn named(label: Msg, stack: &'static str, remote: bool, note: Msg) -> FontChoice {
    FontChoice { label, stack, remote, note }
}

pub const FONT_CHOICES: [FontChoice; 13] = [
    choice("Atkinson Hyperlegible", "\"Atkinson Hyperlegible Next\", ui-sans-serif, system-ui, sans-serif", false, msg("What Gryt ships. Drawn so letterforms cannot be confused.")),
    named(msg("System"), "ui-sans-serif, system-ui, sans-serif", false, msg("Whatever this machine uses. Nothing to load.")),
    named(msg("System serif"), "ui-serif, Georgia, serif", false, msg("The machine's serif. Nothing to load.")),
    choice("Atkinson Hyperlegible Mono", "\"Atkinson Hyperlegible Mono\", ui-monospace, Menlo, Consolas, monospace", false, msg("The monospace Gryt ships.")),
    named(msg("System mono"), "ui-monospace, Menlo, Consolas, monospace", false, msg("The machine's monospace. Nothing to load.")),
    choice("Inter", "\"Inter\", ui-sans-serif, system-ui, sans-serif", true, msg("The default interface grotesque. Neutral to a fault.")),
    choice("Geist", "\"Geist\", ui-sans-serif, system-ui, sans-serif", true, msg("Vercel's. What shadcn/ui is set in.")),
    choice("IBM Plex Sans", "\"IBM Plex Sans\", ui-sans-serif, system-ui, sans-serif", true, msg("Technical and a little cold, with a real mono to match.")),
    choice("Archivo", "\"Archivo\", ui-sans-serif, system-ui, sans-serif", true, msg("Grotesque with weight. Good for headings that carry.")),
    choice("Fraunces", "\"Fraunces\", ui-serif, Georgia, serif", true, msg("A serif with opinions. Headings rather than body.")),
    choice("Source Serif 4", "\"Source Serif 4\", ui-serif, Georgia, serif", true, msg("A serif you can read a paragraph in.")),
    choice("JetBrains Mono", "\"JetBrains Mono\", ui-monospace, Menlo, Consolas, monospace", true, msg("Monospace with a tall x-height. Made for code.")),
    choice("IBM Plex Mono", "\"IBM Plex Mono\", ui-monospace, Menlo, Consolas, monospace", true, msg("The mono beside IBM Plex Sans.")),
];

pub const FONT_ROLES: [(&str, Msg, Msg); 3] = [
    ("body", msg("Body"), msg("Messages, labels, everything you read.")),
    ("display", msg("Headings"), msg("Headings and titles. Defaults to the body face.")),
    ("mono", msg("Code and numbers"), msg("Code, hex values, timestamps, fingerprints.")),
];

pub fn font_for(fonts: Option<&Palette>, role: &str) -> String {
    fonts.and_then(|f| f.get(role)).cloned().unwrap_or_else(|| default_fonts().get(role).cloned().unwrap_or_default())
}

pub fn choice_for(stack: &str) -> Option<&'static FontChoice> {
    FONT_CHOICES.iter().find(|c| c.stack == stack)
}

pub fn primary_family(stack: &str) -> String {
    let first = crate::js::trim(stack.split(',').next().unwrap_or(""));
    let first = first.strip_prefix(['"', '\'']).unwrap_or(first);
    first.strip_suffix(['"', '\'']).unwrap_or(first).to_string()
}

pub const BUNDLED: [&str; 2] = ["Atkinson Hyperlegible Next", "Atkinson Hyperlegible Mono"];

const SANS: &str = if cfg!(target_os = "macos") { ".SystemUIFont" } else { "Segoe UI" };
const MONO: &str = if cfg!(target_os = "macos") { "Menlo" } else { "Consolas" };

fn generic(name: &str) -> Option<&'static str> {
    match name {
        "ui-sans-serif" | "system-ui" | "sans-serif" | "-apple-system" => Some(SANS),
        "ui-serif" | "serif" => Some(tr("Georgia")),
        "ui-monospace" | "monospace" => Some(MONO),
        _ => None,
    }
}

pub fn stack_faces(stack: &str) -> Vec<String> {
    stack
        .split(',')
        .map(|part| {
            let p = crate::js::trim(part);
            let p = p.strip_prefix(['"', '\'']).unwrap_or(p);
            p.strip_suffix(['"', '\'']).unwrap_or(p).to_string()
        })
        .filter(|p| !p.is_empty())
        .map(|p| generic(&p).map_or(p, String::from))
        .collect()
}

pub fn face_for(fonts: Option<&Palette>, role: &str, installed: &dyn Fn(&str) -> bool) -> Option<String> {
    let stack = font_for(fonts, role);
    if BUNDLED.contains(&primary_family(&stack).as_str()) {
        return None;
    }
    stack_faces(&stack).into_iter().find(|f| BUNDLED.contains(&f.as_str()) || installed(f)).filter(|f| !BUNDLED.contains(&f.as_str()))
}

#[cfg(test)]
mod face_tests {
    use super::*;

    #[test]
    fn a_stack_lands_on_a_face_this_machine_has() {
        assert_eq!(stack_faces("\"Inter\", ui-sans-serif, system-ui, sans-serif"), ["Inter", SANS, SANS, SANS]);
        assert_eq!(stack_faces("ui-monospace, monospace"), [MONO, MONO]);
        let has = |f: &str| f == SANS || f == "Georgia";
        let fonts = |stack: &str| -> Palette { [("body".to_string(), stack.to_string())].into_iter().collect() };
        assert_eq!(face_for(None, "body", &has), None, "the bundled face");
        assert_eq!(face_for(Some(&fonts("\"Inter\", ui-sans-serif, sans-serif")), "body", &has).as_deref(), Some(SANS));
        assert_eq!(face_for(Some(&fonts("ui-serif, Georgia, serif")), "body", &has).as_deref(), Some("Georgia"));
        assert_eq!(face_for(Some(&fonts("\"Nothing Here\"")), "body", &has), None);
    }
}
