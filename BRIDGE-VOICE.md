# Discord bridge voice in Rust

Sivert decided on 2026-11-27 (GRYT-2320) that the Rust server's Discord bridge gets voice, built
here, with no Discord voice crate. The TS bridge does it in `src/discord/voice.ts` and `gain.ts`
with `@discordjs/voice`, `@snazzah/davey` for DAVE and Opus from `@gryt/voice`'s WASM build.
This is how it gets ported, one small PR per piece.

## What has to stay the same

- **What the SFU sees.** `virtual_voice_join` and `virtual_voice_leave` on the control
  connection, and the binary frames that carry a virtual member's datagrams both ways, as the
  Go SFU has them (`handler_virtual.go`). The Rust SFU and the Go one take the same frames.
- **What Discord sees.** The voice gateway (v8), UDP IP discovery, an RTP transport mode Discord
  still accepts (`aead_aes256_gcm_rtpsize`, `aead_xchacha20_poly1305_rtpsize`) and DAVE, as
  Discord's public docs describe them and as `@discordjs/voice` speaks them.
- **What people hear.** The same floor (one Gryt speaker into Discord at a time, 400 ms hold),
  the same leveller and gate as `gain.ts`, and the same own-transport datagrams into the room.

## How it's checked

Real Discord can't be reached from the test machine, so a fake Discord voice endpoint does it:
a voice gateway and a UDP socket written from Discord's docs. `@discordjs/voice` and the Rust
client both run against it, and what each sends and hears is compared. The SFU half is checked
the way the rest of the SFU was: the same scripted server against the Go SFU and the Rust one,
every message and relayed packet diffed. Opus is checked against the WASM build's own packets.

## Pieces

1. This plan.
2. **Virtual voice in the Rust SFU.** `virtual_voice_join` / `_leave`, frames op 1 (into the
   room) and op 2 (out of it, sender's user id in front), virtual members who don't hear each
   other, the senders map naming them, and all of them leaving with the server's connection.
   Checked side by side with the Go SFU.
3. **Opus.** libopus 1.5.2 built from source with `cc`, from the tarball and hash
   `packages/voice/native/opus/` pins, behind a small safe encoder and decoder. Checked against
   packets the WASM build makes from the same signal.
4. **The Discord voice connection.** The voice gateway (hello, identify, ready, select protocol,
   session description, speaking, heartbeats with `seq_ack`, resume), IP discovery and RTP with
   the transport encryption. Checked with the fake endpoint, `@discordjs/voice` with DAVE off
   against the Rust client.
5. **The server's half of virtual voice and the leveller.** `virtualVoiceJoin`,
   `sendVirtualAudio` and the audio handler in `sfu.rs`, and `gain.rs` (`levelFrame`, `Gate`,
   `Leveller`) on the Opus from piece 3. Checked against the TS functions on the same input.
6. **DAVE.** The MLS group on openmls (ciphersuite 2, external sender, key packages,
   proposals, commit and welcome, the transition ops 21 to 31), the per-sender key ratchet and
   the frame cipher (AES-128-GCM with the truncated nonce and tag, the `0xFAFA` trailer).
   Checked with the fake endpoint running its own MLS group, against `@snazzah/davey`.
7. **The room wiring.** `voice.ts` itself: picking the busiest matched channel, joining and
   moving, the people map, the floor, the 3 s reconcile and the voice-state dispatches.
   Checked end to end: the TS server and the Rust one against the fake Discord, a Gryt voice
   client in the room, what each side hears compared.

Pieces 6 and 7 go after the first five, and have their own task.
