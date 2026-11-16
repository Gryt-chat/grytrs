# Reporting a person

`ReportUserDialog.tsx`, with `useReportUser.ts` behind it and the block list
from `useBlocks.ts`. Ported as `report_user.rs` in Core and in the desktop
crate.

## What it does

The dialog asks "What happened?" and won't send an empty reason, or one over
1000 characters. The count is JS `length`, so an emoji counts as two. Under
the field is an offer to block them as well. It starts ticked, and it isn't
drawn at all for somebody you've already blocked.

Report sends `user:report` and closes. The block goes out at the same time
and doesn't wait for the report, so it still works on a server too old for
`user:report`. Blocking also hides a DM with them on this device.

## Every refusal reads as "too old"

The hook waits six seconds for `report:user_submitted` or
`report:user_already_reported`. If neither comes, it says:

> This server is too old to take reports about a person

The server refuses through `chat:error`, and the hook doesn't listen for
that. `reports.ts` sends `chat:error` for:

- `User not found`
- `You cannot report yourself`
- `Keep the reason under 1000 characters.`
- `Failed to submit report` when the insert throws
- a rate limit, as `{ error: "rate_limited" }`

The strings land in `useChat`'s handler as a chat error toast, and six
seconds later the "too old" toast follows, on a server that's current. The
rate limit takes `useChat`'s rate-limit branch instead, which starts the
countdown on the chat composer. I got that last part from reading the code.

A missing `report_messages` permission comes back from `requireAuth` as
`server:error`, and that ends in "too old" as well.

Checked against the dev server with a made-up id. It answered `User not
found`, and the "too old" toast came after it. Both are in
`shots/123-report-user-too-old.png`. The refusal is under the server name,
where the port puts it, and the toast is in the bottom right.

## What the port left out

Gryt's field is a three-row textarea that wraps. The port's field is one
line, so a long reason runs off to the side. A member card's Report button
isn't ported yet, so nothing opens the dialog except
`node scripts/gq.mjs reportuser open <id> <nick>`.
