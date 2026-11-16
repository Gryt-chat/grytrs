# The role editor

`ServerRoleEditorTab.tsx`, with `roleOrder.ts` and `roleColorPresets.ts`,
ported as `role_order.rs` in Core.

## Ranks are spread, not counted

```ts
/**
 * The top of the range the other roles are spread across. Below the owner's 100,
 * so a role can never be arranged into a tie with it.
 */
const TOP = 90;
```

Dragging a role doesn't renumber everything 1, 2, 3. The list is spread
across 1 to 90 with a computed step:

```ts
// Never below 1, which a list longer than the spacing would otherwise reach,
// and never a tie with the owner.
const step = Math.max(1, Math.floor(TOP / (next.length + 1)));
```

Two separate bounds in one line. The `Math.max(1, …)` on the step stops a
server with more than 90 roles from computing a step of zero. The same clamp
on the rank stops the tail of a long list going negative. The owner's
100 is outside the range entirely, so no arrangement can tie with it.

`ranksAfterMove` returns only what changed, so a drag that shifts two
neighbours sends two updates rather than the whole list.

## Ties are broken by id

```ts
/**
 * Highest first, the order the list is drawn in. Ties broken by id, or two roles
 * seeded at the same rank swap places between renders.
 */
```

Two roles can share a rank — a server seeded that way, or an older one
before the spread existed. Sorting on rank alone leaves their order to
whatever the sort happened to do. A re-render is enough to flip them.

## An id cannot be renamed, so it's shown while it can still change

```ts
/** Ids are not renameable, so this runs once. It is why a new role is held
    locally until it has a name rather than minted on the button press. */
function slugify(name: string): string {
```

```tsx
{/* Shown while it is still being chosen, because it is the
    one thing here that cannot be changed afterwards. */}
id: {creating ? slugify(draft.name) || "…" : draft.id}
```

A new role lives in the client until it has a name. Minting it on the button
press would fix an id made from an empty string, and nothing afterwards
could change it.

## The owner is shown rather than hidden

```ts
/** `owner` only, which the server refuses to save. Shown rather than hidden, or
    the grid looks like it is missing a role. */
const READ_ONLY_ROLES = new Set(["owner"]);
```

Its panel offers a colour and nothing else. It says why:

> The owner holds every permission, and its name, rank and permissions
> cannot be changed. It is what the server falls back to if anything else
> here goes wrong, which is the only reason a mistake on this screen is
> recoverable.

The role editor can lock you out of your own server, and the owner is the
one thing that cannot be edited into doing so.

## Ten colours at one lightness

```ts
/**
 * The colours a role can be given without opening a picker: ten hues at
 * `oklch(0.66 0.15 h)`. Every one clears AA once `readableRoleColor` banded it.
 */
```

One lightness and one chroma, ten hues. They read as a set because the lightness
and chroma never change. The contrast check is already done for all ten.

`nextUnusedPreset` hands out the first nobody is using, wrapping by
`used.size % 10` once all ten are gone. So the eleventh role gets the first
colour again rather than nothing.

The swatch's selected state is a ring:

```ts
/** Swatches first, since these ten are one family by construction. Marked with
    a ring, because no tick colour reads on all ten. */
```
