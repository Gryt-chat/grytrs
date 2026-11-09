# The call bar's four states

Found while porting `controls.tsx` and `CallControlButton`.

## Blocked is not disabled, and it is not off either

`CallControlButton` has four states and they mean different things.

- **idle** rests on the bar's own neutral fill.
- **off** is your own: `--gryt-danger-4` under `--gryt-danger-11`.
- **live** is you sending more than your voice: `--gryt-success-6` under
  `--gryt-success-11`.
- **blocked** is an admin's no: the *neutral* rest fill, danger text at 60%,
  `cursor: not-allowed`, and a 9px padlock in the corner.

Blocked keeps the resting fill on purpose. Red would read as "you muted
yourself", and the padlock is what says somebody else did it. The colour alone
never carries the refusal.

`controlState(blocked, off)` is two lines and its whole content is the
precedence: an admin's no wins over your own off.

## A blocked control refuses out loud

`handleMute` does not silently do nothing:

```ts
if (isServerMuted) {
  toast("You are server muted by an admin.", { icon: <PiMicrophoneSlashFill size={18} />, id: "server-muted" });
  return;
}
```

With an id, so pressing it five times leaves one toast rather than five.

## Leaving says two different words for two different things

`inACall ? "Hang up" : "Leave"`, with `PiPhoneDisconnectFill` against
`PiSignOutFill`, and GRYT-1785 behind it. A call is hung up; a voice channel
is only left — you were never ringing anybody.

It is also the only solid red in the bar, with its own class rather than a
state, "so it reads as leaving rather than as another toggle".

## Hanging up stops the camera inside `disconnect`, not next to it

```ts
function handleDisconnect() {
  // Camera and screen share are stopped inside disconnect(), so every way of
  // leaving gets it rather than just the ones with a button. GRYT-305.
  playDisconnect();
  disconnect(onDisconnect);
}
```

A dropped connection, an admin disconnect and the rail's own leave all go
through the same teardown. Putting the camera stop in the button would have
covered one of the three.

## A split control exists because there is a menu

`SplitControl` is a pill holding an arrow and a button. Its fill is the
control's state — neutral at rest, green when live — and the arrow is
transparent until its menu is open. Muted reddens only the inner circle; live
greens the whole pill.

So the pill is not decoration around a button: it is the thing that makes the
arrow and the button read as one control. Drawing it without the arrow, for
a port with no menu behind it, would be a shape that means nothing — which is
why the mic and the headset here are solo buttons until `MicMenu` and
`HeadsetMenu` land.
