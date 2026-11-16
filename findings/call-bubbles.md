# The call's live layer

Found while porting `CallBubbles`, `IncomingCallCard` and `CallCapsuleFace`.

## The rail capsule is amber until a route answers

`.gryt-call-capsule[data-live="false"]` swaps the green pill for
`--gryt-warning-3` behind `--gryt-warning-6`. Its comment: "so the controls
being there isn't read as the call being there."

The face inside keeps its green double ring either way. So a call that has a
seat but no audio shows a green face in an amber pill, and the card off it
says "Connecting…" rather than a time.

That is three separate things saying the same one, and the port needed all
three to be honest: the engine being spawned is not the same as audio
flowing.

## A bubble's clock starts when a route answers, not when you joined

`useCallClock(live, key)` sets `since` on the change to `live`, and the
capsule passes the real "audio is flowing" flag. So the time on the card is
how long you have been able to hear anybody, not how long the seat has been
taken.

## A reply in the call can quote something nobody can see any more

`recent` keeps the last thirty messages so a reply can say what it answers.
A bubble lasts ten seconds. So a reply to something said two minutes ago
quotes it fine, while the bubble it quotes went long before.

That is on purpose: the quote is the context the bubble needs, and the point
of keeping thirty is that the thing being answered does not have to still be
on screen.

## `toPlainNotificationText` runs over the bubble, so a link's text is gone

The bubble shows `plainText(msg.text)`, which turns `[label](url)` into
`label`. But the link card is built from the *raw* text: `const url =
/https?:\/\/[^\s<>)\]]+/.exec(msg.text)` reads `msg.text`, not the plain
version.

Port that the wrong way round and a Markdown link gets a bubble with its
label and no card, because the href the regex wanted was eaten one line
earlier.

## The card falls back to the bubble, and the fallback is the normal case

`LinkCard` returns `children` — the plain bubble — when the preview failed or
has no title. A bubble lasts ten seconds, and a preview that was not already
cached does not come back in ten. So the card is for links to places already
seen in the channel, and a first-time link is a bubble with a URL in it.
