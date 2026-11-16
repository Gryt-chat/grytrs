# Threads

Found while porting `ThreadPanel` and the protocol under it.

## `thread:create` is idempotent, and that is the whole opening flow

There is no "get the thread for this message". The client sends
`thread:create` with the root message id every time, and the server answers
with the thread that already exists or makes one. Its comment: "a double
click, or two people at once, resolves to one thread. The unique index on
root_message_id is the backstop."

So opening a thread is: send create, take the summary that comes back, then
`thread:fetch` for the replies. Two round trips, and the first one is a write
that usually writes nothing.

## A reply is a `chat:send` with a `threadId`

Not its own event. Which means the whole channel composer works in the panel
unchanged — attachments, mentions, the character limit, the permission
gates — and the TSX says that is exactly why it hands `renderComposer` down
rather than drawing a textarea.

The flip side: a thread reply arrives as an ordinary `chat:new` carrying a
`threadId`, so a client that does not filter draws it in the channel *and*
in the panel. I hit that before adding the filter.

## `thread:updated` rides on the message, not on the thread

The reply count and the activity sort come from a `thread:updated` broadcast
sent alongside the `chat:new`, to the same audience. So a client that is not
looking at the thread still gets its count moved.

## The root rides on the first page only

`thread:history` sends `root` when there is no `before`, and leaves it out of
every later page. Its comment: "sending the root with every page would redraw
the topic above the divider on each scroll."

The root can be missing while the replies are not — deleting it takes the
thread with it, but a blocked sender only hides it, and the panel says so in
its own words.

## `hasMore` is counted before the block filter

`thread:fetch` filters blocked senders out of the page but computes
`hasMore` from the unfiltered length. The comment says why, and it is the
opposite of what `chat:fetch` does: "a page that is entirely blocked senders
would otherwise end the scrollback."

## Closing was unreachable from the apps until GRYT-1396

The panel drew a Closed state that nothing but the API could set. It is in a
menu rather than beside Mark solved for a stated reason: two buttons left the
title 33px of a 380px panel, which drew it as "Th…".

## The consent card does not fit in a 380px panel

Not a port bug — the arithmetic is the same in both. A `link-embed-container`
is `min(420px, 100%)`, so inside the panel it gets about 265px after the
avatar and the padding. The two consent buttons are `whitespace-nowrap` and
together need ~254px, and a flex item's `min-width: auto` keeps them from
shrinking. The text column gets what is left, which is nothing.

The browser wraps no better: `flex-wrap: wrap` on the button row cannot help
while each button refuses to shrink. A link with an embed, opened as a
thread, is unreadable in the panel in both clients.
