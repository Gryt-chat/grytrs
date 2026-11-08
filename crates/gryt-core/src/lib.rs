//! Gryt's shared client logic in Rust. Stage 1 of the POC: identity, the
//! protocol the server speaks, the join handshake, and a WebSocket under it.
//! No UI, no MLS.

pub mod identity;
pub mod protocol;
pub mod session;
pub mod socketio;
pub mod transport;
