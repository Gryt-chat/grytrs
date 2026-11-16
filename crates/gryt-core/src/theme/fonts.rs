//! `@gryt/ui`'s theme editor `fonts.ts`: the typefaces to choose from. A
//! short list rather than Google's catalogue, since fetching that is itself a
//! request to Google.

use super::document::{default_fonts, Palette};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FontChoice {
    pub label: &'static str,
    /// The whole stack, fallbacks included.
    pub stack: &'static str,
    /// Needs fetching from Google.
    pub remote: bool,
    pub note: &'static str,
}

const fn choice(label: &'static str, stack: &'static str, remote: bool, note: &'static str) -> FontChoice {
    FontChoice { label, stack, remote, note }
}

pub const FONT_CHOICES: [FontChoice; 13] = [
    choice("Atkinson Hyperlegible", "\"Atkinson Hyperlegible Next\", ui-sans-serif, system-ui, sans-serif", false, "What Gryt ships. Drawn so letterforms cannot be confused."),
    choice("System", "ui-sans-serif, system-ui, sans-serif", false, "Whatever this machine uses. Nothing to load."),
    choice("System serif", "ui-serif, Georgia, serif", false, "The machine's serif. Nothing to load."),
    choice("Atkinson Hyperlegible Mono", "\"Atkinson Hyperlegible Mono\", ui-monospace, Menlo, Consolas, monospace", false, "The monospace Gryt ships."),
    choice("System mono", "ui-monospace, Menlo, Consolas, monospace", false, "The machine's monospace. Nothing to load."),
    choice("Inter", "\"Inter\", ui-sans-serif, system-ui, sans-serif", true, "The default interface grotesque. Neutral to a fault."),
    choice("Geist", "\"Geist\", ui-sans-serif, system-ui, sans-serif", true, "Vercel's. What shadcn/ui is set in."),
    choice("IBM Plex Sans", "\"IBM Plex Sans\", ui-sans-serif, system-ui, sans-serif", true, "Technical and a little cold, with a real mono to match."),
    choice("Archivo", "\"Archivo\", ui-sans-serif, system-ui, sans-serif", true, "Grotesque with weight. Good for headings that carry."),
    choice("Fraunces", "\"Fraunces\", ui-serif, Georgia, serif", true, "A serif with opinions. Headings rather than body."),
    choice("Source Serif 4", "\"Source Serif 4\", ui-serif, Georgia, serif", true, "A serif you can read a paragraph in."),
    choice("JetBrains Mono", "\"JetBrains Mono\", ui-monospace, Menlo, Consolas, monospace", true, "Monospace with a tall x-height. Made for code."),
    choice("IBM Plex Mono", "\"IBM Plex Mono\", ui-monospace, Menlo, Consolas, monospace", true, "The mono beside IBM Plex Sans."),
];

/// Role, label and what it's for, in the order somebody sets them.
pub const FONT_ROLES: [(&str, &str, &str); 3] = [
    ("body", "Body", "Messages, labels, everything you read."),
    ("display", "Headings", "Headings and titles. Defaults to the body face."),
    ("mono", "Code and numbers", "Code, hex values, timestamps, fingerprints."),
];

/// `fontFor`: the stack a role is on, whether or not the theme carries fonts.
pub fn font_for(fonts: Option<&Palette>, role: &str) -> String {
    fonts.and_then(|f| f.get(role)).cloned().unwrap_or_else(|| default_fonts().get(role).cloned().unwrap_or_default())
}

/// `choiceFor`: the listed choice a stack is, if it's one of them.
pub fn choice_for(stack: &str) -> Option<&'static FontChoice> {
    FONT_CHOICES.iter().find(|c| c.stack == stack)
}

/// `primaryFamily`: the family a stack asks for first. `"Inter", ui-sans-serif` is Inter.
pub fn primary_family(stack: &str) -> String {
    let first = crate::js::trim(stack.split(',').next().unwrap_or(""));
    let first = first.strip_prefix(['"', '\'']).unwrap_or(first);
    first.strip_suffix(['"', '\'']).unwrap_or(first).to_string()
}
