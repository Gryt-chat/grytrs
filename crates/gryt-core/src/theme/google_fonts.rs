//! `lib/googleFonts.ts`: which faces a theme asks for that Gryt would fetch from Google, and
//! where from. The theme says which face; this machine says whether it will go and get one.

use super::fonts::primary_family;

/// Families that ship with Gryt or come from the OS. Never fetched.
const LOCAL: [&str; 12] = [
    "atkinson hyperlegible next",
    "atkinson hyperlegible mono",
    "ui-sans-serif",
    "ui-serif",
    "ui-monospace",
    "system-ui",
    "sans-serif",
    "serif",
    "monospace",
    "menlo",
    "consolas",
    "georgia",
];

/// `isFamilyName`: letters, digits and spaces only, since the name came out of a link.
pub fn is_family_name(value: &str) -> bool {
    let v = value.trim();
    (1..=60).contains(&v.chars().count()) && v.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ')
}

/// The families to fetch for these stacks: each one's first, unless it's local, sorted and once.
pub fn families(stacks: &[String]) -> Vec<String> {
    let mut out: Vec<String> = stacks
        .iter()
        .map(|s| primary_family(s))
        .filter(|n| !n.is_empty() && !LOCAL.contains(&n.to_lowercase().as_str()) && is_family_name(n))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// One css2 request for all of them, weights 400 to 700, as the web's link asks.
/// One family's css2 request. Weights 400..700, since the interface uses regular to semibold,
/// or none for a family Google refuses that range for, which it answers with a 400.
pub fn css_url(family: &str, weights: bool) -> String {
    let axis = if weights { ":wght@400..700" } else { "" };
    format!("https://fonts.googleapis.com/css2?family={}{axis}&display=swap", family.trim().replace(' ', "+"))
}

/// The font files a css2 answer points at, for a client Google serves TrueType to.
pub fn font_urls(css: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = css;
    while let Some(i) = rest.find("url(") {
        rest = &rest[i + 4..];
        let Some(end) = rest.find(')') else { break };
        let url = rest[..end].trim_matches(['\'', '"']);
        if url.starts_with("https://fonts.gstatic.com/") && !out.iter().any(|u| u == url) {
            out.push(url.to_string());
        }
        rest = &rest[end..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_for_what_the_web_asks_for() {
        let stacks = ["\"Inter\", ui-sans-serif".to_string(), "Atkinson Hyperlegible Next, sans-serif".to_string(), "'Fira Code', monospace".to_string(), "Inter".to_string(), "Evil<script>".to_string()];
        assert_eq!(families(&stacks), ["Fira Code", "Inter"]);
        assert_eq!(css_url("Fira Code", true), "https://fonts.googleapis.com/css2?family=Fira+Code:wght@400..700&display=swap");
        assert_eq!(css_url("Lobster", false), "https://fonts.googleapis.com/css2?family=Lobster&display=swap");
        let css = "@font-face { src: url(https://fonts.gstatic.com/s/inter/a.ttf) format('truetype'); }\n@font-face { src: url(https://evil.example/x.ttf); }";
        assert_eq!(font_urls(css), ["https://fonts.gstatic.com/s/inter/a.ttf"]);
    }
}
