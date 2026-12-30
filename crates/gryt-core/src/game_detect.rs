use crate::lang::{Msg, msg, tr};
use crate::trf;
pub const BODY: Msg = msg("Gryt spotted it. People on your servers see it on your card while it\u{2019}s on.");
pub const WRONG: Msg = msg("Wrong game?");
pub const NOT_THIS: Msg = msg("Not this one");
pub const SHOW: Msg = msg("Show it");

pub fn name(name: Option<&str>) -> &str {
    name.unwrap_or(tr("A game"))
}

pub fn title(game: &str) -> String {
    trf!("Show {game} on your card?", game)
}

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
