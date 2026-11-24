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
pub fn css_url(families: &[String]) -> Option<String> {
    if families.is_empty() {
        return None;
    }
    let query: Vec<String> = families.iter().map(|n| format!("family={}:wght@400..700", n.trim().replace(' ', "+"))).collect();
    Some(format!("https://fonts.googleapis.com/css2?{}&display=swap", query.join("&")))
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
        assert_eq!(
            css_url(&families(&stacks)).unwrap(),
            "https://fonts.googleapis.com/css2?family=Fira+Code:wght@400..700&family=Inter:wght@400..700&display=swap"
        );
        assert_eq!(css_url(&[]), None);
        let css = "@font-face { src: url(https://fonts.gstatic.com/s/inter/a.ttf) format('truetype'); }\n@font-face { src: url(https://evil.example/x.ttf); }";
        assert_eq!(font_urls(css), ["https://fonts.gstatic.com/s/inter/a.ttf"]);
    }
}
