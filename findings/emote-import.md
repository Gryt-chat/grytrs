# Importing emotes

Found while porting `EmoteImport`.

## Everything goes through the Gryt server, including the download

A pasted link is never fetched by the client. `emoteImportSources.ts` turns
it into a path on our own server — `/api/emojis/bttv/user/:id`,
`/api/emojis/emojigg/pack/:slug` and three more — and the file comes down
`/api/emojis/bttv/file/:id` or `/api/emojis/emojigg/file?url=`.

The preview is the one exception: `previewUrl` points straight at
`cdn.betterttv.net` or `cdn3.emoji.gg`, so the picture in each row is fetched
by the reader's app.

That is the same shape as `EmbedConsent` guards elsewhere — a third-party
host seeing who opened something — and here it happens without asking,
inside a settings tab. Different situation: this is an admin who just pasted
that site's link, so they already know they are talking to it. Worth knowing
rather than worth changing.

## emoji.gg is scraped, not read from an API

`/api/emojis/emojigg/pack/:slug` fetches the HTML page and runs
`parsePackPage` and `OG_TITLE_RE` over it. So the import breaks whenever
emoji.gg changes its markup, and nothing will say so except an empty list.

It also means an unknown slug does not 404 the way an API would. Asking for
`/pack/5340-blob-pack`, which is not a real pack, came back `200` with the
site's homepage listing and the title "Discord Emojis | Discord & Slack Emoji
List". A real pack, `625320-hamster`, came back with 14 emotes and the title
"Hamster".

## Two validateName functions, one word apart

`emojiFileUtils.validateName` and `emoteImportUtils.validateName` are the same
function with the same signature and the same three checks. The only
difference is the duplicate warning:

- upload: `Duplicate in selection — last one wins.`
- import: `Duplicate name — the animated one is imported.`

Both are right for their screen — the upload box really does let the last one
win, and the import really does pick the animated one. But they are two copies
that have to be changed together, and the shared half is the other 90%.

`EMOJI_NAME_RE` is declared in both files too, identically.

## Animated wins a shortcode, and the loser stays visible

`preferredOfDuplicates` picks the animated one when a listing claims the same
shortcode twice, and its comment gives the reason: you can always look at a
GIF's first frame, and you cannot animate a PNG.

The row that loses is not dropped — it stays in the list unselected, so
somebody can pick it instead. That is the whole reason the dedupe sets
`selected` rather than filtering.

## The profile listing is cut at the server

`/api/emojis/emojigg/user/:username` stops after a fixed number of pages and
sends `truncated: true`. The client turns that into a sentence rather than
letting a short list look complete.
