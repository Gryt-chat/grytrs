use gryt_core::session::{Command, Event, Session};
use gryt_core::transport::{self, MlsChannels, Push, Request};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::sync::Notify;

/// `RECONNECT_ATTEMPTS` in `useSockets`.
pub const RECONNECT_ATTEMPTS: u32 = 15;

/// What one connection's events said about how it ended.
#[derive(Default)]
pub struct Attempt {
    pub came_up: bool,
    pub refused: bool,
    pub rejoin: bool,
}

pub struct Dropped<'a> {
    pub error: &'a transport::Error,
    pub misses: u32,
    pub backoff: u64,
    pub gave_up: bool,
    pub came_up: bool,
}

/// What the app does around the loop. Events go to `run`'s `on_event`.
pub trait Host {
    /// Asked before each connection; true ends the loop.
    fn closing(&mut self) -> bool;
    /// A fresh session for the next connection, since tokens belong to one connection.
    fn session(&mut self) -> Session;
    fn dropped(&mut self, d: Dropped<'_>);
    /// Trying again after a refusal or after giving up.
    fn connecting(&mut self);
}

/// Keeps one server connected. socket.io's numbers in `useSockets`: the wait
/// doubles to 10s, and 15 misses in a row is giving up until `nudge`.
pub async fn run(
    host: &str,
    secure: bool,
    commands: &mut UnboundedReceiver<Command>,
    mls_requests: &mut UnboundedReceiver<Request>,
    mls_pushes: Option<UnboundedSender<Push>>,
    nudge: &Notify,
    app: &mut impl Host,
    mut on_event: impl FnMut(&Session, Event, &mut Attempt) -> bool,
) {
    let mut backoff = 1u64;
    let mut misses = 0u32;
    loop {
        if app.closing() {
            return;
        }
        let mut at = Attempt::default();
        let mut session = app.session();
        let channels = mls_pushes.clone().map(|pushes| MlsChannels { requests: &mut *mls_requests, pushes });
        let result = transport::run_with_mls(host, secure, &mut session, commands, channels, |s, event| on_event(s, event, &mut at)).await;
        match result {
            // A refused identity waits for Retry, which asks again and is refused again
            // until the block is lifted. Any other false is this client closing.
            Ok(()) if at.refused => {
                nudge.notified().await;
                app.connecting();
            }
            Ok(()) if at.rejoin => {}
            Ok(()) => return,
            Err(e) => {
                if at.came_up {
                    misses = 0;
                    backoff = 1;
                }
                misses += 1;
                let gave_up = misses >= RECONNECT_ATTEMPTS;
                println!("connect  {host} miss {misses}{}: {e}", if gave_up { ", gave up" } else { "" });
                app.dropped(Dropped { error: &e, misses, backoff, gave_up, came_up: at.came_up });
                // Whichever comes first: the backoff running out, or
                // somebody pressing Try now. Having given up, only the latter.
                if gave_up {
                    tokio::select! {
                        _ = nudge.notified() => {}
                        _ = transport::refuse_while_down(mls_requests) => {}
                    }
                    app.connecting();
                    misses = 0;
                    backoff = 1;
                    continue;
                }
                tokio::select! {
                    _ = tokio::time::sleep(std::time::Duration::from_secs(backoff)) => {}
                    _ = nudge.notified() => {}
                    _ = transport::refuse_while_down(mls_requests) => {}
                }
                backoff = (backoff * 2).min(10);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryt_core::identity::{Identity, SELF_ISSUER};
    use std::sync::Arc;

    struct Counting {
        nudge: Arc<Notify>,
        drops: Vec<(u32, u64, bool)>,
        connecting: usize,
    }

    impl Host for Counting {
        fn closing(&mut self) -> bool {
            self.drops.len() >= RECONNECT_ATTEMPTS as usize + 2
        }
        fn session(&mut self) -> Session {
            Session::new(Identity::from_secret(&[7u8; 32], SELF_ISSUER).unwrap(), "t", "127.0.0.1:5769")
        }
        fn dropped(&mut self, d: Dropped<'_>) {
            self.drops.push((d.misses, d.backoff, d.gave_up));
            // Skips the wait, so the test runs in milliseconds.
            self.nudge.notify_one();
        }
        fn connecting(&mut self) {
            self.connecting += 1;
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn backs_off_gives_up_and_starts_over_on_a_nudge() {
        let nudge = Arc::new(Notify::new());
        let mut app = Counting { nudge: nudge.clone(), drops: vec![], connecting: 0 };
        let (_tx, mut commands) = tokio::sync::mpsc::unbounded_channel();
        let (_mtx, mut mls) = tokio::sync::mpsc::unbounded_channel();
        // Nothing listens on this port, so every connection fails.
        run("127.0.0.1:5769", false, &mut commands, &mut mls, None, &nudge, &mut app, |_, _, _| true).await;
        let backoffs: Vec<u64> = app.drops.iter().map(|d| d.1).collect();
        assert_eq!(&backoffs[..6], &[1, 2, 4, 8, 10, 10]);
        assert_eq!(app.drops[14], (15, 10, true));
        assert!(app.drops[..14].iter().all(|d| !d.2));
        assert_eq!(app.drops[15], (1, 1, false));
        assert_eq!(app.drops[16], (2, 2, false));
        assert_eq!(app.connecting, 1);
    }
}
