# Motion: animations, transitions, drags and resizes

Every moving thing in the TS client (`packages/client/src` on origin/main, 2026-11-27) and
whether `gryt-desktop` has it. Read with [PORT.md](PORT.md) and the frame-rate section of
[GPUI.md](GPUI.md).

## The spring

`gryt_core::spring::Spring` is motion's spring: stiffness, damping and mass, and a velocity it
keeps. Each `step(dt)` is the exact solution over `dt`, so a frame of 4.17ms (240 Hz) or 16.7ms
(60 Hz) lands on the same curve, a long gap (the window was covered) lands where it would have
been, and a new target mid-flight carries the speed it had. Rest is motion's: 0.005 and 0.01/s
for a move under 5 units (opacity, scale, 0 to 1), 0.5 and 2/s otherwise. Tests: settling,
no overshoot when critically damped, velocity carried through a retarget and a release, and
60, 120, 144, 240 Hz and uneven gaps against the exact curve.

| Preset | k / c / m | From | Used for |
|---|---|---|---|
| `PANEL` | 380 / 34 / 1 | `SIDEBAR_SPRING` | side lists (`side_fold.rs`), composer height (`composer.rs`), thread panel expanding (`panel_motion.rs`) |
| `SNAPPY` | 520 / 34 / 1 | `ComposerFormatBar` | format bar (`chat.rs`) |
| `LIST` | 350 / 30 / 1 | `ChannelList` `layout` | `channel_motion.rs` uses the same numbers through `theme::spring` |
| `BOUNCY` | 500 / 25 / 1 | `MessageRow` reactions and hover bar | reaction chips, hover bar (`chat_motion.rs`) |
| `QUICK` | 1400 / 75 / 1 | stands in for 0.12–0.2s tweens | typing line, hover colours (`fade.rs`) |

A TS spring with its own numbers keeps them (call bubbles 420/30, lightbox 380/36, rail drag
400/30, voice panel 300/30 in `panel_motion.rs`, MobileSheet 400/36, VoiceSheetButton 400/24). A CSS transition on
height, width or a transform runs as one (`transition.rs`), with the same duration and curve and
CSS's reversing shortening. A 0.15s colour still maps to `QUICK`.
Stay linear or constant: progress bars, spinners, the splash runner, ring sweep and deplete,
the call timer.

## Frames

- Motion asks for its next frame with `window.request_animation_frame()` or GPUI's
  `with_animation`, which come from the display: `CAMetalDisplayLink` (macOS 14+, default
  frame-rate range, which follows the display and power policy) or `CVDisplayLink`, and on
  Windows a `VSyncProvider` thread on `DwmFlush` with `Present(0, 0)`. Nothing in GPUI caps
  either below the monitor's rate.
- `start_frames` in `main.rs` wakes every 16ms, but only to `notify` when `WAKE` moved or a
  call is up. It doesn't pace motion. In a call that means 60 redraws a second for what
  changes without an event (levels). Everything that moves in a call (the speaking ring,
  bubbles, dots, chrome, sheets) times itself off the clock and keeps `ANIMATE_UNTIL` ahead,
  so `render` asks the display for the next frame and the wake only adds redraws on top.
- The debug socket's `drag` verb sends a move every 16ms. That's input, not drawing.
- Moving to a screen with another rate: macOS restarts the display link on
  `windowDidChangeScreen`; Windows reads the DWM interval once per vsync thread, but it
  only uses it as a fallback sleep. The spring steps by elapsed time, so either way the
  next frame lands on the curve with no jump.
- Windows limit: `DwmFlush` waits for DWM's composition, which on a mixed-rate setup is
  the compositor's clock rather than this window's monitor. Not checked on hardware.

**Measuring.** `animate <ms>` keeps the window drawing and resets the counters; `state` then
has `frameTiming`: `fps` (1000 / median gap), `displayHz` (what the window's display reports,
the maximum on a variable-rate one), `gap`, `render` (the root view's `render`) and `build`
(render start to the last element painted, so layout, prepaint and paint), each as median,
95th percentile and worst, in ms. On the Windows PC at 240 Hz:

```
echo "animate 3000" | nc 127.0.0.1 <debug port>; sleep 3.2; echo state | nc 127.0.0.1 <debug port>
```

and read `frameTiming`: `displayHz` 240, `fps` near 240, `build` under 4.17. To time a real
animation instead, send `leftlist pin` right after `animate`.

This Mac (2026-11-27): `displayHz` 60, `fps` 60, so the 120 Hz path is unchecked here.

## Inventory

`Have` is yes, part or no. Ordered roughly by how often somebody sees it.

### Chat

| What | TS | Motion | Have |
|---|---|---|---|
| Message enters | `.gryt-message-enter` | 160ms `cubic-bezier(0.2,0.8,0.2,1)` | yes (`ui.rs`) |
| Composer grows | `.chat-editor-textarea` | height 0.36s `(0.4,0,0.2,1)` | yes, the same transition (`transition.rs`); taffy's zero-width and unbounded probes don't move it |
| Attachment preview height | `.chat-editor-file-preview` | height 0.36s, 70 focused / 36 not | yes, the same transition (`composer.rs`) |
| Typing line | `TypingIndicator` | height+opacity 0.15s easeOut | yes, `QUICK` (`chat_motion.rs`) |
| Reaction chip in/out | `MessageRow` | scale 0.6→1, spring 500/25, `popLayout` | yes, `BOUNCY`; an arriving one scales 0.6 to 1 (`ui::scaled`), a leaving one shrinks to 0 so the rest close up |
| Row makes room for reactions | `MessageRow` | marginBottom 34, spring 500/30 | yes, `chat_motion::ROOM` (the chips sit in the row here, so it's their height) |
| Hover toolbar | `MessageRow` `HoverBar` | opacity, scale 0.9, y 4, spring 500/25 | yes: opacity, y and scale on `BOUNCY` (`ui::scaled`) |
| Failed message dims | `MessageRow` | opacity 0.5, 0.2s | yes, `QUICK` (`chat.rs`) |
| Format bar | `ComposerFormatBar` | opacity, y 6, scale 0.94 from the bottom left, spring 520/34; the link row y 8; buttons' fill 0.12s ease | yes: the bar's opacity, y and scale on `SNAPPY` about its bottom left corner (`ui::scaled_from`), the link row's opacity and y 8 on `SNAPPY` inside it, and the buttons fade to neutral-6 on hover |
| Mention/emoji list | `MentionAutocomplete`, `EmojiAutocomplete` | picked row's background 0.1s ease | yes, `glide` in `call_motion.rs` (`picked_bg` in `chat.rs`) |
| Poll result bars | `.poll-bar` | width 300ms ease | yes, `glide`: a new count starts from the width shown, and a bar seen for the first time doesn't move, as a CSS transition doesn't on mount |
| Audio seek and level | `.chat-audio-*` | height, width, opacity 150ms | yes: `media_player.rs` draws Gryt's capsule, the seek bar grows 4 to 6px and the level slides out to 64px on a 150ms ease, reversing from where it is |
| Lightbox | `react-motion-lightbox` | springs 380/36, flick | yes |
| Spoiler/profanity reveal | `ProfanityBlur` | `filter 0.2s` on the blurred span | nothing to port: a click swaps the blurred span for another element, so the transition never runs |

### Lists and panels

| What | TS | Motion | Have |
|---|---|---|---|
| Channel/DM list and member list fold | `ServerSidebar`, `MemberSidebarPanel` | width spring 380/34 | yes, `PANEL`, keeps velocity now |
| Pages: chat over the list (phone-sized window), Friends, message requests, a chat's themes | the phone's `.move(edge: .trailing)` | 250ms ease-out from the right, over a page that stays put | yes, `pages.rs` |
| Servers and channels folding away | none, ours | `spring::PANEL` for the row and the drawer | yes, `side_fold`: both columns give up their width together, and the drawer slides in from the edge |
| DM list width | `serverView` | width spring 380/34 | yes, the left `Fold` in `side_fold.rs` folds it as it does the channel list |
| DM info panel | `serverView` | width + marginLeft spring 380/34 | yes, `PANEL` (`dm_info::slot`) |
| Thread panel | `.gryt-thread-panel` | width 0.36s, when it expands over the chat | yes, the same transition (`panel_motion::expand`) |
| Voice panel opens | `VoiceView` | width + paddingRight spring 300/30, none while dragging | yes, 300/30 (`panel_motion.rs`), drawn at its full width in a clipped slot that also takes back the row's gaps |
| Channel rows in/out/move | `ChannelList` | opacity, y 8, 200ms easeInOut; layout 350/30 | yes (`channel_motion.rs`) |
| Folder opens | `ChannelList` | rows fade 0.2s from y −8, rows below on a layout spring 350/30 | yes: `channel_motion.rs`. The web animates no height here; that 0.25s belongs to the voice members block |
| Voice seats in/out | `connectedUser` | height+opacity 0.25s; peek x 6 | yes |
| Filtered contacts | `FilteredContacts` | opacity 0.15s in and out, not on first mount | yes, `fade` on `easeInOut` (a Motion transition with only a duration uses it), drawn until it has faded out |
| Row and button hover colours | `style.css`, Tailwind `transition` | 0.12–0.15s ease | part, `QUICK` through `fade.rs`: the server menu, folder names, the call's face strip, and every `ui::button` and `ui::icon_button` (`fade::over`), which covers the channel rows. In chat: the message box and its bubble (`background 0.15s`, held lit while the pointer is on the hover bar, as Gryt's `onMouseEnter` on the box is), the hover bar's buttons (0.15s), reaction pills and link cards, which fade their border too (`.border`), and the file card's download button. The mix is premultiplied as CSS's is, so a fade from transparent doesn't pass through black, and a settled fade restarts its clock so its first frame isn't skipped. Checked with `gq fades`: the box, the bar's picker button and a pill each went 0, 0.06, 0.21, 0.66 at 61ms, 0.90 at 105ms and 0.98 at 160ms, and back the same way. Link cards and the download button weren't hovered live. Instant in Gryt too, so left alone: menu rows (`data-highlighted:bg-gryt-surface-raised` with no transition), the thread reply button and poll options. Gryt's channel header Search has no hover at all, and the port's Search button draws none either. Not yet compared: the composer's plus and emoji buttons, the audio player's volume, the message fold toggle, the emoji picker's cells, and the settings, dialog and card pages. The member row's card fades in and out over Gryt's 0.15s `ease` (`member_card::row_layers`). The other `group_hover` colours are instant in Gryt too: the unread pill's `brightness` isn't in `transition-colors`, and `.chat-audio-icon` and the member name have no transition |
| Unread scroller pill | `UnreadScroller` | `transition-colors` on fixed colours, so nothing moves; a click is a smooth `scrollIntoView` | yes: the list glides on Chromium's curve, measured on Electron 40 as sqrt(distance) / 60 s on cubic-bezier(0.4, 0, 0, 1) (`scroll_centre`) |

### Call

| What | TS | Motion | Have |
|---|---|---|---|
| Call bubbles | `CallBubbles` | opacity, scale 0.8, y 8, spring 420/30; dots 0.9s | yes, opacity, y and scale 0.8 about the bottom left (the typing dots about their centre) on 420/30; dots bob 150ms apart (`call_bubbles.rs`) |
| Speaking halo | `VoiceParticipantCard` | scale and opacity from level | yes |
| Speaking ring | `speakingRingStyle` | outline-color 0.1s ease | yes, its own 100ms fade per tile (`voice_view.rs`) |
| Server status ring | `ServerStatusRing`, `.gryt-ring-sweep` / `-deplete` | 1.6s linear, deplete linear | yes: the sweep (`server_ring` in `main.rs`), which holds still under reduced motion as Gryt's does. The deplete has nothing to port: Gryt shows it while a server has no socket status yet, which is before Keycloak is ready at launch (`useSockets` makes no sockets until `identityReady`). The port's `spawn_session` derives the identity from the seed and starts connecting in the same step, and the rail only lists spawned sessions, so an entry always has a status. A starting embedded server shows Starting on both sides |
| Fullscreen chrome fade | `VoiceView`, `FullscreenChrome` | opacity, `duration-300` | yes, 300ms both ways, turning round mid-fade |
| Mini controls | `miniControls` | x 15, 0.2s backOut, stagger 75ms | yes, in (`call_motion::stagger`), and out: the capsule fades and slides x -15 over 0.1s once the call ends, without the call's face, which has gone with the call |
| Voice sheet button | `VoiceSheetButton` | scale 0→1, spring 400/24 | yes, drawn growing round its centre |
| Mobile sheet | `MobileSheet` | backdrop 0.2s, sheet spring 400/36 | yes, in, and out: the sheet springs back and the backdrop fades over 300ms (`mobile_sheet::voice_sheet`) |

### Overlays and pages

| What | TS | Motion | Have |
|---|---|---|---|
| Dialog, popover, menu | `@gryt/ui` | `--gryt-dur-spring` 500ms `--ease-spring`, scale 0.98 | yes: opacity and scale about the popup's centre (`ui::appear`, `ui::disappear`), see below |
| Nested dialog | `.gryt-dialog[data-nested-dialog-open]` | blur 3px + brightness, 160ms | yes: a dialog over another draws no scrim of its own, as Base UI does, and the one underneath gets black at 40% and a 3px backdrop blur over its box, 160ms ease (`ui::over_nested`) |
| Settings rail drawer | `.gryt-settings-drawer` | translateX 180ms ease-out | yes, the same transition (`panel_motion::drawer`); the scrim comes and goes at once, as Gryt's has no transition |
| Settings section opens | `settings.tsx` | height+opacity 0.18s `(0.4,0,0.2,1)` | yes, the same tween (`reveal::reveal_tween`) |
| Setting found by search | `gryt-setting-hit` | keyframes, ease-out | yes: accent-a4 held to 55% of 1600 ms, then ease-out to clear, after the page glides the row to centre (`scroll_centre`) |
| Add/create server steps | `addServer`, `createServer` | height+opacity; glide 1s `(0.2,0,0,1)`, y 12 | yes: the join step's preview, code, note, waiting and error blocks, and the create step's error, on Motion's default for a block that names no transition, 0.3s `(0.25,0.1,0.35,1)` (`reveal::reveal_default`). As in `AnimatePresence` without `initial={false}`, a block that's already there when its step mounts grows in too, and a remount starts fresh: opening the dialog, going to Join and going to Host each `reveal::forget` their blocks, so one left open when the dialog closed doesn't play its exit on the next open. Gryt has no motion between steps, so neither does the port. Checked with `shown:` probes over frames: the preview grows 0 to 68px in about 300ms on opening with an address and again on coming back to Join, and the create error 0 to 86px; nothing moves on a reopen after either was up. The Welcome page's header and form glide 1s `(0.2,0,0,1)` when typing starts or stops, measured from where they were shown, and "or start your own" leaves the layout at once and fades out 0.6s with y 12 (`welcome.rs`) |
| Press scale | `@gryt/ui` buttons, tiles | `--gryt-dur-spring` `ease-spring` | yes (`press_scale.rs`, drawn with `ui::scaled`) |
| Splash | `AuthLoadingOverlay` | runner 1.4s easeInOut, line crossfades 0.25s, fades out 0.45s easeInOut | part: the runner, and the fade out once the account is read (`first_run.rs`); the line swaps where Gryt crossfades it |
| Spinner | `animate-spin` | 1s linear | yes (`ui::spinner`) |
| Skeleton pulse | `animate-pulse` | 2s | yes, off the clock so every bar pulses together (`skeletons.rs`) |
| Tour spotlight | `OnboardingTour` | top/left/size, dur-spring ease-spring | yes, retargets from where it's drawn (`tour.rs`) |
| Guide owl | `GuideOwl` | its own tweens | yes: `owl.rs` paints Core's `guide_owl::scene` and runs the same tweens, flight spring, lean, gaze, wander, blink and beak. The bubble's 0.6 scale-in scales its measures, since GPUI can't scale an element |
| Confetti, cheering owl | `.gryt-confetti`, `.cheer-owl` | 3.2s, 1.6s, 0.8s keyframes | yes (`cheer.rs`): the hop and the burst on Gryt's `cubic-bezier(.16, 1, .3, 1)` per keyframe segment; the wings swing to −14° about (1010, 844) on 0.8s ease-in-out alternate, as svgs turned about that pivot; the pieces spin to their `--r`, painted as paths since a div can't rotate |
| Discord import shine | `.discord-import-bar` | 1.6s | yes: a white 45% band sweeps each filled bar on ease-in-out while it runs, none when paused, full or under reduced motion (`discord_import.rs`) |
| Chat poster strip | `.chat-strip-*` | scroll-driven | yes, in `poster.rs`: the list's offset into the poster stands in for the view timeline. The wipe, drift, pill, lift and parallax take Gryt's `exit` ranges, and reduced motion fades the strip over 30–70% |
| Debug overlay | `debugOverlay` | drag with momentum, spring 300/10 | yes: the drag with motion's 0.2 rubber band at the window's edges, the fling (0.8 power, 750ms glide, a 200/40 bounce off an edge), the 300ms fade-in, the hover and drag shadows on 300/10, x springing home on a resize, and the 0.8 pop-in with the 1.02 hover and 1.05 drag scale on the same spring (`debug_overlay.rs`). Gryt's exit never plays, since nothing wraps the panel in `AnimatePresence` |
| Theme editor motion preview | `theme/motion` | the draft's curve | yes |

The 0.98 on dialogs and menus scales the overlay about its popup, the last child of `ui::scrim`
or `ui::backdrop`. The scrim's fill sits in `ui::Unsettle`, which undoes the scale, so it only
fades, like Gryt's backdrop. Hit areas stay unscaled. Server Doctor's running check is `ui::spinner` now,
not a still mark.

### Drag to reorder

| What | TS | Have |
|---|---|---|
| Channels, folders | `ChannelList`, native drag | yes, moves on the drop |
| Rail servers | `sidebar.tsx` `Reorder`, whileDrag scale 1.1, spring 400/30 | yes, moves on the drop; the lift is 1.1 on 400/30 with the shadow (`rail_order.rs`) |
| Voice tiles | `VoiceView` dnd-kit | yes |
| Pinned DMs | `DmSpaceList` `Reorder` | yes, `drag_list.rs` |
| Poll options | `PollDialog` `draggable` on the grip | yes, `drag_list.rs`, by the grip |
| Role rows | `ServerRoleEditorTab` dnd-kit, 0.85 while dragged | yes, `drag_list.rs`; the owner stays put |
| Composer attachments | `ChatEditor` `draggable` when more than one | yes, `drag_list.rs`, sideways |

`drag_list.rs` is `Reorder.Group` for all four: the row follows the pointer along the list, the
others step aside on `LIST`, and on release the held row springs from where it was let go with
the pointer's speed over the last 100ms. HTML drag and drop there shows a ghost and moves on the
drop; here those two move like `Reorder` too. Driven without a mouse by `pointer press|hold|release
x y`, with `bounds drag-<list>-` for the rows and `reorder` in `state` for the drag.

### Resize

| What | TS | Have |
|---|---|---|
| Voice panel grip | `VoiceGrip` | yes (`voice_grip.rs`) |
| Picture crop | `PictureCropDialog` | yes |
| Video pop-out window | Electron | yes |
| The window | OS | yes |

The member list, thread panel and DM panels are fixed widths in Gryt, with no handle.

## GPUI limits

- A covered window doesn't render, so nothing animates there; on return it jumps to where
  the clock says. Springs land on their curve; `with_animation` resumes by its start time.
- Scale is paint-only (`Window::with_element_scale`, `ui::scaled`): layout and hit areas stay
  where the unscaled element is.
- Hover styles switch at once. `fade::fill` wraps a `Stateful<Div>`, keeps a spring in GPUI's element state and sets the colour at paint, reading hover off the element's hitbox.
- No scroll timeline, no blur filter on a subtree, no HTML drag and drop. `on_drag` /
  `on_drop` are GPUI's own, and the source isn't told when a drag ends: `drag_list` hears the
  release as a mouse-up on its list, inside or out.
- Layout happens before measuring: an element entering is drawn invisible for one frame
  before it can move from where it was (`channel_motion.rs`).
- Reduced motion: `reduced_motion.rs` reads macOS Reduce motion or Windows' animation effects every 2s, and while it's on every `gryt_core::spring` lands on its target at once. `GRYT_RS_REDUCE_MOTION=1` or `0` overrides it. `theme::spring` (channel rows) does too, and so do `press_scale.rs` and every one-shot `with_animation`, through `theme::once`. The spinner and the splash runner keep moving, as `animate-spin` does in Gryt.
