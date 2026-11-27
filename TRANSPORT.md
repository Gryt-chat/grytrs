# Every platform on QUIC

Sivert's goal, 2026-11-27: every Gryt platform carries Gryt's own voice and video over QUIC, and
WebRTC goes away. This page says where each platform is today, what each one needs, what Sivert
has to decide, and the order of work. Read from `origin/main` of `voice`, `client`, `mobile`,
`sfu` and this repo on 2026-11-27.

Epic: GRYT-2379 in Vikunja, one child task per piece below.

## Where things stand

| Platform | Audio today | Video today | Target |
|---|---|---|---|
| Web app (Chrome, Edge, Firefox) | Stable: WebRTC. Beta: WebTransport datagrams with WASM Opus, `/audio-ws` when UDP is blocked | WebRTC (Pion on the SFU) | WebTransport for audio and video, WebSocket when UDP is blocked |
| Web app (Safari) | WebRTC | WebRTC | WebSocket fallback for both (see decision 11) |
| Electron, Windows and Linux | Same as the web app | WebRTC | Native engine over QUIC, or WebTransport in the renderer (decision 5) |
| Electron, macOS | Stable: WebRTC. Beta: the native engine in `gryt-voice`, sealed UDP. The App Store build can't ship the helper and uses WebTransport | WebRTC | Native engine over QUIC |
| iOS | WebRTC through `react-native-webrtc`. TestFlight builds set `EXPO_PUBLIC_GRYT_NATIVE_AUDIO=1` and get the native engine on sealed UDP | WebRTC | Native engine over QUIC, video through VideoToolbox |
| Android | WebRTC only. `@gryt/voice` has no Android module (`expo-module.config.json` lists `apple`) | WebRTC | Native engine over QUIC, video through MediaCodec |
| Rust client, macOS | `gryt-voice` helper, sealed UDP | Own video on sealed UDP (`video_link.rs`), VideoToolbox H.264 | quinn, same wire |
| Rust client, Windows | Same helper; the C engine builds on Windows | Same, Media Foundation H.264 (`h264.rs`) | quinn, same wire |
| Rust client, Linux | Helper builds on Linux | None: `video_*_off.rs` stubs | quinn, plus a Linux encoder later |
| Go SFU (production) | WebRTC, WebTransport `/audio`, sealed UDP (`AUDIO_UDP_PORT`), `/audio-ws` | WebRTC, WebTransport `/video` and sealed UDP with `VIDEO_TRANSPORT` | One QUIC port for everyone, no Pion |
| Rust SFU (`crates/gryt-sfu`) | Sealed UDP only | Sealed UDP only | Same as Go, then replaces it |

A few details matter for the plan:

- The wire is already shared. Every own-transport client sends the same 8-byte audio header
  (`voice/src/transport/packet.ts`) and the same 16-byte video piece header (`sfu/internal/audiotransport/limits.go`).
  Only the envelope differs: a WebTransport datagram, a WebSocket message, or a sealed UDP datagram
  (`seal.h`, `video_seal.rs`, `seal.go`: session u32, counter u32, ChaCha20-Poly1305).
- The Go SFU already runs QUIC. `internal/audiotransport/server.go` serves HTTP/3 WebTransport on quic-go
  with a self-signed ECDSA certificate that's pinned by hash, and one hub per medium. Native clients
  don't use it because the C engine has no QUIC.
- Own-transport web clients still keep an `RTCPeerConnection`. It carries video, and it carries an
  audio copy while `webrtc_audio_wanted` says somebody in the room has no transport session.
- Nobody has congestion control on own video yet. GRYT-2132 listed it with the video WebSocket
  fallback and viewer demand. That task is closed, but none of the three is in the code.
- Every native audio frame is 2.5 ms (`GV_FRAME 120`), so 400 packets a second each way. That's fine
  on a desktop and a battery question on a phone.

## Can one endpoint serve browsers and native clients?

Yes. A browser can only speak WebTransport over HTTP/3, so the endpoint has to do that. A native
client can do the same with quinn and h3, or it can open a plain QUIC connection with its own ALPN
on the same UDP port. The SFU looks at the ALPN in the handshake: `h3` goes to the WebTransport
handler, `gryt/1` goes to a small handler that reads the ticket from the first stream. Both end in
the same hub, through the same `datagramSender` / `Out` the SFUs already have.

The certificate stays as it is. Browsers need ECDSA and at most 14 days, which `cert.go` already
does. Native clients pin the same hash with a custom rustls verifier, so a bare-IP self-hoster keeps
working.

Recommendation: plain QUIC with ALPN `gryt/1` for native clients. It keeps HTTP/3 off the phone and
out of the C engine's link, and the SFU change is small in both SFUs. WebTransport for native too is
the other choice (decision 3).

## Per platform

### SFUs (Go and Rust)

Changes: accept `gryt/1` next to `h3` on the transport port. A `/video-ws` fallback like `/audio-ws`.
Pass each viewer's top layer and loss reports to the sender. Later, stop offering WebRTC and delete
Pion, the ICE guard, `video_demand` and port 3478 plus the WebRTC UDP range. Last, retire the sealed
UDP listener.

Reuse: `hub.go` / `hub.rs`, tickets, `cert.go`, `websocket.go`, the video hub's resend and layer code.
The Rust SFU gets WebTransport from the quinn and h3 work already under way.

Risks: two SFUs to change for every piece until one is retired (decision 4). `packages/sfu` is
review-required, so each piece is its own small PR.

### Web app and Electron renderer

Changes: own video in `@gryt/voice` (GRYT-2261): WebCodecs encode and decode, the video piece format,
keyframe and resend requests on `/video`, `/video-ws` when UDP is blocked. Then make own audio and
own video the default in stable, and stop creating the `RTCPeerConnection`.

Reuse: `src/transport/session.ts` (dialling, cert pinning, the WebSocket fallback), the audio worklets,
the `gryt.ownAudioTransport` switch pattern in `client/src/packages/webRTC/src/adapters/voiceConfig.ts`.

Risks:
- Congestion control. QUIC limits what Chrome puts on the wire, but it doesn't tell the encoder to
  slow down. The sender has to lower its bitrate from what viewers report (decision 6).
- UDP blocked. GRYT-1913: CI runners already time out on QUIC and fall back. Video over TCP will
  stall on loss; that's the cost of the fallback.
- Safari. It has had WebTransport for a short time at most and it isn't tested here. The WebSocket
  fallback covers it either way.

### Electron, native engine

Changes: the `gryt-voice` helper speaks QUIC instead of sealed UDP, through whatever decision 1 picks.
If decision 5 says so, the helper also runs on Windows and Linux, which `build-helper.mjs` already
builds for.

Reuse: `electron/voiceHelper.ts`, `desktopNativeVoice.ts`, the helper's line protocol.

Risks: the App Store build can't ship a helper, so it keeps the renderer path. Two audio paths on the
Mac until that changes.

### Phones

Changes, iOS: the engine goes onto QUIC, then the native engine becomes the default and
`react-native-webrtc` audio goes. Android: an Expo module for the C engine (JNI and AAudio through
miniaudio), the same as `ios/GrytVoiceModule.swift`. Then video on both: hardware encode and decode
(VideoToolbox, MediaCodec) in the native module, over the engine's QUIC connection, drawn into a
native view.

Reuse: the C engine, `GrytVoiceModule.swift`, the video piece format and reassembly from
`video_assembly.rs` (as reference for a C or Rust copy).

Risks:
- Battery. 400 packets a second keeps the radio awake. Measure before shipping; 10 ms frames on
  cellular is the obvious lever.
- Background. iOS keeps the app running while the audio session is active, so a call survives
  being backgrounded. Android needs a foreground service. QUIC's idle timeout needs a keep-alive
  below the NAT timeout.
- Switching between Wi-Fi and cellular. QUIC can move a connection to a new address without a new
  handshake. quinn supports it on the client; check that quic-go and quinn accept it on the server
  side before counting on it.
- Phone video is the biggest piece in this plan. Screen share from a phone (ReplayKit, MediaProjection)
  is bigger still (decision 7).

### Rust client

Changes: `gryt-core` gets a quinn link with the pinned-hash verifier and ALPN `gryt/1`, carrying
audio and video. `video_link.rs` moves onto it; audio follows when the helper does. Linux video needs
an encoder later, which is out of scope here.

Reuse: `video_link.rs`, `video_wire.rs`, `video_assembly.rs`, `sfu.rs` (the offer).

Risks: few. It's Rust and quinn is already coming in for the SFU.

## The C engine and QUIC

The engine (`voice/native/core`) is C so it embeds into the helper, iOS and Android. On 2026-10-20 a
C QUIC library was rejected as too big to own, and sealed UDP was built instead. QUIC everywhere
reopens that. Options:

1. **Keep sealed UDP for native.** No work. But native stays off QUIC, keeps its own listener on
   both SFUs, and has no congestion control or connection migration.
2. **A C QUIC library** (ngtcp2 with a TLS library, msquic, lsquic). Stays in C. Each needs a
   TLS 1.3 stack too, and that's a lot of C to vendor, build three ways, and keep patched.
3. **A small Rust network layer with a C interface.** quinn and rustls (already in the workspace
   for the SFU), built as a static library and called from `net.c` where the socket is today.
   The same QUIC stack as the Rust SFU and the Rust client. Needs cargo targets for iOS, the iOS
   simulator and Android in `voice`'s build.
4. **Move the whole engine to Rust.** Retires the C engine. The most work, and it throws away a
   tested engine to get a network layer.

Recommendation: 3. The C engine keeps the audio, Rust does the network, and the network part is the
code the Rust SFU and Rust client already share.

## Decisions for Sivert

1. **QUIC in the native engine.** Keep sealed UDP / a C QUIC library / a Rust network layer under the
   C engine / rewrite the engine in Rust. Recommended: Rust network layer.
2. **Where that Rust layer lives.** `packages/voice/native/quic` (next to the engine, ships with the
   phone module) / a crate in this repo. Recommended: `packages/voice`. Submodules can't be path
   deps, and the phone build already lives in `voice`.
3. **Native protocol on the shared port.** Plain QUIC with ALPN `gryt/1` / WebTransport like the
   browser. Recommended: plain QUIC; no HTTP/3 on the phone.
4. **Which SFU leads.** Go first, Rust follows at parity / Rust only, Go frozen. Recommended: Go
   first, since it runs production and already has QUIC; Rust copies each piece, then replaces Go
   (GRYT-2325 option 2).
5. **Electron audio on Windows and Linux.** `gryt-voice` helper everywhere / WebTransport in the
   renderer. Recommended: the helper, so every desktop uses the same engine as the phone.
6. **Congestion control.** Viewers report loss and delay and the sender sets its bitrate, with QUIC's
   own control underneath / QUIC's control only. Recommended: reports, written once per language.
   Audio and video stay on separate connections so a keyframe burst can't delay voice.
7. **Phone video scope.** Watch first, then camera, screen share last / everything at once.
   Recommended: watch first.
8. **Android.** Build the native engine's Android module before phone video / leave Android on
   WebRTC longer. Recommended: build it first; Android can't drop WebRTC without it.
9. **When UDP is blocked.** WebSocket fallback for audio and video on every platform / audio only.
   Recommended: both, every platform. Native's sits in the Rust layer; `tokio-tungstenite` is
   already in the workspace.
10. **Old app versions at the cut.** A minimum version from the server (GRYT-1832) once stable has
    shipped the own transports as default for a few releases / keep WebRTC in the SFU indefinitely.
    Recommended: minimum version.
11. **Safari.** WebSocket fallback only / keep WebRTC for Safari. Recommended: fallback only, as decided
    for audio on 2026-10-20.
12. **Sealed UDP after native moves.** Retire it one release after native QUIC is the default / keep
    it. Recommended: retire.

New dependencies, all needing a yes:

- quinn and rustls in `gryt-core` for the Rust client (approved for the SFU only so far).
- quinn and rustls in `packages/voice`, and cargo in its build for macOS, Windows, Linux, iOS and
  Android (decision 1).
- The Android NDK in `voice`'s build (decision 8). The rest is the OS: WebCodecs, WebTransport,
  VideoToolbox, MediaCodec.

## Order of work

Each line is one PR-sized piece and one child task of the epic, in order. Pieces in the same step
can run side by side.

**Step 1: one QUIC endpoint**

1. GRYT-2380: sfu: accept ALPN `gryt/1` on the transport port, ticket on the first stream, datagrams into the
   audio and video hubs.
2. GRYT-2381: client-rs `gryt-sfu`: the same, on top of the WebTransport work in progress.
3. GRYT-2382: client-rs `gryt-core`: a quinn link with hash pinning and `gryt/1`, behind a switch.
4. GRYT-2383: client-rs: own video over the quinn link (`video_link.rs`), sealed UDP kept as fallback.

**Step 2: native engine on QUIC**

5. GRYT-2384: voice: the Rust network layer with its C interface, built for the helper on macOS.
6. GRYT-2385: voice: `net.c` uses it, sealed UDP as fallback; iOS and simulator builds.
7. GRYT-2386: client and client-rs: the helper on QUIC by default in beta.

**Step 3: video in the browser and congestion control**

8. GRYT-2261: voice: own video send and receive over WebTransport.
9. GRYT-2387: sfu (then Rust SFU): `/video-ws` fallback.
10. GRYT-2388: sfu (then Rust SFU): viewer reports and top layer passed to the sender.
11. GRYT-2389: voice and client-rs: the sender's bitrate follows the reports.
12. GRYT-2390: client: `gryt.ownVideoTransport` beta switch, on in beta.

**Step 4: phones**

13. GRYT-2391: voice: Android Expo module for the engine.
14. GRYT-2392: mobile: native engine on by default on iOS and Android in beta; foreground service on Android.
15. GRYT-2393: voice and mobile: phone video receive (decode and draw).
16. GRYT-2394: voice and mobile: phone camera send.
17. GRYT-2395: voice and mobile: phone screen share (if decision 7 keeps it).

**Step 5: defaults, then WebRTC out**

18. GRYT-2396: client: own audio and video default in stable for web and Electron.
19. GRYT-2397: mobile: own transports default in stable.
20. GRYT-2398: server and SFU: minimum client version (GRYT-1832).
21. GRYT-2399: voice: remove WebRTC from `@gryt/voice` (web, then native, and `react-native-webrtc` from mobile).
22. GRYT-2400: sfu: remove Pion and the WebRTC ports. The Rust SFU never gets them.
23. GRYT-2401: sfu and voice: retire sealed UDP.

What lets WebRTC go, per platform:

- Web and Electron: piece 18 shipped, and a stable release with no `webrtc_audio_wanted` copies
  needed in rooms of current clients.
- iOS and Android: piece 19 shipped, with audio and video receive and send on the own transport.
- Safari: `/audio-ws` and `/video-ws` working.
- The SFU: pieces 18 to 20 shipped, so every supported client version has the own transports.
  After that, piece 22.
