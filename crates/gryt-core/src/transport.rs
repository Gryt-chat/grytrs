//! The WebSocket underneath the session. Thin on purpose: it writes what the
//! session says to write and hands back what it read.
//!
//! No heartbeat timer. In Engine.IO v4 the server pings and the client answers,
//! so replying to a `2` is the whole of it.

use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio_tungstenite::tungstenite::Message;

use crate::session::{Action, Command, Event, Session};
use crate::socketio;
use crate::token_refresh::{refresh_delay_ms, token_expiry_ms, RETRY_DELAY_MS};

/// When to refresh this server's token next, from its expiry. NaN, from a token
/// with no `exp`, is now, as a browser timer reads it.
fn refresh_at(host: &str, token: Option<&str>) -> tokio::time::Instant {
    let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64);
    let delay = refresh_delay_ms(host, token.and_then(token_expiry_ms), now_ms);
    let delay = if delay.is_finite() { delay.max(0.0) } else { 0.0 };
    tokio::time::Instant::now() + std::time::Duration::from_millis(delay as u64)
}

#[derive(Debug)]
pub enum Error {
    Connect(String),
    Socket(String),
    Closed,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Connect(e) => write!(f, "could not connect: {e}"),
            Self::Socket(e) => write!(f, "socket: {e}"),
            Self::Closed => write!(f, "server closed the connection"),
        }
    }
}

impl std::error::Error for Error {}

/// Connects, runs the handshake, then carries frames both ways until the socket
/// closes or `on_event` returns false. `commands` lets another thread drive it.
pub async fn run(
    host: &str,
    secure: bool,
    session: &mut Session,
    commands: &mut UnboundedReceiver<Command>,
    mut on_event: impl FnMut(&Session, Event) -> bool,
) -> Result<(), Error> {
    let url = socketio::url(host, secure);
    let (stream, _) = tokio_tungstenite::connect_async(&url)
        .await
        .map_err(|e| Error::Connect(e.to_string()))?;
    let (mut write, mut read) = stream.split();

    // Asking for a member-list broadcast is what keeps presence current, and
    // the round trip gives the status line something true to say. The first
    // tick fires immediately, which is harmless before the tokens arrive
    // because `emit` answers None until then.
    let mut beat = tokio::time::interval(std::time::Duration::from_secs(25));
    beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    // Planned from the token's expiry and planned again whenever it changes,
    // as Gryt's `useSockets` does per server.
    let mut token_seen: Option<String> = session.access_token().map(String::from);
    let refresh = tokio::time::sleep_until(refresh_at(host, token_seen.as_deref()));
    tokio::pin!(refresh);

    let later = tokio::time::sleep(std::time::Duration::ZERO);
    tokio::pin!(later);
    let mut later_frame: Option<String> = None;
    let timer = tokio::time::sleep(std::time::Duration::ZERO);
    tokio::pin!(timer);
    let mut timer_set = false;

    let mut pending = session.start();
    loop {
        for action in pending.drain(..) {
            match action {
                Action::Send(frame) => write
                    .send(Message::Text(frame.into()))
                    .await
                    .map_err(|e| Error::Socket(e.to_string()))?,
                Action::Event(e) => {
                    if !on_event(session, e) {
                        let _ = write.close().await;
                        return Ok(());
                    }
                }
                Action::SendLater { delay_ms, frame } => {
                    later.as_mut().reset(tokio::time::Instant::now() + std::time::Duration::from_millis(delay_ms));
                    later_frame = Some(frame);
                }
                Action::CancelLater => later_frame = None,
                Action::Timer { delay_ms } => {
                    timer.as_mut().reset(tokio::time::Instant::now() + std::time::Duration::from_millis(delay_ms));
                    timer_set = true;
                }
            }
        }

        if session.access_token() != token_seen.as_deref() {
            token_seen = session.access_token().map(String::from);
            refresh.as_mut().reset(refresh_at(host, token_seen.as_deref()));
        }

        tokio::select! {
            incoming = read.next() => {
                let msg = match incoming {
                    Some(Ok(m)) => m,
                    Some(Err(e)) => return Err(Error::Socket(e.to_string())),
                    None => return Err(Error::Closed),
                };
                match msg {
                    Message::Text(t) => pending = session.on_frame(&t),
                    // Gryt sends no binary frames. Saying so beats ignoring them.
                    Message::Binary(_) => {
                        if !on_event(
                            session,
                            Event::Undecodable("a binary frame, which Gryt does not send".into()),
                        ) {
                            return Ok(());
                        }
                    }
                    Message::Close(_) => return Err(Error::Closed),
                    Message::Ping(p) => write
                        .send(Message::Pong(p))
                        .await
                        .map_err(|e| Error::Socket(e.to_string()))?,
                    Message::Pong(_) | Message::Frame(_) => {}
                }
            }
            command = commands.recv() => {
                // The sender going away is not a reason to drop the connection.
                if let Some(c) = command {
                    pending = session.apply(c).into_iter().collect();
                }
            }
            _ = &mut timer, if timer_set => {
                timer_set = false;
                pending = session.on_timer();
            }
            _ = &mut later, if later_frame.is_some() => {
                pending = later_frame.take().map(Action::Send).into_iter().collect();
            }
            _ = &mut refresh => {
                // Answered or not, look again later. An answer re-plans before this is due.
                refresh.as_mut().reset(tokio::time::Instant::now() + std::time::Duration::from_millis(RETRY_DELAY_MS as u64));
                pending = session.apply(Command::RefreshToken).into_iter().collect();
            }
            _ = beat.tick() => {
                pending = [Command::Heartbeat, Command::Ping]
                    .into_iter()
                    .filter_map(|c| session.apply(c))
                    .collect();
            }
        }
    }
}
