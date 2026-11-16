//! `updateToastState.ts` and what `UpdateAnnouncement` says: the toast that
//! tells somebody a release exists while they're using the app.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Waiting,
    Downloading,
    Ready,
    Installing,
    Failed,
    Store,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub version: String,
    pub phase: Phase,
    pub percent: Option<u32>,
    pub message: Option<String>,
    /// Install was pressed for an older download, and this newer one
    /// installs once it lands.
    pub newer_after_press: bool,
    pub dismissed: bool,
}

/// What the updater said, as `UpdateStatus` carries it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Announced { version: Option<String>, reannounce: bool, store_managed: bool, auto_download: bool, install_when_ready: bool },
    Downloading { version: Option<String>, percent: Option<u32> },
    Downloaded { version: Option<String> },
    Installing { version: Option<String> },
    Error { message: Option<String> },
    UpToDate,
}

/// The toast after `status`, or `None` to leave it alone. Announced raises it;
/// the rest only move a toast that's already up.
pub fn next_shown(current: Option<&Shown>, status: &Status) -> Option<Shown> {
    if let Status::Announced { version, reannounce, store_managed, auto_download, install_when_ready } = status {
        let version = version.clone()?;
        let same = current.is_some_and(|c| c.version == version);
        if same && !reannounce {
            let c = current?;
            if c.dismissed || c.phase != Phase::Failed {
                return None;
            }
        }
        return Some(Shown {
            phase: if *store_managed {
                Phase::Store
            } else if *auto_download {
                Phase::Downloading
            } else {
                Phase::Waiting
            },
            newer_after_press: *install_when_ready && if same { current.is_some_and(|c| c.newer_after_press) } else { current.is_some() },
            version,
            percent: None,
            message: None,
            dismissed: false,
        });
    }
    let current = current.filter(|c| !c.dismissed)?;
    let mut next = current.clone();
    match status {
        Status::Downloading { version, percent } => {
            next.version = version.clone().unwrap_or(next.version);
            next.percent = *percent;
            next.phase = Phase::Downloading;
        }
        Status::Downloaded { version } => {
            next.version = version.clone().unwrap_or(next.version);
            next.percent = None;
            next.phase = Phase::Ready;
            next.newer_after_press = false;
        }
        Status::Installing { version } => {
            next.version = version.clone().unwrap_or(next.version);
            next.percent = None;
            next.phase = Phase::Installing;
        }
        Status::Error { message } => {
            next.message = message.clone();
            next.phase = Phase::Failed;
            next.newer_after_press = false;
        }
        _ => return None,
    }
    Some(next)
}

pub const TITLE: &str = "New update available";
pub const UP_TO_DATE: &str = "Gryt is up to date";

/// The subtitle: plain text, then the underlined action if there is one.
pub fn subtitle(shown: &Shown) -> (String, Option<&'static str>) {
    match shown.phase {
        Phase::Store => ("Can take a day or two to reach the Store \u{b7} ".into(), Some("open the Microsoft Store")),
        Phase::Waiting => ("Automatic updates are off \u{b7} ".into(), Some("download now")),
        Phase::Downloading => {
            let doing = if shown.newer_after_press { "Getting the newer version first\u{2026}" } else { "Downloading\u{2026}" };
            (shown.percent.map_or(doing.to_string(), |p| format!("{doing} {p}%")), None)
        }
        Phase::Ready => ("Installs when you quit \u{b7} ".into(), Some("restart and update now")),
        Phase::Installing => ("Installing\u{2026} Gryt will restart on its own.".into(), None),
        Phase::Failed => ("Download failed \u{b7} ".into(), Some("try again")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn announced(version: &str) -> Status {
        Status::Announced { version: Some(version.into()), reannounce: false, store_managed: false, auto_download: true, install_when_ready: false }
    }

    #[test]
    fn announced_raises_and_the_rest_only_move_it() {
        assert_eq!(next_shown(None, &Status::Downloaded { version: None }), None);
        let up = next_shown(None, &announced("1.2.0")).unwrap();
        assert_eq!(up.phase, Phase::Downloading);
        assert_eq!(next_shown(Some(&up), &announced("1.2.0")), None, "a duplicate");
        let half = next_shown(Some(&up), &Status::Downloading { version: None, percent: Some(40) }).unwrap();
        assert_eq!(subtitle(&half).0, "Downloading\u{2026} 40%");
        let ready = next_shown(Some(&half), &Status::Downloaded { version: None }).unwrap();
        assert_eq!(subtitle(&ready), ("Installs when you quit \u{b7} ".into(), Some("restart and update now")));
    }

    #[test]
    fn a_dismissed_toast_stays_down_until_a_retry() {
        let mut up = next_shown(None, &announced("1.2.0")).unwrap();
        up.dismissed = true;
        assert_eq!(next_shown(Some(&up), &Status::Downloading { version: None, percent: Some(5) }), None);
        let failed = Shown { phase: Phase::Failed, dismissed: false, ..up.clone() };
        assert!(next_shown(Some(&failed), &announced("1.2.0")).is_some());
    }
}
