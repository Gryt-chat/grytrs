# The messages space with nothing open

`MessagesHome.tsx`, ported as `messages_home.rs` in Core and in the client.

## Only friends this device added

```ts
for (const p of h.friends) {
  if (!p.confirmed) continue;
```

The page reads the book from `friendList.ts`, not what the server lists. So
a friendship the server claims and you never confirmed stays out of here,
the same as it stays out of the contact rules. The Friends tab is where you
answer it.

## What puts a friend in the In voice section

The member list says somebody is in voice. It doesn't say where, and the
tile exists to send you somewhere:

```ts
const inVoice = friends.filter((f) => f.member?.status === "in_voice" && f.member.voiceChannelId);
```

`voiceChannelId` comes off `server:clients`, which is a different payload
keyed by socket id. Without it a friend in voice falls through to Online,
which is where they belong. A tile with no channel is a button that goes
nowhere.

One tile per channel rather than per person, because friends in the same one
are one place to go. Two people in the same channel are one card with two
rows.

## The summary is two sentences, and either can be missing

```ts
const summary = [
  friends.length === 0 ? "Add friends from a member list, and they show up here." : `${…} of your friends ${… === 1 ? "is" : "are"} online${inVoice.length > 0 ? `, ${inVoice.length} in voice` : ""}.`,
  waiting.length === 0 ? "" : `${…} ${waiting.length === 1 ? "has" : "have"} new messages.`,
].filter(Boolean).join(" ");
```

Three plurals in two sentences, and the voice clause only appears when
somebody is in one. The waiting half names two and counts the rest, so a
busy morning reads "Kari, Ole and 3 more have new messages." rather than a
list that wraps.

A group is named by what it is:

```ts
e.conversation.kind === "group" ? `your group with ${conversationTitle(e.conversation)}` : conversationTitle(e.conversation)
```

Without that, "Saturday raid has new messages" reads as a person.

## The offline face is dimmed

```ts
style={{ width: size, height: size, opacity: offline ? 0.4 : 1 }}
```

The Offline section already says what it is, so the cards in it don't need a
second colour to say so again. The dot keeps its own colour at full strength,
which is what stops the row reading as disabled.

## The voice tile has no speaking ring

```ts
/* A row each, so two games, one game or none all read the same way. No speaking
   ring: you can't hear a channel you aren't in. */
```

The ring on a voice tile elsewhere in Gryt means somebody is talking right
now. Here you aren't in the channel, so the client has no audio to judge it
by. A ring drawn from nothing would never light.
