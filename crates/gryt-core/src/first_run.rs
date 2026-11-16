//! What `AuthLoadingOverlay` and `Welcome` say, and which line the splash
//! shows.

/// When the wait is said out loud. A normal start never gets here.
pub const SLOW_AFTER_MS: i64 = 5_000;

/// `AccountsReach`: what the launch check found out about Gryt accounts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    Reachable,
    Unreachable,
    Offline,
}

pub const CHECKING: &str = "Checking whether you\u{2019}re signed in";
pub const ACCOUNTS_DOWN: &str = "Can't reach Gryt accounts right now. You can keep using Gryt without signing in.";
pub const OFFLINE: &str = "You're offline, so Gryt can't check your account. It'll open without signing you in.";
pub const SLOW: &str = "This is taking longer than it should. Gryt will carry on without an account in a moment.";

/// `splashMessage` and `SPLASH_COPY` together.
pub fn splash_line(reach: Option<Reach>, slow: bool) -> &'static str {
    match reach {
        Some(Reach::Unreachable) => ACCOUNTS_DOWN,
        Some(Reach::Offline) => OFFLINE,
        _ if slow => SLOW,
        _ => CHECKING,
    }
}

pub const WELCOME_FROM: &str = "Sivert";
pub const WELCOME_ROLE: &str = "Maintains Gryt";
pub const WELCOME: [&str; 4] = [
    "Hey there! \u{1f44b} Welcome to Gryt!",
    "I\u{2019}m really glad you\u{2019}re here, and that you decided to give it a go. It\u{2019}s all built by me, a senior product engineer from Norway \u{1f1f3}\u{1f1f4}",
    "It\u{2019}s just me keeping it running, so some things are still a bit rough around the edges. If something breaks, please tell me. There\u{2019}s a Give feedback button in settings.",
    "If you\u{2019}re ready, I\u{2019}d be happy to show you around. Enjoy Gryt! \u{1f60a}",
];
pub const SHOW_ME: &str = "Show me around";
pub const LOOK_MYSELF: &str = "I\u{2019}ll look myself";
pub const OTHER_DEVICE: &str = "Already use Gryt on another device?";
pub const LINK_OTHER: &str = "Link with another device";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_known_reach_beats_slow() {
        assert_eq!(splash_line(None, false), CHECKING);
        assert_eq!(splash_line(Some(Reach::Reachable), true), SLOW);
        assert_eq!(splash_line(Some(Reach::Offline), false), OFFLINE);
        assert_eq!(splash_line(Some(Reach::Unreachable), true), ACCOUNTS_DOWN);
    }
}
