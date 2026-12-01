# The SFU in Rust

Sivert decided on 2026-11-26 to port what the Rust client, server and SFU need for daily use
first (GRYT-2323). This is the SFU half: `crates/gryt-sfu`, a library and a `gryt-sfu` binary,
ported from `packages/sfu` (Go, about 6,100 lines) slice by slice.

## What has to stay the same

- **The wire.** The client and control WebSockets keep the flat `{"event","data"}` envelope
  with `data` as a JSON string, the same event names and payloads, and the same ports and
  environment variables. The Gryt server and the clients shouldn't be able to tell which SFU
  they're talking to.
- **The join token.** v1 and v2 tokens checked exactly as `internal/auth/clienttoken.go`,
  against the secret each server registered with.
- **The own transports.** The UDP audio datagrams and the own video transport, byte for byte,
  since `gryt-voice` and the Rust client's `video_link` speak them already.

## How it's checked

Side by side with the Go SFU: the same scripted server and clients against both, the answers
and the relayed packets compared.

## Slices

1. The crate, config from the environment, the join token, `/health` with the UDP readiness
   probe, and the plain-HTTP answers on both ports. **Done.**
2. Signalling: the control WebSocket (`server_register`, `sync_request`, `disconnect_user`,
   `user_audio_control`, `user_hidden_peers`, `user_capabilities`, keep-alives) and the client
   WebSocket (`client_join` → `room_joined`, `peer_joined` and `peer_left`, `still_here`,
   the alone-in-a-call timer). **Done.** Virtual voice too (`virtual_voice.rs`): the members a
   Gryt server speaks for, such as the Discord bridge's, and their binary frames.
3. The UDP audio relay: sessions offered in `room_joined`, sealing, replay and rate limits,
   `audio_senders` and `webrtc_audio_wanted`. **Done.** It runs when `AUDIO_UDP_PORT` and
   `ICE_ADVERTISE_IP` are set; with no WebTransport, the offer's `urls`, `certHash` and
   `ticket` are empty. A member whose live claims lack `speak` is dropped, as Go does
   (GRYT-2569).
4. Video on the own transport: pieces, keyframe and resend requests, temporal layers and
   `video_senders`, on with `VIDEO_TRANSPORT`. **Done.** `video_demand` is WebRTC's, so it
   waits with WebRTC. A video change sends `webrtc_audio_wanted` from the video sessions, as Go
   does (GRYT-2324).
5. Metrics: the `/metrics` listener on `SFU_METRICS_PORT` / `SFU_METRICS_HOST` (0 turns it
   off), with `gryt_sfu_rooms_active` and `gryt_sfu_peers_active` (synced every 15 s),
   `gryt_sfu_websocket_connections_active`, `gryt_sfu_websocket_ping_timeouts_total`,
   `gryt_sfu_ingress_bytes_total` and `gryt_sfu_egress_bytes_total` by `server_id` (audio and
   video datagrams), and `promhttp_metric_handler_*`. **Done.** Not ported:
   `gryt_sfu_tracks_active` and `gryt_sfu_tracks_refused_total` count WebRTC tracks and arrive
   with WebRTC. Like `gryt-server`, Go's runtime and process collectors (`go_*`, `process_*`)
   aren't written: they describe goroutines and the GC, and the Rust process has neither.
   A scraper that sends `Accept-Encoding: gzip` gets a gzipped body, negotiated as promhttp does.

6. WebTransport, decided 2026-11-27 (GRYT-2325): every client moves to Gryt's own transports
   over QUIC, and WebRTC goes away rather than being ported. Browsers can't send plain UDP, so
   they reach the hubs over WebTransport, as on Go (`server.go`, `cert.go`, `tickets.go`,
   `websocket.go`). `quinn`, `h3`, `h3-quinn`, `h3-datagram` and `h3-webtransport` are the
   approved new dependencies. In small PRs, in this order:
   1. **Cert and listener.** A self-signed ECDSA P-256 certificate, valid 13 days and made anew
      after 6, written with `ring` (no certificate crate), whose base64 SHA-256 is the offer's
      `certHash`. One QUIC endpoint on `AUDIO_TRANSPORT_PORT` (4433, 0 turns it off) speaking
      HTTP/3 with WebTransport and datagrams on. As on Go, the transport needs
      `ICE_ADVERTISE_IP`, and the UDP listener (`AUDIO_UDP_PORT`) only runs beside it. **Done.**
   2. **Sessions and hub.** One-use tickets (32 random bytes, 30 s), issued in `room_joined`;
      `CONNECT /audio?ticket=…` joins the audio hub, the same one UDP sessions join, so a
      browser and a native client hear each other. Datagrams in are forwarded as-is; datagrams
      out carry the 4-byte sender id in front, as on UDP after unsealing. The offer then
      carries real `urls` (`https://<ip>:<port>/audio`), `certHash` and `ticket`. **Done.**
   3. **`/audio-ws` fallback.** The same packets as binary WebSocket messages on the public
      port, for networks that block UDP: the ticket from the offer, a 20-packet queue that
      drops when the socket is behind, a 2 s write deadline. **Done.**
   4. **Video over WebTransport.** Go already has it: `CONNECT /video?ticket=…` with its own
      tickets joins the video hub, the same one UDP video joins, and carries pieces (version 2)
      and keyframe, resend and layer requests (version 3) unchanged. The offer's `video` gets
      `urls` and `ticket`. This is what the Electron and web client's own video (GRYT-2261)
      builds on. It has no WebSocket fallback on Go either; that's open in GRYT-2132. **Done.**
   5. **Native clients on the same endpoint, later.** The listener picks a handler by the
      connection's ALPN. `h3` is WebTransport. A second ALPN for the Rust client over `quinn`
      can sit beside it on the same port and cert, with the ticket as its first message and
      plain QUIC datagrams after, joining the same hubs. Not built until a client needs it:
      until then native clients keep the sealed UDP sessions.

## Not in these slices

WebRTC: it goes away with the move above, so it isn't ported. Until the clients move, a room
with WebRTC video members needs the Go SFU.

## Video control datagrams

A viewer's requests to the video hub are 16 bytes and more, starting with version 3:
`[3, type, track, count, sender u32, eight bytes]`, `sender` being the video id of the member asked
about. What the SFU itself sends a member has sender id 0 in front, where a forwarded piece has the
sender's id.

| Type | Viewer to SFU | What happens |
|---|---|---|
| 1 KEYFRAME | count 0 | Passed to the sender as it came, one per sender and track in 300 ms |
| 2 RESEND | count pairs of frame u16, piece u16 after the header, at most 32 | The kept pieces go back to the viewer |
| 3 LAYERS | byte 8 the top temporal layer, `0xff` all, `0xfe` none | Pieces above it aren't forwarded to this viewer |
| 4 DEMAND | count 0; bytes 8 to 15 below, and maybe 16 to 19 | Summed with the sender's other viewers and passed to the sender |
| 5 CODECS | count 0; byte 8 the codecs it decodes besides H.264, bit 0 HEVC | Joined with the sender's other viewers and passed to the sender |

A demand says what one viewer draws and how the stream reaches it (GRYT-2388, GRYT-2414). The
browser engine in `@gryt/voice` and the Rust client send and read the same bytes.

| Byte | Field |
|---|---|
| 8–9, 10–11, 12–13 | Width, height and fps drawn, u16 each. All three 0: not drawn. `0xffff`: no limit |
| 14 | Share of pieces asked for again over the last second, out of 255 |
| 15 | Queueing delay in 4 ms steps: how far frames arrive behind the quickest one seen lately. 0 if unknown |
| 16–19 | Optional, u32: kbit/s of this stream received over the last 100 ms or more. Left off when unknown |

A viewer sends one when what it draws changes, and once a second while it draws. The SFU keeps each
viewer's latest per sender and track, and takes at most one per viewer and track in 100 ms. Each
time it takes one, and each time a viewer leaves the hub, the sender gets
`[0, 0, 0, 0, 3, 4, track, watchers, rate u32, width, height, fps, loss, delay]`. That's 20 bytes: how
many viewers draw it, the largest width, height and fps among them, the worst loss and delay, and
the lowest rate among those that sent one (0 if none did). A demand of 16 bytes, from a viewer older
than the rate, counts as one without it. A sender older than it reads that u32 as the zero it was.
With 0 watchers the rest is 0, and the sender can pause. The Go SFU drops type 4 as malformed.

A viewer that decodes more than H.264 sends CODECS with each demand, just before it. The sender
gets `[0, 0, 0, 0, 3, 5, track, 0, 0, 0, 0, 0, codecs, 0, 0, 0, 0, 0, 0, 0]`, 20 bytes like a demand's,
where `codecs` has a bit set only when every viewer drawing the track sent it. A viewer that never
sends CODECS, an older client or the browser, counts as H.264 only, so the sender falls back to H.264
as soon as its demand arrives. The SFU sends it with every demand it takes, so a lost one is made
good within a second, when a viewer's CODECS arrives (at most one per viewer and track in 100 ms; one
inside that is kept and goes out with the next demand), and when a viewer leaving changes it. With
nobody drawing, the last answer stands. A piece of an HEVC frame carries codec 6. The Go SFU drops
type 5 as malformed, so a sender there stays on H.264.
