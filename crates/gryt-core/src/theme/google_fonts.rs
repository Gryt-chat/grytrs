use super::fonts::primary_family;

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

pub fn is_family_name(value: &str) -> bool {
    let v = value.trim();
    (1..=60).contains(&v.chars().count()) && v.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ')
}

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

pub fn css_url(family: &str, weights: bool) -> String {
    let axis = if weights { ":wght@400..700" } else { "" };
    format!("https://fonts.googleapis.com/css2?family={}{axis}&display=swap", family.trim().replace(' ', "+"))
}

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
