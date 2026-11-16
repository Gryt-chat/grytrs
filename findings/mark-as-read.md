# Mark as read, and hiding a conversation

Found while porting `MarkAsReadItem.tsx` and `hideConversation.tsx`.

## Marking a whole server read stops at 33 channels

The server scope walks this device's own unread map and sends one `read:set`
per conversation:

```ts
for (const id of getUnreadSnapshot().get(host)?.keys() ?? [])
  sockets[host]?.emit("read:set", { conversationId: id });
```

A synchronous loop, so they all leave in one tick. On the other end,
`read:set` carries `RL_SET`:

```ts
const RL_SET = { limit: 60, windowMs: 60_000, scorePerAction: 0.3, maxScore: 10, scoreDecayMs: 1500 };
```

The score limiter decays by `Math.floor(timePassed / 1500)`, which is 0 for a
burst that arrives in the same millisecond. So 33 emits get through
(0.3 × 33 = 9.9) and the 34th is 10.2, over the cap. The handler returns
without writing and without answering, so nothing reaches the client.

The badge still clears, because `markServerRead` runs locally first. The next
`read:list` brings the unmarked ones back. 60 in a window never comes into it;
the score cap bites at half that.

`countUnreadInUnopenedChannels` counts every channel somebody can see and has
never opened, so a new member of a server with 34 channels is over the cap on
the first connection.

## The two emits in one click disagree about an empty payload

`read:set` with no `conversationId` returns early and writes nothing. Its
docstring reads the other way — "Read up to a message, or with none,
everything there" — which is about `messageId`, not about the conversation.

`mentions:seen` with `{}` does mean all of them, and the client leans on that:

```ts
// No conversation means all of them, which the server has always read
// that way — so one emit rather than one per channel.
sockets[host]?.emit("mentions:seen", {});
```

One click sends both. Half of it is a single emit for the whole server and the
other half is one per channel, for no reason you can see from the call site.

## The rail and this menu count mentions differently

`useMentionTracker` has two server totals. `visibleServerMentionCount` leaves
muted channels out, and the rail uses that one. `serverMentionCount` keeps
them, and `waitingIn` uses that, with a comment pointing at GRYT-1465.

So the rail can read zero while Mark as read is still live. That is on
purpose, since a muted naming is still something you can be finished with.
The two numbers are a step apart and nothing on screen says so.

## Opening a channel and marking it read are different writes

`serverView` emits `read:set` on whatever is open, with no message id. That is
all it does. Mark as read on the same channel also sends `mentions:seen` with
`includeThreads: true`, and clears the thread trackers on this device.

The split is deliberate, and `readConversation` says why:

> Threads and all, which opening the channel deliberately does not do
> (GRYT-1014). This is somebody saying they are finished with it.

## Hiding clamps to now so a clock that went back cannot strand a row

`isBackFromHiding` compares the last message against
`Math.min(hiddenAt, now)`. Without the clamp, a machine whose clock was ahead
when something was hidden would store a stamp in the future, and no message
would ever be later than it. The row would be hidden for good with no way back
except the Hidden group.

## Hiding marks the conversation read, for the badge

```ts
markChannelRead(host, conversationId);
```

Its comment: otherwise a badge counted for a row nobody can see, and the
server's own dot kept pointing at a conversation that is not in the list. The
count is per server, so one hidden row with three unread leaves the rail
showing three and nothing to click.
