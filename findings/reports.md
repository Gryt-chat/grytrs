# The reports queue

`ReportsPanel.tsx`, the Reports tab in server settings. Ported as
`reports.rs` in Core and in the desktop crate.

## Two queues in one answer

`reports:list` is both the request and the reply. The reply carries
`reports`, one card per reported message, and `userReports`, one card per
reported person. An older server leaves `userReports` out, and that draws
the same as an empty queue. People come first, under "People — N", then
messages.

Dismiss goes straight away on both kinds of card. Delete, ban and kick ask
first. Banning from a message card deletes every message that person sent,
in every channel, so the reply removes every card of theirs.

## Message cards ignore permissions

The panel says this near the top:

```tsx
/* The buttons follow the same permissions the server checks, so a role that may
   work the queue but not ban is not shown a button that answers "forbidden". */
const { has } = useServerPermissions(serverHost || "");
```

The person cards do that. Kick and ban only draw for a role that has them.
`ReportCard`, the message card, never reads `has`. It always draws dismiss,
delete and "Delete all messages from user & ban". So a role with
`manage_reports` and nothing else gets a ban button on every message card,
and the server refuses it.

`shots/122-reports-no-ban.png` shows it with only `view_reports` and
`manage_reports`. The person card has dismiss alone. The message card under
it still has all three.

## Message-card buttons have no names

The person card's buttons carry `aria-label`, with a comment saying a
tooltip isn't an accessible name. The three on the message card only have
tooltips.

## Two ways to name a reporter

A person card shows `entry.reporterNickname || getNickname(...)`. The
comment explains why: the live member list no longer has somebody who left,
and a reporter leaving is the usual case.

A message card's "Reported by:" line maps `report.reporters` through
`getNickname` alone. Somebody who reported a message and then left shows up
as whatever `getNickname` returns for an id it doesn't know.

## Encrypted DMs

A report on an encrypted DM is marked `unverified`. The card gets a
"Reporter's copy, unverified" chip, and the delete button turns into
"Close this report", since the server never had the message. Its
confirmation says the message stays where it is, and the toast says
"Report closed".

## What the port left out

Clicking an image attachment opens a lightbox in Gryt, and the port has
none.
