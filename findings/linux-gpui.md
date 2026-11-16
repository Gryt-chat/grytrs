# GPUI on Linux, measured

Run on the Dev VM (Debian 12, 9 cores, gcc 12.2), 2026-11-08. For GRYT-2043.

## gryt-voice builds, no trouble

`node native/tools/build-helper.mjs` produced an 800KB binary first try. Fed a
start it accepts with no peer to hear:

```
$ printf "start 42 <key> 20 127.0.0.1:5005\nquit\n" | ./native/build/gryt-voice
started 1
r -1 -120.0 0 l= b= s= t=
```

Byte for byte what the Rust parser was written against, so that transcript is
now a test in `gryt-desktop/src/voice.rs`.

Windows cannot build it: only MSVC is installed and `build-helper.mjs` passes
gcc flags (`-std=c11 -O2 -o`). Either LLVM goes on the Windows box or the
helper learns to drive `cl.exe`.

## zed#65780 reproduces, and here is why

A Wayland-only build with screen capture:

```toml
gpui_platform = { git = "...", features = ["wayland", "screen-capture"] }
```

fails on a machine with no X11 development headers:

```
The system library `x11` required by crate `x11` was not found.
```

`cargo tree -i x11` gives the chain:

```
x11 v2.21.0
└── xcb v1.7.1
    └── zed-scap (zed-industries/scap)
        └── gpui_linux
            └── gpui_platform
```

So `screen-capture` pulls `zed-scap`, which pulls `xcb`, which pulls `x11`,
**with no `x11` feature enabled anywhere**. That is the forwarding gap the issue
describes from the other side: `wayland = []` forwards nothing to scap, so scap
arrives with its X11 backend regardless.

### The control, which confirms it

The same build with `screen-capture` removed and `default-features = false`
gets **past** x11 entirely and fails later, on `fontconfig`:

```
The system library `fontconfig` required by crate `yeslogic-fontconfig-sys`
was not found.
```

That one is mundane — anything rendering text on Linux wants fontconfig — and
it is what a headless server with no desktop development packages is supposed
to say. The useful part is that x11 never appeared once screen capture was off,
which pins x11 to `screen-capture` rather than to Wayland support generally.
That is narrower and more useful than the issue alone supports.

### Settled, with the desktop packages installed

After `libfontconfig-dev libx11-dev libxkbcommon-dev libxkbcommon-x11-dev
libwayland-dev libasound2-dev libssl-dev libvulkan-dev pkg-config`:

| Build | Result |
|---|---|
| `wayland` alone | **Finished in 57.41s** |
| `wayland` + `screen-capture` | **fails at link** |

The second one now gets all the way to linking and dies there:

```
rust-lld: error: unable to find library -lX11-xcb
```

So the answer is the good version. **GPUI's Wayland support is fine** — it
compiles and links in under a minute. Screen capture is the only thing that
breaks it, and it breaks by dragging the X11 stack into a Wayland build, which
then wants `libX11-xcb` on top of everything else.

That is a build-dependency problem, not GPUI being unable to draw on Wayland.
It is fixable by installing more X11 development libraries, which is exactly
what a Wayland-only machine should not have to do.

### What it means for Gryt

Not fatal. `libx11-dev` works around it. But it means a Linux build of a GPUI
app that shares screens is not self-contained on Wayland: the build needs X11
development libraries that have nothing to do with how the app runs, and every
Linux package pipeline inherits that. Gryt ships screen share, so this is on the
path rather than beside it.

The Linux caution in the plan stands, now with a mechanism rather than a
citation.

## What this box cannot answer

`Xwayland` is present but no compositor is installed, and there is no GPU
passthrough. So compilation and linking are testable here; opening a window,
frame rates and memory are not. Those need a desktop session on real hardware.

## Why gryt-voice cannot be built on Windows

Not the toolchain. I installed LLVM on the assumption that the blocker was the
missing compiler, and that was wrong.

With clang 23.1.5 present, `voice_helper.c` compiles cleanly (deprecation
warnings about `strtok` only). The build then dies in `native/core/net.c`:

```
native/core/net.c:6:10: fatal error: 'netdb.h' file not found
```

`net.c` includes `netdb.h`, `pthread.h`, `sys/socket.h`, `sys/time.h` and
`unistd.h`, and there is no `_WIN32` branch anywhere in `native/core/`. The file
says so itself, on line 17:

```c
/* shortcut: POSIX sockets only; Windows needs Winsock here before the desktop
   app can use the native path. */
```

So the native voice path is Linux and macOS today. `build-helper.mjs` already
lists the Windows libraries (`ws2_32`, `ole32`, `winmm`), which is what made it
look supported: the link flags are staged for a port that has not happened.

### What it would take

Porting `net.c`: Winsock2 instead of BSD sockets (`WSAStartup`, `closesocket`,
`SOCKET` rather than `int fd`), Windows threads or a pthreads shim for the
receive thread, and `select`/timeout handling that differs. A few hundred lines
touched in one file, in `packages/voice`, which is not a review-required path.

Until then, real voice on the Windows client is blocked on that port, and the
GPUI client's halos stay synthetic there. On Linux the binary exists and its
output already matches the parser.
