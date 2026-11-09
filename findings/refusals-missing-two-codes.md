# Two refusals get a Retry button that can never work

Found 2026-11-09, porting `ServerLoadingStates.tsx`.

## What the set is for

`ServerLoadingStates` keeps a list of errors where the server answered and
said no, and hides the Retry button for them. Its own comment says why:

> Failures where the server answered and said no. Retry asks the same question
> and gets the same answer; signing in or a moderator is what changes it.

```ts
const REFUSALS = new Set([
  "identity_tier_refused",
  "join_refused",
  "banned",
  "membership_required",
]);
```

A code in that set gets the heading "You can't join this server" and no
button. Anything else gets "Failed to load server" and a Retry.

## What the server actually sends

`packages/server`, `src/socket/handlers/join.ts`, emits five codes on the join
path:

| line | code | in `REFUSALS` |
|---|---|---|
| 429 | `identity_tier_refused` | yes |
| 460 | `join_refused` | yes |
| 473 | `join_refused` | yes |
| 618 | `approval_pending` | **no** |
| 626 | `invite_required` | **no** |

So the two that mean *this server does not let strangers in* are the two the
client treats as a loading failure.

## What that looks like

Reproduced here against a local server with `join_policy = 'invite'`, joining
with a key it had not seen:

- Heading: **"Failed to load server"**
- Body: "Invite required to join this server."
- A **Retry** button.

Retry re-runs the handshake and is refused again, forever. The same goes for
`approval_pending`, where the server's own message is "This server admits
people by request. Yours is with the moderators." — and a moderator is
precisely what changes it, which is the case the comment above `REFUSALS`
describes.

`banned` and `membership_required` are in the set but do not appear in
`join.ts`; they presumably come from elsewhere on the socket.

## The fix

Add both to the set:

```ts
const REFUSALS = new Set([
  "identity_tier_refused",
  "join_refused",
  "banned",
  "membership_required",
  "invite_required",
  "approval_pending",
]);
```

That alone changes the heading to "You can't join this server" and drops the
button, which is right for both. Whether `approval_pending` then deserves its
own wording — it is a *wait*, not a *no* — is a separate call, and the
server's message already carries it.

## In the Rust port

`crates/gryt-desktop/src/states.rs` carries the set as it is, unchanged, so
the port matches today's behaviour rather than quietly fixing it. When Gryt's
set changes, change that one too.
