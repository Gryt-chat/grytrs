# Forum channels

Found while porting `ForumView` and `useForum`.

## A current server sends both author fields

`fromWire` does `created_by ?? creator_server_id ?? ""`, with a comment
saying a server older than 1.10.22 sends only the second. What the comment
does not say is that a **current** one sends both.

A serde `alias` is not `??`. Mapping `creator_server_id` onto `created_by` as
an alias made every `forum:topics:list` fail to decode:

```
forum:topics:list unreadable: duplicate field `created_by`
```

The list silently stayed empty and the status line carried the reason. Two
fields and a method, the way the TypeScript has it, is the port.

Worth knowing for every other `??` fallback in this codebase: an alias works
only while exactly one of the two spellings arrives.

## The index is refetched, never patched

`useForum` re-emits `forum:topics` on create, update and delete rather than
appending the row it just got. Its own comment: "so the list stays live
without holding every topic." `forum:topic:created` carries nothing the list
needs — it is a signal, not a payload.

## The composer closes on the server's word, not on the click

`createTopic` clears nothing. The dialog closes when `createdToken` moves,
which happens only once the server accepts. A refusal keeps the title, the
body and the tags, and shows why in an alert above the buttons.

## A solved topic is answered even with no replies

`matchesFilter`'s comment: the author settled it. So Unanswered is
`reply_count === 0 && status === "open"`, not just "no replies".

And All leaves closed topics out, which is why Closed is a filter of its own:
without it there is no way back to them.

## The counts are over everything, not over what is shown

Each filter's number counts the whole topic list, so picking Solved does not
make the other four read zero. The tag chips narrow what is drawn without
touching the counts either.

## 4000 characters, checked twice

`BODY_MAX` mirrors the server's cap so an over-long post is caught before a
round trip, and the alert counts how far over it is rather than just
refusing.
