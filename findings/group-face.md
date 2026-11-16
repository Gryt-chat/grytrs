# A group's face

`GroupFace.tsx`, ported as `group_face.rs` in Core and in the client.

## Rounded rather than round

```ts
/**
 * A group's picture, or up to four of its faces when nobody has uploaded one.
 * Rounded rather than round, scaled off --gryt-radius-md, so a group never reads as a person.
 */
```

Every other face in Gryt is a circle. A group is a rounded square, and the
radius scales with the size rather than being fixed:

```ts
// The radius-md a 32px server icon has, kept in proportion at this size.
const radius = `calc(var(--gryt-radius-md) * ${size / 32})`;
```

So a 72px group face and a 40px one are the same shape, not the same corner.
A fixed radius would make the small one nearly circular and the large one
nearly square, and both would stop reading as the same thing.

## Three faces don't split evenly

```ts
// Three faces: two on top and one across the bottom, so no cell sits empty.
const AREAS: Record<number, string> = { 1: '"a"', 2: '"a b"', 3: '"a b" "c c"' };
```

One fills it, two split it down the middle at full height, and four make a
two by two. Three is the odd one. `"a b" "c c"` puts the third across the
whole bottom row rather than leaving a quarter blank.

The comment is what makes that survive a port. GPUI has no grid, so the cells
have to be computed by hand, and the obvious arithmetic gives three quarters
and a hole.

## You fill the grid

```ts
/** You, to fill the grid when the group has fewer than four other people. */
self?: ConversationParticipant;
```

```ts
const people = [...conversation.members, ...(self ? [self] : [])].slice(0, 4);
```

`members` is everybody but you. Without this a group of three people draws
two faces, and a group of two draws one, which looks exactly like a direct
message. You go on the end rather than the front, so a big group shows its
first three members and the cap bites before you do.

## The background shows through

```ts
background: "var(--gryt-neutral-4)",
```

The grid has its own colour under the faces. None of the layouts above
leaves a gap, so it only shows while an avatar is still loading. That stops
the face flashing the page behind it.
