# Web view embeds

Plan for playing iframe embeds in a real web view, using `wry`. The first step
was YouTube, and Vimeo followed, on macOS and Windows. Everything else keeps
the player card that opens the browser.

## What Gryt does

- `LinkEmbed` picks a renderer per link. YouTube, Vimeo, Twitch, SoundCloud,
  Spotify, TikTok, Instagram and X are iframes in `EmbedRenderers.tsx`.
  YouTube loads `https://www.youtube-nocookie.com/embed/<id>`.
- `AskFirst` gates each one. It loads straight away for your own message, with
  "Load link embeds automatically" on, or for a trusted host
  (`youtube-nocookie.com` and `twitch.tv` to start with). Otherwise it shows the
  consent card with Load and "Always load from <host>".
- The Electron app rewrites `Referer` and `Origin` on requests to each provider
  to that provider's own origin, so YouTube sees
  `https://www.youtube-nocookie.com/`.

## This step

- YouTube only, on macOS and Windows.
- The consent gate is the one the port already has for pictures (`asked`), so
  it follows `AskFirst`: own message, the auto-load setting, Load, or a trusted
  host.
- After that the existing player card shows, with the thumbnail and a play
  button. A click starts the web view on top of it, with `autoplay=1`. That's one
  native web view per click rather than one per visible link, since each one
  costs a WebKit or WebView2 process.

## Placing it over GPUI

Video tiles don't help here. The GPUI fork registers each video as an underlay:
a `CALayer` on macOS, a DirectComposition swap chain on Windows, both beneath
GPUI's own layer, and GPUI leaves a hole where the tile is. That's why menus
and dialogs can draw over a call.

A web view can't go under GPUI. wry makes it a native child of the window:

- macOS: a `WKWebView` added as a subview of GPUI's `NSView`.
- Windows: a WebView2 controller in a child `HWND` of GPUI's window.
- Linux: a GTK widget, which GPUI doesn't have (see below).

So it always sits above everything GPUI draws.

`gpui::Window` implements `HasWindowHandle`, so `build_as_child(window)` takes
it directly. The element is a `canvas` inside the card's picture box. Its paint
records the box's bounds in window coordinates, in logical pixels. wry's `Rect`
takes those as `LogicalPosition` and `LogicalSize`: points from the top-left of
the parent view on macOS, and on Windows from the top-left of the client area,
scaled by the web view's DPI.

A second canvas at the root, painted after the whole app (`webview::sweep`),
moves and shows or hides each web view once per frame, and only when something
changed.

## Scroll and clip

A native view can't be clipped by GPUI's content mask, so:

- Paint compares the box with `window.content_mask()`. If the box is fully
  inside, the web view sits on it. If any of it is clipped, the web view hides
  and the card underneath shows through.
- While any `pop` layer is open (dialogs, menus, the message context menu, the
  remove-embed confirmation) every web view hides.

Known gaps in this step:

- Toasts, the lightbox and the tour don't hide it.
- The dismiss button is under the playing video. Scroll it away and back to
  reach it.
- The mouse wheel over a playing video scrolls the video page, not the chat.

## When it's created and destroyed

- Created right after the first paint that follows the click, deferred out of
  the paint itself, because WebView2 pumps the message loop while it starts.
- Dropped on the first frame it isn't painted: scrolled out of the list,
  another channel or server, or the embed removed. The card goes back to the
  thumbnail, so the video stops. Keeping it alive off screen is a later step.
- `supported()` asks `wry::webview_version()` once. Windows without the
  WebView2 runtime never offers to play in the app, and the card opens the
  browser as before. If building one still fails, the click is forgotten and
  the thumbnail stays.

## Sandboxing

- No Node: wry is the plain system web view, and there's nothing like Node
  integration to turn off.
- No IPC: no IPC handler, no init scripts, no custom protocols. Devtools stay
  off, which is wry's default.
- Navigation is locked to `https://www.youtube-nocookie.com/` (and
  `about:blank`). Anything else is refused without opening the browser, because
  ad and tracking frames navigate too and would open tabs by themselves.
- New windows go to the browser. "Watch on YouTube" and the logo open a new
  window. The handler sends `https://` links to the system browser and denies
  the window.
- The first load sends `Referer: https://www.youtube-nocookie.com/`, as the
  Electron app's header rewrite does. YouTube won't play an embed with no
  referrer (error 153).
- The video id must be letters, digits, `-` and `_` before it goes in the URL.
- Cookies use the OS web view's default store for the app. `with_incognito` is
  one line if we want none.

## Per-OS dependencies

- macOS: `WKWebView`, which ships with the OS. wry brings `objc2-web-kit` at
  the objc2 0.3 versions GPUI already pins.
- Windows: the WebView2 runtime (Evergreen). It's part of Windows 11 and on
  most Windows 10 machines, but missing on some LTSC and Server installs. The
  installer doesn't bootstrap it in this step.
- Linux: WebKitGTK 4.1 and GTK 3. wry's `build_as_child` there is X11 only,
  panics unless `gtk::init` ran on the UI thread, and needs
  `gtk::main_iteration_do` pumped next to GPUI's loop. Wayland needs
  `build_gtk` with a `gtk::Fixed`, which needs a GTK window that GPUI doesn't
  have. So wry is a macOS and Windows dependency only, and Linux keeps the
  card.

## Next

- The other seven providers, with embed URLs from Core's detectors and each
  one's own `Referer` origin.
- Keep a playing view alive off screen, and hide it under toasts and the
  lightbox.
- Linux, once there's a way to host a GTK widget in a GPUI window.
