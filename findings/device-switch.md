# Being dropped from voice by your own other device

Found while porting `DeviceSwitchModal`.

## The modal reads two fields and draws neither

`DeviceSwitchData` is `{ message, newDevice? }`. The component stores the whole
thing and then:

- `message` is never rendered. The body is a hard-coded "You've been
  disconnected because you joined from another device." The server's own
  wording, "Disconnected: you connected from another device.", is read off the
  event and dropped.
- `newDevice` drives a whole panel — "New connection from:" over a nickname —
  and the server never sends it. `voice.ts` emits exactly
  `{ type: "device_switch", message }`.

So the panel is unreachable and the field it depends on has no producer. The
port draws it anyway, because the day something does fill it the component is
already right, and a `None` costs nothing.

## Only one device, enforced where the stream is claimed

The check is in `voice:stream:set`, not in a join handler:

```ts
const existingConnection = Object.entries(clientsInfo).find(
  ([otherId, ci]) => otherId !== clientId && ci.serverUserId === serverUserId && ci.hasJoinedChannel,
);
```

So the loser is decided when the *new* device claims a stream id, and the old
one is torn down field by field — `hasJoinedChannel`, `voiceChannelId`,
`streamID`, camera, screen shares — before anything is emitted.

## The notice arrives before the three events that act on it

```ts
existingSocket.emit("voice:device:disconnect", { type: "device_switch", message });
existingSocket.emit("voice:channel:joined", false);
existingSocket.emit("voice:stream:set", "");
existingSocket.emit("voice:room:leave");
```

In that order. A client that handled only the last three would show "the
server ended it" with no reason; this one has the modal up before the status
line changes.

The first emit is the only one that says why. The other three are also sent
when an admin disconnects somebody and when a channel goes away, so they
cannot be read as a device switch on their own.

## `type` is checked, and there is only one kind

`useSocketEvents` gates on `data.type === "device_switch"` before it
re-dispatches. Nothing else on the server sends this event, so the gate has
never done anything — but a second kind would otherwise come out as the same
modal, which would be wrong twice over. The port keeps the gate.
