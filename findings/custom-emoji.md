# Custom emoji

Found while porting the picker and the shortcode list.

## The picture URL is keyed by name, and marked immutable

`GET /api/emojis` answers `[{name, file_id}]`. The client reads both and then
throws `file_id` away:

```ts
// emojiData.ts
export function getCustomEmojiUrl(serverHost: string, name: string): string {
  return `${getServerHttpBase(serverHost)}/api/emojis/img/${encodeURIComponent(name)}`;
}
```

`setCustomEmojis` maps each row to that URL and keeps `name`, `emoji: null`,
`isCustom`, `url`, `tags: []`, `aliases: []`. Nothing anywhere reads `file_id`.

The route that serves the picture sets:

```ts
res.setHeader("Cache-Control", "public, max-age=604800, immutable");
```

So the URL isn't content-addressed but is promised never to change. Delete
`foo` and upload a different picture under the same name, and every client that
already fetched `/api/emojis/img/foo` keeps drawing the old one for up to a
week. A reload won't help: `immutable` tells the browser not to revalidate even
on refresh.

Rename makes the same hole a different way. `renameEmoji` carries the old
`s3_key` over:

```ts
INSERT OR REPLACE INTO emojis (name, file_id, s3_key, ...) VALUES (newName, existing.file_id, existing.s3_key, ...)
DELETE FROM emojis WHERE name = oldName
```

The row moves, the file doesn't, and the name it was stored under is now free
for somebody else to upload to.

`file_id` is already in the response and already a fresh uuid per upload, so
`/api/emojis/img/:name?v=<file_id>` would close it without a migration. The
list route itself sends `Cache-Control: no-store`, so a new `file_id` reaches
the client on the next fetch.

Not fixed here. This repo is the Rust port, not Gryt.

## A still emoji is AVIF

`processEmojiToOptimizedImage` resizes to 128px high and then branches on the
input type:

- `image/gif`, `image/webp`, `image/avif` → `.webp({ effort: 6 })`
- everything else (png, jpeg, svg) → `.avif()`

So most of what people upload comes back as AVIF, which GPUI can't decode — the
same wall as `findings/avif-avatars.md`. The test emoji on the dev server went
in as WebP by uploading them as SVG through sharp's animated path, which is not
what the route does for an SVG.

Anything that wants custom emoji to draw in this client needs an AVIF decoder,
not a change here.

## `GET /api/emojis` takes no token

It's the only emoji route that doesn't. `fetchCustomEmojis` sends no auth
header and the route has no `requireBearerToken`, so a server's emoji names and
pictures are public to anyone who can reach it. Deliberate, as far as I can
tell — the picker needs them before a member has joined.

## In a message, a shortcode stays a shortcode here

`MarkdownRenderer` swaps `:name:` for an `<img>` mid-line. A GPUI text run
takes no inline picture, and a row of elements per line breaks wrapping at
every boundary (`GPUI.md` records that as the reason the Markdown renderer is one text element per line). So the port draws custom emoji in
the picker and the shortcode list, and leaves `:name:` as text in the message
itself.

## The rename error line has no colour

`EmojiList` draws the refusal under the box as `<span className="text-xs"
style={{ lineHeight: 1.2 }}>`. No colour class, so it inherits `--gryt-text`
and reads like the rest of the row rather than like an error. Every other
refusal in the client is on `--gryt-danger-11`.

The port matches it. Changing it is a one-line change in the real client, not
here.

## The client and the server word the rename refusal identically

Both say `":name:" already exists.` — the box checks `existingNames` before
sending, and the 409 carries the same sentence in `message`, which
`handleRename` shows raw. So a name taken between the list loading and the
save reads the same as one the box caught. Worth keeping that way if either
side is reworded.

## The server pushes when emoji change

`broadcastCustomEmojisUpdate()` emits `server:emojis:updated` to
`verifiedClients` after every upload, rename and delete. Nothing in the Rust
port listens to it yet: it refetches after its own writes, so somebody else's
change doesn't reach it until the list is asked for again. One socket event
away from being right.

## Uploading confirms the AVIF wall, from the other side

Three PNGs went up through `/api/emojis/stage` and came back as
`image/avif` — 1695, 1047 and 1769 bytes. The ones already on the dev server
were WebP only because I wrote them to disk by hand.

So in a Rust client with no AVIF decoder, every emoji somebody uploads
normally is a blank box, while the handful written around the route draw
fine. The picker and the list look right and are empty where it counts.

## Staging answers with a job, not an emoji

`POST /api/emojis/stage` returns `{jobs: [{ok, job_id, name}]}` and the
conversion happens after. So a client that refetches the list the moment the
POST returns gets the list from before its own upload.

That is what `server:emojis:updated` is for, and without listening to it the
list sits one refresh behind its own writes. Not a Gryt bug — the event is
there and the web client uses it — but it is the thing that makes a
naive port look broken.

## `Retry-After` is passed up so an import can ride out its own limit

`stageEmojiViaXhr` reads the header, clamps it to 60 seconds, and
`uploadOne` waits that long and tries twice more on a 429. Its comment says
why: a pack of any size meets the write limit partway through, and failing
the emoji would lose it.
