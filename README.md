<p align="center">
  <img src="docs/logo.svg" width="120" alt="Gryt's owl logo in orange">
</p>

<h1 align="center">GrytRS</h1>

<p align="center">
  <a href="https://gryt.chat">Gryt</a>'s voice chat client, ported to Rust.<br>
  The desktop runs on GPUI. The phones get native UI on top of the same Rust core.
</p>

<p align="center">
  <a href="https://github.com/Gryt-chat/grytrs/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/Gryt-chat/grytrs/ci.yml?branch=main&style=flat-square&label=ci&color=D9682E" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-PolyForm%20Noncommercial-D9682E?style=flat-square" alt="License: PolyForm Noncommercial 1.0.0"></a>
  <a href="https://docs.gryt.chat"><img src="https://img.shields.io/badge/docs-docs.gryt.chat-D9682E?style=flat-square" alt="Docs"></a>
  <img src="https://img.shields.io/badge/code-ported%20by%20AI-D9682E?style=flat-square" alt="Code ported by AI">
  <img src="https://img.shields.io/badge/status-early%20release-red?style=flat-square" alt="Early release">
</p>

> [!CAUTION]
> **This is an early release.** For anything you need to keep private or working, use [Gryt's TypeScript client](https://github.com/Gryt-chat/client). It's the one Gryt ships, and every change to it is read line by line before it merges.
>
> **AI disclaimer.** Agentic coding was used liberally on this codebase. AI coding agents ported most of the code, the tests and the docs from that client, supervised and tested by a senior software engineer. Nobody has read the Rust line by line yet. The code is public, so judge it by reading it. Most of the porting was done with Claude Opus 5.5, and every commit names its model in the `Co-Authored-By` line.
>
> The port took 33 days, from 8 November to 11 December 2026. That's about 1,800 commits and 252,000 lines of Rust.
>
> - No person has done a security review of GrytRS. That includes the code that makes and stores your keys, signs you in and encrypts your messages. We don't know how much of it is insecure, so assume some of it is.
> - As of 11 December there were 2,147 automated tests, and most of them covered the shared core. The desktop app was 103,000 lines with 257 tests, so most of the UI has only been tried by hand. The add-on and plugin crates have no tests at all.
> - This repo also has Rust ports of the server, the SFU, push, reports and the image worker. The server, SFU and image worker are Docker images (`ghcr.io/gryt-chat/server-rs`, `sfu-rs` and `image-worker-rs`), each released on its own, and Gryt has started testing them. Everything above applies to them too. Push and reports aren't used anywhere yet.
>
> If you try it, please report what breaks. There's more in Gryt's [AI policy](https://docs.gryt.chat/docs/about/ai).

## What's in here

The app side:

| Crate | What it does |
|---|---|
| `gryt-core` | The protocol, sign-in, keys and encryption (MLS for DMs). No UI and no DOM, so every app shares it. |
| `gryt-session` | The state of a connection: who you are, the server, voice, messages. |
| `gryt-desktop` | The macOS, Windows and Linux app, built on GPUI. |
| `gryt-ffi` | The bridge to the phones. `apple/` is SwiftUI and `android/` is Compose, both over this. |
| `gryt-voice-engine` | Links Gryt's native voice engine. |
| `gryt-helper` | A small helper process for game detection and Discord Rich Presence. |
| `gryt-launcher` | `GrytRS.exe`, the Windows install's entry point, setup and uninstaller. |
| `gryt-xz` | Unpacks our own `.tar.xz` updates and the Windows setup. No dependencies. |
| `gryt-addon`, `gryt-plugin` | Client add-ons and server plugins. |

Ports of Gryt's services:

| Crate | Port of |
|---|---|
| `gryt-server` | The Gryt server |
| `gryt-sfu` | The SFU that forwards voice and video |
| `gryt-push` | The push relay |
| `gryt-reports` | The bug report service |
| `gryt-image-worker` | The image worker for avatars and thumbnails |
| `gryt-cli`, `gryt-bot` | The `gryt` command and the bot |
| `gryt-quicbench` | A benchmark of QUIC against Gryt's sealed UDP |

Voice and video go over Gryt's own sealed UDP, not WebRTC. [TRANSPORT.md](docs/TRANSPORT.md) has why, and [QUIC-BENCH.md](docs/QUIC-BENCH.md) has the numbers that ruled out QUIC.

## Downloads

Releases are on [GitHub](https://github.com/Gryt-chat/grytrs/releases). Windows has an installer (`-setup.exe`) and a portable zip. macOS on Apple silicon has a DMG, and Linux has an AppImage and a portable tar.gz. All three update themselves. The first time you host a server from the app, it downloads the server program, about 25 MB.

## Dependencies

Gryt keeps dependencies few and writes what it reasonably can itself. This repo adds one test: if Gryt doesn't use a feature, we don't take a library that carries it. The Socket.IO client is the worked example. It's about 200 lines of our own on top of `tokio-tungstenite`, because Gryt only speaks a small part of the protocol. [DEPENDENCIES.md](docs/DEPENDENCIES.md) has the full reasoning.

The big ones we do use:

- **[GPUI](https://github.com/Gryt-chat/zed-gpui)**, Zed's UI framework, from our own fork (more below)
- **tokio**, **rustls** and **tokio-tungstenite** for networking
- **ring**, **p256**, **ed25519-dalek**, **x25519-dalek** and **aes-gcm** for keys and encryption
- **openmls** for encrypted DMs
- **wasmi** for add-ons, and **wasmtime** for server plugins
- **wry** for embedded web content like video embeds

## Our GPUI fork

The desktop app pulls GPUI from **[Gryt-chat/zed-gpui](https://github.com/Gryt-chat/zed-gpui)**. It's Zed at `b5cd310`, plus what Gryt needed and GPUI didn't have:

- **Video under the UI.** Underlays on macOS and Windows: a native layer under GPUI's, seen through a hole with rounded corners.
- **Screen capture** on macOS, for screen sharing.
- **Backdrop blur**, drawn on Metal and DirectX.
- **Emoji that look right.** Apple Color Emoji at Chromium's size, and COLRv1 emoji through Direct2D on Windows.
- **Text.** Font size and letter spacing per text run.
- **Zoom.** Page zoom for the whole window, and scale per element.
- **Testing hooks.** Render a window to an image, and read a frame's layout the way you'd read the DOM.
- **Accessibility.** Nodes are named by their text.
- **Linux.** Hiding a window, and raising it with an activation token.

GPUI is Apache-2.0, and every file we changed is marked. [GPUI.md](docs/GPUI.md) lists the GPUI behaviours that cost us time to find.

## Building

You need stable Rust and dav1d for AVIF images:

| OS | dav1d |
|---|---|
| macOS | `brew install dav1d` |
| Linux | `libdav1d-dev` from your package manager |
| Windows | vcpkg, see the Windows section in [PORT.md](docs/PORT.md) |

Then:

```sh
cargo run -p gryt-desktop --release
```

Before a PR, run what CI runs:

```sh
node scripts/check-comments.mjs
scripts/check-core-deps.sh
cargo test --workspace
```

## Docs

| File | About |
|---|---|
| [PORT.md](docs/PORT.md) | Everything that's ported, and what isn't yet |
| [CORE.md](docs/CORE.md) | What goes in `gryt-core`, `gryt-session` and the apps |
| [MOBILE.md](docs/MOBILE.md) | The phone apps |
| [MOTION.md](docs/MOTION.md) | Animations, transitions and drags |
| [TRANSLATING.md](docs/TRANSLATING.md) | Putting Gryt in your language |
| [RENDER.md](docs/RENDER.md) | How the desktop redraws |
| [GPUI-OR-RUNE.md](docs/GPUI-OR-RUNE.md) | Why the client stays on GPUI |
| [VIDEO-CAPTURE.md](docs/VIDEO-CAPTURE.md) | Screen capture without WebRTC |
| [SERVER.md](docs/SERVER.md), [SFU.md](docs/SFU.md), [PUSH.md](docs/PUSH.md), [REPORTS.md](docs/REPORTS.md), [IMAGE_WORKER.md](docs/IMAGE_WORKER.md), [CLI.md](docs/CLI.md) | The service ports |
| [ADDONS.md](docs/ADDONS.md), [PLUGINS.md](docs/PLUGINS.md), [BRIDGE-VOICE.md](docs/BRIDGE-VOICE.md) | Add-ons, plugins and the Discord voice bridge |

## Contributing

No code comments by default, doc comments included. A one-line note on a trap, `// SAFETY:` and licence notices stay. `node scripts/check-comments.mjs` fails on anything else.

Outside contributors sign Gryt's CLA before anything of theirs merges.

## License

PolyForm Noncommercial 1.0.0. See [LICENSE](LICENSE).

You can read, run, change and share the code for personal and other noncommercial use. Making money with it needs a commercial licence. That covers selling it, hosting it as a paid service, using it inside a company and building it into another product. See [licensing](https://docs.gryt.chat/docs/about/licensing) for how to get one.

Code from before 2026-12-31 was released under AGPL-3.0-or-later, and copies of it stay under that licence. The license gives no rights to the Gryt name or logos. The GPUI fork stays Apache-2.0.
