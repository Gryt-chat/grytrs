# The push relay in Rust

`crates/gryt-push`, a library and a `gryt-push` binary, ported from `packages/push` (TS, about
900 lines without tests). It's the service phones register with to get notifications: the
phone hands it an APNs or FCM device token and gets back a random capability, the Gryt server
posts that capability and a kind, and the relay asks Apple or Google to deliver it.

It's one of the two Gryt services anybody on the internet can POST to, and it holds the APNs
key and the Firebase service account that can put a notification on every phone with Gryt
installed. So it's review-required, and the port is held to the rules below.

## What has to stay the same

- **The public API.** `POST /v1/devices`, `POST /v1/push`, `DELETE /v1/push` and `GET /healthz`,
  with the same status codes, error codes and JSON bodies, checked in the same order. A Gryt
  server or a phone shouldn't be able to tell which relay it's talking to.
- **The database.** `push.db` in `DATA_DIR`, same tables and columns, so the Rust relay can
  open a file the TS one wrote and the other way round.
- **What goes to Apple and Google.** The same JWTs (ES256 for APNs, an RS256 assertion traded
  for an OAuth token for FCM), headers and payloads.
- **The limits.** Body size, the three rate limits, the idle cutoff, the same environment
  variables with the same defaults.
- **The metrics port.** `/metrics` and `/stats` on `METRICS_PORT`.

## Rules for this crate

- Keys never reach a log line or an error message. Not the PEM, not a JWT, not an access token,
  not a capability.
- No panics on anything a client or an upstream sends. No `unwrap` on input.
- Every read is bounded: request bodies at 8 KiB as bytes arrive, upstream replies at a fixed
  cap, every outbound call under a 10 s timeout.

## Slices

1. **The pieces.** Config, capabilities, the rate limiter, the fixed alert text and the store.
2. **The public port and the binary.** The four routes, the JSON reading, client addresses and
   forwarding headers, the body cap and timeouts. With no sender every platform answers 503, as
   TS does with no credentials.
3. **FCM.** The service-account assertion signed with `ring`, the token exchange and the
   HTTP v1 send, over a bounded copy of `gryt-server`'s HTTP/1.1 client (`fetch.rs`).
4. **APNs up to the wire, and the metrics port.** The ES256 provider token, the payload, the
   request headers and reading Apple's answer, behind `ApnsTransport`. `/metrics` and `/stats`
   on `METRICS_PORT`.
5. **The parity script.**
6. **The APNs send.** `ApnsTransport` over `h2` and the `tokio-rustls` already in the tree: ALPN
   `h2`, one connection per origin kept open, made again after GOAWAY or an error, 10 s to
   connect and 10 s for the answer, replies capped at 64 KiB.

All six are written.

## HTTP/2

Apple's provider API is HTTP/2 only, and nothing in the tree spoke it. Sivert decided on
2026-11-26 (GRYT-2335) to add [`h2`](https://crates.io/crates/h2) 0.4.19 rather than write
HTTP/2 ourselves. It's the crate hyper uses for HTTP/2, about 22,000 lines, and it brought two
more new crates into `Cargo.lock`:

| Crate | Version | What for |
|---|---|---|
| `h2` | 0.4.19 | HTTP/2 framing, HPACK, streams |
| `tokio-util` | 0.7.x, features `codec` and `io` | the frame codec |
| `fnv` | 1.0.7 | a hash map for HPACK |

The rest of h2's dependencies were in the tree already. FCM still goes over the HTTP/1.1
client, a new TLS connection per push where Node's `fetch` reuses one (GRYT-2358).

## How parity is checked

`scripts/push-parity.mjs` runs both relays side by side, each against its own fake Google and its own fake HTTP/2 Apple. No
real credentials go anywhere: the script makes a throwaway RSA service account and a P-256 APNs
key. The fakes are reached through `PUSH_FCM_TOKEN_URL`, `PUSH_FCM_ORIGIN` and `PUSH_APNS_ORIGIN`, which only the script sets. Only a debug build
reads them, and a release build refuses to start with them set. The TS relay runs through a
small launcher that passes those URLs to `FcmSender` and `ApnsSender`, since its `index.ts` doesn't read them.

The driver sends both relays the same raw bytes, 204 cases with the hostile ones included: odd
and oversized JSON (3,000 levels deep, lone surrogates, `1e999`, duplicate keys, a BOM, broken
UTF-8), wrong types, half-closed requests, bad and repeated `Authorization` headers, forged and repeated forwarding
headers, chunked bodies over the cap, unknown and dead capabilities, and every rate limit run to
the end. It compares the status, headers and body each relay answered with, every request each
fake got (JWTs decoded, signatures checked against the test keys), the metrics port, and the two
databases. Then each relay opens the other's database and serves the other's capabilities. A
run passes with 0 diffs.

The fake Google picks its answer from the device token (dead, a 400 naming the registration
token, a 500 with HTML, a 401, `null`, odd `details`, a 403 with `UNREGISTERED`, no answer for
11 s), so every branch of reading Google's reply gets hit. The fake Apple does the same for iOS: 200,
410 and 400 for a dead token, 403 for a bad provider token, 429, a 500 with junk, `null`, a
dropped connection, and no answer for 11 s. It counts the connections each relay opened, and
which provider token each request carried, so reuse and reconnects are compared too.

Left out of the diff on purpose: `date`, `connection` and `keep-alive`, and framing (Node
sometimes sends chunked where hyper sends `content-length`; the bodies are compared after
de-chunking). Not compared: the 10 s request timeout, which headers and body share as in Node
(Node only checks it every 30 s), and log lines.

### Where the Rust relay differs on purpose

- A malformed `FCM_SERVICE_ACCOUNT` stops both at boot, but TS prints part of the file, key
  included (GRYT-2333). Rust says only that it isn't valid JSON.
- A request target `new URL` can't resolve, such as `//`, on the metrics port kills the TS
  process (GRYT-2334). Rust answers 400.
- Upstream replies are read up to 64 KiB. Keys must be PKCS#8 PEM, which is what Apple and
  Google issue; Node also takes SEC1 and PKCS#1.
- A client that half-closes after sending gets its answer. TS answers register and unregister
  but drops the answer to a push, which still goes out (GRYT-2362).
- On SIGTERM, requests in flight are dropped; Node lets them finish.

### TS behaviour copied as it is

- A dead token is deleted on both platforms (GRYT-2352).
- With `TRUST_PROXY=true` and no `TRUSTED_PROXIES`, any caller picks its own rate-limit key
  through `cf-connecting-ip` or `x-forwarded-for` (GRYT-2353).
- Pushes in flight each refresh the FCM token, with no single-flight (GRYT-2354).
- A 403 from Apple doesn't renew the provider token; it's renewed after 45 minutes either way
  (GRYT-2357).
