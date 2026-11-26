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
   the alone-in-a-call timer). **Done**, apart from virtual voice, which comes with audio.
3. The UDP audio relay: tickets, sealing, rate limits and `audio_senders`.
4. Video on the own transport: pieces, demand, layers and `video_senders`.
5. Metrics and the rest of `cmd/sfu`.

## Not in these slices

WebRTC (web and phone video), WebTransport audio, and the `/audio-ws` fallback. They need new
dependencies (QUIC, WebRTC), so they wait on a decision. Until then a room with web or phone
members needs the Go SFU.
