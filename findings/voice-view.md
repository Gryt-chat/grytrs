# The call panel

Found while porting `VoiceView.tsx`.

## The default tile layout is bento, and this port has been drawing the other one

`settingsStorage.ts` ships `voiceTileLayout: "bento"`. Every branch in
`VoiceView` that uses `computeGridLayout`, `computeShareLayout`,
`gridCapacity` or the hero-and-PiP split is behind `voiceTileLayout !== "bento"`,
so on a fresh install none of them runs. What runs is `computeBentoLayout`,
190 lines in `lib/bentoLayout.ts` that pack shares, cameras and avatars into
one area with a cost function over their shapes.

`voiceLayout.ts` was ported here first, and `PORT.md` never had a row for
`bentoLayout.ts` at all. So the grid this client draws is the one somebody
sees after changing a setting, not the one they see on opening the app.

The two are not small variations of each other. `computeGridLayout` searches
column counts and gives every tile in a row the same box; the bento rule gives
a screen share six times an avatar's weight and lets a row hold tiles of
different sizes.

## The grid's capacity is the last count that fitted, not the first that did not

```ts
for (let k = 1; k <= Math.min(count, 49); k++) {
  const { tileHeight } = computeGridLayout(width, height, k, rule);
  if (tileHeight >= MIN_READABLE_TILE_HEIGHT) capacity = k;
}
```

It keeps going past a failure. That is deliberate: the column count changes as
`k` grows, and a taller row can come back. Nine people in a narrow panel are
one above two above two above two above two; eight are four rows of two, and
the rows are shorter. Stopping at the first `k` under 110px would cap the grid
below what actually fits.

49 is the ceiling, which is seven by seven.

## The overflow tile costs a real person a slot

`visiblePeople` is `slice(0, Math.max(1, capacity - 1))`. Ten people into nine
slots is eight faces and a "+2", not nine faces and a "+1". The tile takes a
slot like any other, so the geometry does not change when it appears.

The `Math.max(1, ...)` is why a one-slot box still draws somebody: a capacity
of 1 would otherwise give the whole grid to the "+N" tile.

## Marking yourself as still there resets to zero, not to the warning

`useAloneInCall`'s `stay` sets `secondsAlone` back to 0 rather than to
`ALONE_SECONDS - WARN_SECONDS`. Its comment says why: the SFU restarts its
whole clock on `still_here`, so a countdown that reappeared at 30 would count
down to nothing.

The two clocks are separate on purpose. `ALONE_SECONDS = 120` here is only a
fallback for an SFU too old to send its own, and `0` from the SFU means it
does not end calls — in which case nothing counts on this side either, which
is the disagreement GRYT-715 removed.

## The call bar reaches outside the panel it floats in

```ts
left: -12, right: -12,
```

The comment: at preset 1 the bar needs 334 of its 352 pixels. The panel's
`p-3` would leave it 328. So the bar hangs 12px over the padding on each side
and the panel does the clipping.

That is the constraint behind preset 1 being 352 rather than a round 350.

## The panel's width is one number with a floor under it

`shownVoiceWidth` is `min(stopWidth(size, room) + 16, room - MIN_CHAT_WIDTH)`.
The 16 is the gutter to the chat, and `MIN_CHAT_WIDTH` is 200. Under
`VOICE_PRESET_1 + 16 + 360` of room there are no presets at all and the call
is full or hidden, nothing between.

So a window narrow enough never shows the two side by side, and the preset the
person picked is remembered rather than discarded — it comes back when the
window widens.
