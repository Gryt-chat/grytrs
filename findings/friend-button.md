# The friend button

`utils/friendButtonSteps.ts`, `FriendButton.tsx` and
`FriendRequestDialog.tsx`, ported as `friend_button.rs` in Core and in the
client. GRYT-1573, on top of GRYT-1471.

## A state machine with the copy attached

`friendButtonSteps` is a switch over the five friend states that returns the
buttons and what each one should say. The hint is a field on the step:

```ts
/** The longer explanation: a tooltip where there's no room for a caption, a caption where there is. */
hint: string;
```

So the same string is a tooltip in the compact header and a caption on a
card, and there's one place to change it.

Four states offer one button, incoming offers two, and being friends offers
none.

## Only one step asks before it fires

```ts
/** Set only for an action that shouldn't fire on the first click. */
confirm?: FriendStepConfirm;
```

Today that's cancelling your own outgoing request:

> Cancel friend request? / Cancel your friend request to Kari? /
> **Cancel request** / **Keep waiting**

"Keep waiting" rather than "Cancel", because a dialog about cancelling
something would otherwise have Cancel on both buttons meaning opposite
things.

Accept and decline don't ask. The request is already in front of you, and
either answer is one you meant.

## The caption is a side effect of there being one step

```tsx
{/* The only step with a confirm today is outgoing's cancel, so this doubles
    as its caption -- room the compact header, sharing a row with Call, hasn't got. */}
{!compact && steps.length === 1 && steps[0].confirm && (
```

Three conditions, and the comment says the third is standing in for "is this
the outgoing state". Keep it as written. If a second confirming step ever
lands, this one keeps working where a state check would not.

## `confirm` is not a server action

```ts
/** "confirm" isn't a server action -- it only ever runs confirmServerFriend. */
action: FriendAction | "confirm";
```

Four of the five actions emit a socket event. `confirm` writes to this
device's book and sends nothing, because the server already thinks you're
friends. What you confirm is your own record of the friendship, which is
GRYT-1471's gap showing up in a button.

## A request already answered still opens

```tsx
{state === "incoming" || state === null ? (…buttons…) : (
  <span className="text-gryt-muted">You&rsquo;ve already answered this one.</span>
)}
```

The toast's button opens the dialog by id, and by the time somebody clicks
it they may have answered on their phone. `state === null` is a state this
device hasn't worked out yet, and it still offers the buttons. A client that
hasn't loaded the list shouldn't tell you that you already answered.

## The toast carries the server name

```ts
`${name} wants to be friends, on ${serverName}.`
```

A name alone could be two different people on two servers, which is the same
reason the conversation list and the friends list both name theirs.
