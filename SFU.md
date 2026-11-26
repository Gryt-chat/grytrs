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
   the alone-in-a-call timer). **Done**, apart from virtual voice.
3. The UDP audio relay: sessions offered in `room_joined`, sealing, replay and rate limits,
   `audio_senders` and `webrtc_audio_wanted`. **Done.** It runs when `AUDIO_UDP_PORT` and
   `ICE_ADVERTISE_IP` are set; with no WebTransport, the offer's `urls`, `certHash` and
   `ticket` are empty.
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
   aren't written: they describe goroutines and the GC, and the Rust process has neither. No
   gzip for scrapers that ask for it.

## Not in these slices

WebRTC (web and phone video), WebTransport audio, the `/audio-ws` fallback, and virtual voice
(the bridge's way into a room, GRYT-2320). They need new
dependencies (QUIC, WebRTC), so they wait on a decision. Until then a room with web or phone
members needs the Go SFU.
