use crate::lang::{Msg, msg, tr};

pub const SLOW_AFTER_MS: i64 = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    Reachable,
    Unreachable,
    Offline,
}

pub const CHECKING: Msg = msg("Checking whether you\u{2019}re signed in");
pub const ACCOUNTS_DOWN: Msg = msg("Can't reach Gryt accounts right now. You can keep using Gryt without signing in.");
pub const OFFLINE: Msg = msg("You're offline, so Gryt can't check your account. It'll open without signing you in.");
pub const SLOW: Msg = msg("This is taking longer than it should. Gryt will carry on without an account in a moment.");

pub fn splash_line(reach: Option<Reach>, slow: bool) -> &'static str {
    match reach {
        Some(Reach::Unreachable) => tr(ACCOUNTS_DOWN),
        Some(Reach::Offline) => tr(OFFLINE),
        _ if slow => tr(SLOW),
        _ => tr(CHECKING),
    }
}

pub const WELCOME_FROM: &str = "Sivert";
pub const WELCOME_ROLE: Msg = msg("Maintains Gryt");
pub const WELCOME: [Msg; 4] = [
    msg("Hey there! \u{1f44b} Welcome to Gryt!"),
    msg("I\u{2019}m really glad you\u{2019}re here, and that you decided to give it a go. It\u{2019}s all built by me, a senior product engineer from Norway \u{1f1f3}\u{1f1f4}"),
    msg("It\u{2019}s just me keeping it running, so some things are still a bit rough around the edges. If something breaks, please tell me. There\u{2019}s a Give feedback button in your profile menu."),
    msg("If you\u{2019}re ready, I\u{2019}d be happy to show you around. Enjoy Gryt! \u{1f60a}"),
];
pub const GET_A_TOUR: Msg = msg("Get a tour");
pub const LOOK_MYSELF: Msg = msg("I\u{2019}ll look myself");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_known_reach_beats_slow() {
        assert_eq!(splash_line(None, false), tr(CHECKING));
        assert_eq!(splash_line(Some(Reach::Reachable), true), tr(SLOW));
        assert_eq!(splash_line(Some(Reach::Offline), false), tr(tr(OFFLINE)));
        assert_eq!(splash_line(Some(Reach::Unreachable), true), tr(ACCOUNTS_DOWN));
    }
}
