//! Routes each socket event to its handler, as `server/src/socket/index.ts` does.

use serde_json::Value;

use crate::http::State;
use crate::join;
use crate::socket::{Conn, Handler};

impl Handler for State {
    async fn event(&self, conn: &Conn, name: &str, args: Vec<Value>) {
        let payload = args.into_iter().next().unwrap_or(Value::Null);
        match name {
            "server:join" => join::join(self, conn, &payload),
            // socket.io drops an event nobody listens for, and so do we.
            _ => {}
        }
    }
}
