# Channel and folder permissions

Found while porting `ScopePicker` and `ChannelPermissionMatrix`.

## Inherit is the absence of a row

A cell has three states and only two are ever stored. `withCell` drops the
row when it goes back to inherit, so the rules list is only ever the changes
somebody made. I checked it end to end on the dev server: denying Guest
`read_messages` wrote one row into `channel_permission_rules`, and cycling
the cell twice more removed it.

The cycle is inherit, deny, allow, inherit. Deny first, and the comment says
why: "taking something away is what people open this to do."

## An inheriting cell shows what it inherits

`CellIcon` draws a dimmed tick or a dimmed dash in the middle state, not
nothing. Its comment: "so a column of grey ticks reads as 'this role can
already do all of these'." The whole column tells you what the role has
before any channel rule.

## A template carries no rules on the wire

`scopeSetPayload` sends `{ templateId }` for a template and
`{ custom: true, rules }` for custom. The comment says why the two differ:
"editing one from a channel would change every other channel using it."

So the matrix is only ever sent with Custom. Picking a template and picking
Everyone are both one field.

## Reading denied is a different sentence

`describeRules` pulls `read_messages` deny out and names the roles, because
that case is not "a change to what roles can do here" — it is the channel
disappearing. A role denied reading is shown nothing at all rather than a
locked channel.

An *allow* on `read_messages` falls through to the other branch and is not
counted among "the others" either, so one allow on reading reads as "0
changes to what roles can do here". Odd, but it is what the function does.

## Follow folder is a third thing, not a value

A channel in a folder gets `follow-folder` first in its dropdown, and picking
it emits `server:channels:scope:follow` rather than a scope set. Picking it
while already following does nothing. Anything else picked makes the
channel's scope its own, which is why the client clears `followsFolder`
locally as it sends.

While following, the matrix is drawn greyed out rather than hidden: what the
channel follows is real and worth seeing, and it is edited on the folder.

## The reply names what it is about

Every scope reply carries `channelId` or `folderId`, and the client drops one
that does not match what is open. Its comment: "opening one channel and
quickly opening another paints the first one's rules into the second."

## The row labels live in the client, not the server

The server sends which permissions it will scope, as ids. The words are the
client's `lib/permissions.ts`, 45 of them with a label and a description
each, and `describePermission` falls back to the id for anything it does not
know.

Generating that table caught a live instance of the stale-submodule trap: the
working tree's copy of `permissions.ts` had 37 of the 45, and reading it
would have shipped a short catalogue with nothing to say so.
`scripts/permissions.mjs` reads `origin/main` first for that reason.
