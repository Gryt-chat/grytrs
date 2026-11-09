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

## The bento rule and the grid rule disagree about how many tiles fit

`capacity` is `gridCapacity(usableWidth, gridAreaHeight, ...)` whatever
`voiceTileLayout` says. Under bento that number comes from a search over
`computeGridLayout`'s equal-row grid, and is then handed to a packer that
lays tiles out by a different rule.

So the bento layout draws exactly as many tiles as the meet grid would have
had room for, not as many as it has room for itself. The two rules only touch
at this one number, and nothing checks that they agree.

## A lone tile is not clamped unless the box is an unusable shape

`clampShapes` only shrinks past 16:9 or 9:16. One person in an 800x600 panel
gets the whole 800x600, which is 4:3 — inside both limits, so the tile stays
full bleed rather than being pulled to a camera's shape.

The shape a kind "wants" is only used to divide a line between tiles. With one
tile there is nothing to divide, so `shapeOf` never comes into it. A phone
camera on its own comes out 4:3, not tall.

## A zero ratio falls through to the kind's own shape

`shapeOf` is `item.ratio || TARGET[item.kind]`. A camera that reports
`width: 0` from `getSettings()` — which happens before the first frame —
gets 16:9 rather than a division by zero. Modelling `ratio` as an optional
number in a language without falsy zero loses that, so the port checks for it
explicitly.

## How this port is checked against the real rule

`computeBentoLayout` searches a few hundred candidate splits and scores each
by summed logarithms, so which one wins can turn on the last few bits. Hand
assertions would only say the output is plausible.

`scripts/bento-fixture.ts` runs the real TypeScript under Node — version 24
strips the types itself, and the file imports nothing — and prints every rect
for 24 cases. `crates/gryt-core/tests/fixtures/bento.json` is that output, and
the Rust is asserted against it to six decimals. Two of the hand-written tests
written first were wrong; the fixture was right.

## A drag writes an order, it does not move anybody

`handleDragEnd` sets `customOrder`, and `orderedItems` is that list filtered
to who is actually in the call, followed by anyone in the call it has not
heard of. Nothing is sent anywhere.

Two things fall out of the merge. Somebody who leaves keeps their place in
`customOrder` — only `orderedItems` drops them — so coming back puts them
where they were rather than on the end. And somebody new always goes last,
which is what stops a stale index from scattering the grid.

## The drag is subordinate to the ranking, not the other way round

`prioritisedPeople` sorts `peopleItems` by rank after the custom order is
applied, and the sort is stable. So dragging somebody above a person with a
camera does not put them above the camera: it puts them first among the people
without one.

Nothing on screen says this. A drag that appears not to have worked has
usually worked, one rank down.

## `SHARE_STRIP_MAX_SLOTS` is a different kind of cap from `gridCapacity`

With a share pinned, the participant strip is six slots flat rather than
however many `gridCapacity` says fit. The strip's height comes from
`computeShareLayout`, so asking the grid would be asking about a box that is
not the one being filled.

Six is not derived from anything. It is the number of faces that stay legible
in a strip under a share at preset 1.

## The grip freezes the room it is measuring against

```ts
const drag = useRef<{ startX: number; moved: boolean; room: number } | null>(null);
```

The comment: widening the call folds the member list, which widens the room
under the pointer. So a drag that read the room every move would find the
target moving away from the pointer as it went, and the stop marks sliding
with it.

The marks are drawn from `drag.current?.room ?? room` for the same reason:
the rules stay where they were when you picked the grip up.

Nothing in this port folds the member list, so its room is a constant and the
freeze changes nothing — but the reason it exists is a layout rule, not a
drag-handling one, and it comes back the moment the column folds.

## A width that is not a stop still knows which stop it looks like

`step` runs `draggedVoiceStop(stop, room)` first when the current stop is a
number. So the arrow keys from a hand-dragged 600px go to Full, not to
whichever index an exact-match search failed to find.

Without that, every arrow press after a drag would do nothing, because
`findIndex` would return -1 and `marks[Math.max(0, -1 + by)]` lands back at
Hidden.

## The grip sits in the gap, except where there is no gap

`left: stop === "full" ? -3 : -19`. At every other stop it is centred in the
16px gutter between the panel and the chat; at Full the panel takes the whole
middle and there is no gutter, so it tucks against the edge instead.

`xIn` subtracts the same 8 that centres it, so the pointer's x and the width
it sets agree about where the grip is.
