# The bug report and feedback form

`reportDialog.tsx`, with `buildReport` and `describeAttached` from
`@gryt/core` and `submit.ts`. Ported as `bug_report.rs` in Core and in the
desktop crate. It posts to `packages/reports` at `/v1/reports`. No Gryt
server sees it.

## What gets sent

The report is built once, and the same object is shown, summarised and
posted. A field the app doesn't know is left off, so a report with nothing known is just `type` and `message`.

The form has two folds. "What gets sent with this" is a short list, and
"Read the exact data" is the JSON itself. The list leaves out five fields the
report can carry: `locale`, `userAgent`, `connected`, `online` and
`networkType`. The desktop app always sends the last three and the user
agent. So the full user agent string goes out with no row in the list. It
does show in the JSON fold. The component calls the list a summary, so this
may be on purpose.

## Logs

The log tail is off until the box is ticked. It's captured the moment
the box is ticked, so what you read in the JSON fold is what goes. The line under the
box changes with it, from "nothing about who you talk to" to "the log may
name servers you connect to".

## Errors

A failed send keeps the message in the box. Each status has its own words:

- 429: "That is a lot of reports at once." With a `Retry-After` it says how
  long, in seconds under 90 and minutes after that.
- 413: too long, trim it.
- 403: "Reports are not being accepted from this app."
- anything else, 400 and 401 included: "Something on our side."
- no answer within 15 seconds, or no connection: check your connection.

## What the port sends differently

- No signature. Gryt signs the body with a key derived for the reports
  service from the identity seed. The port can't derive that key yet, so the
  `X-Gryt-Identity` header is left off. Gryt does the same when signing
  fails, so the service already takes unsigned reports.
- `engine` is `gpui` and the version is the port's own, `0.1.0`. The
  `X-Gryt-App` id is still `desktop`, because the service only takes ids it
  has a key for. So a report sent from the port lands with the desktop ones,
  and `engine` is what tells them apart.
- No locale, OS version, timezone, channel or route. The port has no cheap
  way to read them, so they're left off.

## How it was checked

Against a local stand-in for the service. Nothing went to the real one. With the
answer set to 429 and `Retry-After: 42` the form said "Try again in 42
seconds". 413 gave the trim message, and 202 gave the "Bug report received"
screen. The stand-in logged three POSTs with `X-Gryt-App: desktop` and the
same body the JSON fold showed.

## What the port left out

The field is one line, where Gryt's is a five-row textarea. The log box
ticks, but the port keeps no log, so it attaches nothing. And nothing in the
app opens the form yet. Gryt opens it from the sidebar, from About in
settings and from the game-detection prompt. Here it's
`node scripts/gq.mjs bugreport open bug|feedback`.
