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
            }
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
            _ = beat.tick() => {
                pending = [Command::Heartbeat, Command::Ping]
                    .into_iter()
                    .filter_map(|c| session.apply(c))
                    .collect();
            }
        }
    }
}
