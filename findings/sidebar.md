# The sidebar

Found while porting `sidebarTree.ts`.

## Flat on the wire, one level of nesting on screen

`server:details` carries `sidebar_items`: a flat list where each row is a
`channel`, a `folder`, a `separator` or a `spacer`. Only a channel ever has a
`parentItemId`, so a folder inside a folder never comes back and the drawn
depth is 0 or 1 with nothing between.

A channel row is not the channel. `item.id` is the row and `item.channelId`
is what it points at, and the two differ — on the dev server `si_design`
points at `design`. Anything keyed by channel has to read `channelId`, and
anything keyed by row has to read `id`.

## An orphan goes to the top rather than vanishing

`effectiveParent` checks the claimed parent against the real folders rather
than believing it, so a channel naming a folder that is gone is drawn at the
top level. The same for a channel naming another channel.

Its own comment gives the case: a stale `server:details`. Without the check
the row would disappear with the folder, which is the failure worth pinning —
`check-sidebar-tree.ts` says so outright: "the failures worth pinning are the
ones that drop a row rather than misplace it".

## Hiding an empty folder is for members, not editors

`hideEmptyFolders` exists because a server before GRYT-1306 sends every
folder, so one whose channels this member cannot see arrives empty. The flag
is off by default: an editor keeps the header, because a new folder is empty
until something is dragged into it.

A folder holding only a separator counts as empty. A separator has no parent,
so it was never in the folder to begin with.

## The drag has three answers, not two

`resolveDropParent` reads how far right the row travelled: past +24px it
joins the folder above, past -24px it comes out, and in between it keeps
whatever membership it had. That middle case is what stops dragging a channel
up and down inside its own folder throwing it out.

A top-level row between the folder and the drop ends the run, so a channel
dropped below an unrelated channel does not silently join a folder further
up.

## Positions are sparse on purpose, and a gap of one has no room

New rows go in at multiples of ten, and `placeNewChannel` puts one "under"
another at the midpoint. When the gap is 1 there is no whole number in it, so
the new row goes in beside its neighbour and `orderBelow` sends a full
reorder to move it. That is the only path that writes every row's position.

## A collapsed folder's children still go in the reorder

`buildReorderPayload` puts the hidden children back directly after their
folder, so collapsing a folder and then dragging something does not empty it.
The sidebar sends the whole order every time rather than a delta.
