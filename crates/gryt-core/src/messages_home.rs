use crate::lang::tr;

pub fn search_shortcut(mac: bool) -> &'static str {
    if mac { "\u{2318}K" } else { tr("Ctrl K") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shortcut_is_the_platforms_own() {
        assert_eq!(search_shortcut(true), "\u{2318}K");
        assert_eq!(search_shortcut(false), "Ctrl K");
    }
}
