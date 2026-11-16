//! `gameDetectPrompt.tsx`: one toast per game Gryt spotted and hasn't asked
//! about. It stays until answered, and nothing shows on the card before a yes.

pub const BODY: &str = "Gryt spotted it. People on your servers see it on your card while it\u{2019}s on.";
pub const WRONG: &str = "Wrong game?";
pub const NOT_THIS: &str = "Not this one";
pub const SHOW: &str = "Show it";

/// `game.name ?? "A game"`.
pub fn name(name: Option<&str>) -> &str {
    name.unwrap_or("A game")
}

pub fn title(game: &str) -> String {
    format!("Show {game} on your card?")
}

/// What the feedback form opens with after "Wrong game?" (GRYT-1661).
pub fn wrong_draft(game: &str, app_id: &str) -> String {
    format!("Gryt thought I was playing {game} ({app_id}), but it's actually: ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_names_the_game_or_says_a_game() {
        assert_eq!(title(name(Some("Factorio"))), "Show Factorio on your card?");
        assert_eq!(title(name(None)), "Show A game on your card?");
        assert_eq!(
            wrong_draft("Factorio", "427520"),
            "Gryt thought I was playing Factorio (427520), but it's actually: "
        );
    }
}
