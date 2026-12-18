# Choosing dependencies here

Gryt's rule is to keep them few and build what we reasonably can ourselves. This
repository adds one test to it, which came out of picking a Socket.IO client:

**If Gryt doesn't use it, we don't take a library that carries it.**

The size of a crate's feature list is not the point. The point is how much of it
is on the path our code takes, because that is what we end up debugging at two in
the morning.

## The worked example

`rust_socketio` implements the whole Socket.IO protocol: the long-polling
transport, the upgrade from polling to WebSocket, binary attachments, ack
callbacks, namespaces.

Gryt uses none of that. The server is socket.io 4.8.3, every client connects with
`transports: ["websocket"]`, no handler takes an ack callback, and no payload is
binary. Strip it to what Gryt actually speaks and the protocol is seven lines of
text on the wire.

So `socketio.rs` is ours, about 200 lines, and it needs **no dependency at all**
beyond the `serde_json` already present. The packet types we do not implement are
rejected by name, so if the server ever starts sending one the error says which
instead of a payload being quietly misread.

## Where the line is

We did not hand-roll the WebSocket underneath it, and that is the same rule
pointing the other way.

RFC 6455 framing has masking, fragmentation, frame validation and a close
handshake. Those are fiddly in the way that produces rare bugs, getting masking
wrong is a security problem rather than a correctness one, and a TLS stack is
needed regardless — so something is coming in either way. `tokio-tungstenite`
does that and little else.

So the question is not "is this library mature", because `rust_socketio` is
maintained and fine. It is:

- How much of this crate is on our path?
- Is the part we need small enough to read?
- If it breaks at two in the morning, do we own the fix?

Two yeses and a small surface means we write it.

## Features are part of the decision

A dependency is taken at a specific feature set, not wholesale. `default-features
= false` and then adding back what is used is the normal case here, not an
optimisation. `p256` is taken with `ecdsa` only, not its `jwk` or `pem` helpers,
because the JWK shape we need is four fields written by hand.

## This should move

Once this stops being a POC, this belongs in the superproject's `CLAUDE.md`
beside the existing dependency rule rather than living only here.
