# Gryt's own transport on every platform

Sivert's goal, 2026-11-27: every Gryt platform carries Gryt's own voice and video, and WebRTC goes
away. Native apps (the Rust client, Electron's helper, iOS and Android) stay on Gryt's sealed UDP.
Browsers can't send plain UDP, so they use WebTransport, and only as a pipe for the same packets.
This page says where each platform is today, what each one needs, what's decided, and the order of
work. Read from `origin/main` of `voice`, `client`, `mobile`, `sfu` and this repo on 2026-11-27.

Epic: GRYT-2379 in Vikunja, one child task per piece below.

## Why not QUIC for native

The plan used to move native clients to QUIC too. [QUIC-BENCH.md](QUIC-BENCH.md) measured it
against sealed UDP, and Sivert decided against it on 2026-11-27. With quinn's defaults, audio next
to a screen share on an 8 Mbit/s uplink arrived 751 ms late and lost about half its packets. Sealed
UDP did 95 ms and 3%. Tuned to keep up, QUIC gives up its congestion control and costs 17% more
bytes and 38% more CPU per audio packet.

What QUIC had that we didn't goes into our own layer instead. The first piece is finding a muted
listener again after a network change (GRYT-2425). Cancelled: GRYT-2380 to 2386 (native QUIC and
the Rust network layer under the C engine) and GRYT-2401 (retiring sealed UDP).

## Where things stand

| Platform | Audio today | Video today | Target |
|---|---|---|---|
| Web app (Chrome, Edge, Firefox) | Stable: WebRTC. Beta: WebTransport datagrams with WASM Opus, `/audio-ws` when UDP is blocked | WebRTC (Pion on the SFU) | WebTransport for audio and video, WebSocket when UDP is blocked |
| Web app (Safari) | WebRTC | WebRTC | WebSocket fallback for both |
| Electron, Windows and Linux | Same as the web app | WebRTC | Probably the native helper on sealed UDP (open question 2) |
| Electron, macOS | Stable: WebRTC. Beta: the native engine in `gryt-voice`, sealed UDP. The App Store build can't ship the helper and uses WebTransport | WebRTC | Native engine on sealed UDP |
| iOS | WebRTC through `react-native-webrtc`. TestFlight builds set `EXPO_PUBLIC_GRYT_NATIVE_AUDIO=1` and get the native engine on sealed UDP | WebRTC | Native engine on sealed UDP, video through VideoToolbox |
| Android | WebRTC only. `@gryt/voice` has no Android module (`expo-module.config.json` lists `apple`) | WebRTC | Native engine on sealed UDP, video through MediaCodec |
| Rust client, macOS | `gryt-voice` helper, sealed UDP | Own video on sealed UDP (`video_link.rs`), `/video-ws` when UDP is blocked, VideoToolbox H.264 | Stays as it is |
| Rust client, Windows | Same helper; the C engine builds on Windows | Same, Media Foundation H.264 (`h264.rs`) | Stays as it is |
| Rust client, Linux | Helper builds on Linux | None: `video_*_off.rs` stubs | A Linux encoder later |
| Go SFU (production) | WebRTC, WebTransport `/audio`, sealed UDP (`AUDIO_UDP_PORT`), `/audio-ws` | WebRTC, WebTransport `/video` and sealed UDP with `VIDEO_TRANSPORT` | Frozen; the Rust SFU replaces it |
| Rust SFU (`crates/gryt-sfu`) | Sealed UDP, WebTransport `/audio`, `/audio-ws` | Sealed UDP, WebTransport `/video`, `/video-ws` | Everything Go does, without Pion |

Some details the plan depends on:

- The wire is already shared. Every own-transport client sends the same 8-byte audio header
  (`voice/src/transport/packet.ts`) and the same 16-byte video piece header (`sfu/internal/audiotransport/limits.go`).
  Only the envelope differs: a WebTransport datagram, a WebSocket message, or a sealed UDP datagram
  (`seal.h`, `video_seal.rs`, `seal.go`: session u32, counter u32, ChaCha20-Poly1305).
  All three end in the same hub, through the same `datagramSender` / `Out`.
- Own-transport web clients still keep an `RTCPeerConnection`. It carries video, and it carries an
  audio copy while `webrtc_audio_wanted` says somebody in the room has no transport session.
- Nobody has congestion control on own video yet. GRYT-2132 listed it with the video WebSocket
  fallback and viewer demand. That task is closed, but none of the three is in the code.
- Every native audio frame is 2.5 ms (`GV_FRAME 120`), so 400 packets a second each way. That's fine
  on a desktop and a battery question on a phone.

## Per platform

### Rust SFU

The Go SFU is frozen as of 2026-11-27. New SFU work goes into the Rust SFU, which then replaces Go.

Changes: a `/video-ws` fallback like `/audio-ws`. Pass each viewer's top layer and loss reports to
the sender. The Rust SFU never gets Pion, the ICE guard, `video_demand`, port 3478 or the WebRTC UDP
range.

Reuse: `hub.rs`, tickets, `cert.rs`, `wt.rs`, the video hub's resend and layer code.

Risks: production runs Go until the Rust SFU is at parity. SFU changes get read line by line, so
each piece is its own small PR.

### Web app and Electron renderer

Changes: own video in `@gryt/voice` (GRYT-2261): WebCodecs encode and decode, the video piece format,
keyframe and resend requests on `/video`, `/video-ws` when UDP is blocked. Then make own audio and
own video the default in stable, and stop creating the `RTCPeerConnection`.

Reuse: `src/transport/session.ts` (dialling, cert pinning, the WebSocket fallback), the audio worklets,
the `gryt.ownAudioTransport` switch pattern in `client/src/packages/webRTC/src/adapters/voiceConfig.ts`.

Risks:
- Congestion control. QUIC limits what Chrome puts on the wire, but it doesn't tell the encoder to
  slow down. The sender has to lower its bitrate from what viewers report (open question 1).
- UDP blocked. GRYT-1913: CI runners already time out on QUIC and fall back. Video over TCP will
  stall on loss; that's the cost of the fallback.
- Safari. It has had WebTransport for a short time at most and it isn't tested here. The WebSocket
  fallback covers it either way.

### Electron, native engine

Changes: none to the transport. If open question 2 lands on the helper, it also runs on Windows and
Linux, which `build-helper.mjs` already builds for.

Reuse: `electron/voiceHelper.ts`, `desktopNativeVoice.ts`, the helper's line protocol.

Risks: the App Store build can't ship a helper, so it keeps the renderer path. That's two audio
paths on the Mac until that changes.

### Phones

Changes, iOS: the native engine becomes the default and `react-native-webrtc` audio goes. Android:
an Expo module for the C engine (JNI and AAudio through miniaudio), the same as
`ios/GrytVoiceModule.swift`. Then video on both: hardware encode and decode (VideoToolbox,
MediaCodec) in the native module, over the engine's sealed UDP, drawn into a native view.

Reuse: the C engine, `GrytVoiceModule.swift`, the video piece format and reassembly from
`video_assembly.rs` (as reference for a C or Rust copy).

Risks:
- Battery. 400 packets a second keeps the radio awake. Measure before shipping; 10 ms frames on
  cellular is the obvious lever.
- Background. iOS keeps the app running while the audio session is active, so a call survives
  being backgrounded. Android needs a foreground service.
- Switching between Wi-Fi and cellular. The SFU moves a session to a new address when a sealed
  packet with a newer counter comes from there. A muted listener sends a sealed keep-alive every
  2 s, and right away when its local address changes (GRYT-2425).
- Phone video is the biggest piece in this plan. Screen share from a phone (ReplayKit, MediaProjection)
  is bigger still.

### Rust client

Changes: none to the transport. `video_link.rs` gets the same keep-alive as the C engine
(GRYT-2425). Linux video needs an encoder later, which is out of scope here.

## Decisions

Decided by Sivert on 2026-11-27:

- **Native transport:** sealed UDP. No QUIC in the C engine or the Rust client.
- **Which SFU leads:** the Rust SFU. Go is frozen and gets replaced.
- **Phone video:** watching first, then camera, then screen share.
- **Android:** build the native engine's Android module before phone video. The Android NDK is
  approved for the voice build.
- **UDP blocked:** a WebSocket fallback for audio and video on every platform, Safari included.
- **Sealed UDP:** stays, since it's the native transport.

Still open:

1. **Congestion control.** Viewers report loss and delay and the sender sets its bitrate, written
   once per language. Audio and video stay on separate sessions so a keyframe burst can't delay
   voice.
2. **Electron audio on Windows and Linux.** The `gryt-voice` helper everywhere, or WebTransport in
   the renderer. Sivert leans toward the helper, so every desktop uses the same engine as the phone.
   Not final.
3. **Old app versions at the cut.** A minimum version from the server (GRYT-1832) once stable has
   shipped the own transports as default for a few releases, or keep WebRTC in the SFU
   indefinitely. Recommended: minimum version.

The transport needs no new dependencies. The rest is the OS: WebCodecs, WebTransport, VideoToolbox,
MediaCodec.

## Order of work

Each line is one PR-sized piece and one child task of the epic, in order. Pieces in the same step
can run side by side.

**Step 1: native follows a network change**

1. GRYT-2425: the C engine, the Rust SFU and `gryt-core`: a sealed keep-alive, and a session moves
   only on a newer counter.

**Step 2: video in the browser and congestion control**

2. GRYT-2261: voice: own video send and receive over WebTransport.
3. GRYT-2387: Rust SFU: `/video-ws` fallback.
4. GRYT-2388: Rust SFU: viewer reports and top layer passed to the sender.
5. GRYT-2389: voice and client-rs: the sender's bitrate follows the reports.
6. GRYT-2390: client: `gryt.ownVideoTransport` beta switch, on in beta.

**Step 3: phones**

7. GRYT-2391: voice: Android Expo module for the engine.
8. GRYT-2392: mobile: native engine on by default on iOS and Android in beta; foreground service on Android.
9. GRYT-2393: voice and mobile: phone video receive (decode and draw).
10. GRYT-2394: voice and mobile: phone camera send.
11. GRYT-2395: voice and mobile: phone screen share.

**Step 4: defaults, then WebRTC out**

12. GRYT-2396: client: own audio and video default in stable for web and Electron.
13. GRYT-2397: mobile: own transports default in stable.
14. GRYT-2398: server and SFU: minimum client version (GRYT-1832).
15. GRYT-2399: voice: remove WebRTC from `@gryt/voice` (web, then native, and `react-native-webrtc` from mobile).
16. GRYT-2400: sfu: remove Pion and the WebRTC ports. The Rust SFU never gets them.

What lets WebRTC go, per platform:

- Web and Electron: piece 12 shipped, and a stable release with no `webrtc_audio_wanted` copies
  needed in rooms of current clients.
- iOS and Android: piece 13 shipped, with audio and video receive and send on the own transport.
- Safari: `/audio-ws` and `/video-ws` working.
- The SFU: pieces 12 to 14 shipped, so every supported client version has the own transports.
  After that, piece 16.
