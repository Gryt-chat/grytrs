# How loud somebody is

Found while porting `SpeakingHalo`, and while deciding what the rest of the
voice rows are blocked on.

## This port invented its own loudness curve

`main.rs` had:

```rust
fn unit(db: f32) -> f32 {
    ((db + 60.0) / 60.0).clamp(0.0, 1.0)
}
```

A -60 dB floor and a 0 dB ceiling. Gryt's `volumeToLevel` is

```ts
const t = (db - VOLUME_FLOOR_DB) / (VOLUME_CEIL_DB - VOLUME_FLOOR_DB);
```

with the floor at -55 and the ceiling at **-12**, not 0. The comment above it
says why: linear in dB rather than amplitude, so the range is not spent on
sounds too quiet to see.

The gap is not small. Ordinary speech sits around -20 dBFS, which the invented
curve puts at 0.67 and Gryt's at 0.81. Nothing in this port ever reached full
on a human voice, because 0 dBFS is a clipped signal.

The smoothing was wrong in the same direction. `SpeakingHalo` runs

```ts
smoothed += (level - smoothed) * (level > smoothed ? 0.45 : 0.1);
```

Quick up, slow down, so a syllable shows and the gap between two does not.
The port had a flat 0.35 both ways: slower to show a syllable and four and a
half times quicker to drop between them.

Both are gone. The curve is `speaking::volume_to_level` now and the step is
`speaking::smooth`.

The speaking ring fires at `level > 0.25`, which against the old curve was
-45 dBFS and against the real one is -44.25. That one barely moved, which is
why nothing looked wrong.

## `TILE_HUES` is not in this checkout, and the working tree says otherwise

`SpeakingHalo` colours the disc `hsl(hueFromId(id) 60% 62%)`, out of
`TILE_HUES`. That constant used to live in
`src/packages/common/src/utils/generatedAvatar.ts`, and the file is still
there in the shared checkout's working tree with

```ts
export const TILE_HUES = [280, 24, 170, 330, 210, 140, 350, 45, 260, 195];
```

On `origin/main` that line does not exist. `TILE_HUES` moved into
`@gryt/owl`, which the superproject does not carry as a submodule, and the
working-tree file is the old copy left behind.

So the array above is history, not the current values, and a port that
copied it would be wrong without ever failing. The disc here uses this port's
own per-person colour, and says so where it is drawn.

This is the submodule-staleness trap in a new shape: the file existed, parsed,
and gave a confident answer.

## What the rest of the voice rows are blocked on, and what is not

Read in one pass rather than one row at a time, because they fail for two
reasons and it is worth knowing which.

**A video surface**, which GPUI has no element for:
`FocusedVideoView` and `ShareTileBar` are chrome over a `<video>`, and
`VoiceView`'s share half pins one.

**A capture API**, which this client has none of:
`ScreenShareControl` and `ScreenSharePickerModal` go through Electron's
`desktopCapturer`, `ScreenAudioSourcesModal` through its per-application
audio, and `CameraControl` / `CameraPreview` through `getUserMedia`.

**A device list.** `MicMenu` and `HeadsetMenu` fill a `Select` from
`enumerateDevices`. The voice engine here takes a device *name* and matches it
with `strstr` in `gv_device_start`, but never lists what it found. So these
are not blocked on a browser API — they are blocked on one engine command
nobody has needed yet.

**Not blocked at all:** `DeviceSwitchModal`, which reads like a device picker
and is not. It is the "you have been disconnected because you joined from
another device" notice, driven by a `voice:device:disconnect` event. It has
its own row now.
