# Embeds

What the client does with a URL in a message, found while porting
`EmbedRenderers` and `EmbedConsent`.

## Twelve kinds, eight of which run somebody else's JavaScript

`getEmbedType` tries the sites first and the file extensions last, so a
YouTube link that happens to end in `.png` is still a YouTube link. The order
is Twitch, YouTube, Vimeo, TikTok, Instagram, Spotify, SoundCloud, X, then
image, video, audio, then `link`.

`THIRD_PARTY` holds the eight that are iframes, and each names the host the
consent card shows — `youtube-nocookie.com` for YouTube, `platform.twitter.com`
for X. Those are the hosts the embed actually loads from, not the host in the
link, which is the point: the card is checkable.

## A picture from elsewhere is asked about too

`fileFromElsewhere` compares the URL's host against the server's own and asks
about anything that isn't ours. The reason is in its comment: a file on
another site is fetched by every reader's app, so that site sees who read it.

It compares `URL.host`, which keeps the port. Two dev servers on `127.0.0.1`
at different ports are different hosts to it, which is what you want.

`link` is never asked about, because our own server unfurls it.

## Trust is per site and per device

`trustedEmbedHosts` is a list in the user's settings, and the card's second
button adds one host to it. Its own comment says why per site: trusting
YouTube is not trusting whatever else gets linked. Settings -> Chat turns the
asking off everywhere instead, and it is off by default
(`autoLoadEmbeds: false`).

## Dismissing is per message and per URL, and capped at a thousand

`dismissEmbed` writes `${messageId}:${url}` into `localStorage` under
`gryt:dismissed-embeds` and drops the oldest when the list passes 1000.
Editing a message clears its entries, which is what the dialog means by "Edit
the message to bring it back".

## The image embed asks the server for the picture's size

`/api/media/metadata?url=` answers width and height so the box is the right
shape before the bytes arrive, and `imageEmbedSizeCache` keeps it for the
session. `onLoad` fills the cache from `naturalWidth` as well, so the metadata
call is an optimisation rather than a requirement.
