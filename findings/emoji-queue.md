# The emoji processing queue

Found while porting the card in `ServerEmojisTab`.

## The pull is permission-gated and the push is not

`server:emojiQueue:get` runs `requireAuth(socket, payload, { permission:
"manage_emojis" })` and answers only that socket. The broadcast does not:

```ts
io.to("verifiedClients").emit("server:emojiQueue:state", state);
```

`verifiedClients` is everyone who has joined. So a member who may not ask for
the queue is sent it anyway, every time a job moves — within 250ms of each
upload, because the broadcast is debounced by a timer rather than gated.

What that carries: the shortcode of every emoji being uploaded, its job id,
its status, and `error_message`. The last one is the worker's own text. On
this dev server a failed job read `Object not found: staging/c.gif`, which
is an internal storage key.

Nothing here is a credential and nobody outside the server sees it. But the
`manage_emojis` check on `:get` says the queue was meant to be for admins,
and the broadcast hands it to everybody. One of the two is wrong.

Not changed here. This repo is the Rust port.

## A chip's colour prop does nothing

The card draws each job's status with:

```tsx
<Chip tone="neutral" color={j.status === "processing" ? "amber" : "gray"}>
```

`color` is not one of `ChipProps`, so it goes into `...props` and onto the
`<span>` as an HTML attribute. With Tailwind classes on the same element it
changes nothing. A queued chip and a processing chip are the same chip.

The upload box has the same thing twice, on the skipped-files line and on a
row's name warning: `<span className="text-xs" color="yellow">`. Neither is
yellow. The port matches all three.

`tone` is the prop that works, and it has a `warning` value that would do
what the `color` was reaching for.

## Jobs outlive themselves

`listEmojiJobs(150)` returns the last 150 whatever their status, and the
client filters to `queued` and `processing`. Nothing prunes the table, so
`emoji_jobs` keeps a row per upload for as long as the server lives.

## The worker claims a queued job quickly

Three rows written straight into `emoji_jobs` as `queued` were picked up and
failed within a second, because their `raw_s3_key` pointed at nothing. A row
left at `processing` stays there — the worker only claims `queued`. That is
the way to get a stable queue card for a screenshot.
