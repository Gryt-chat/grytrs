# Owls

`@gryt/owl` from the `ui` repo, ported as `owl.rs` in Core with its artwork
in `owl_data.rs`, and drawn by `ui::avatar` and `ui::owl_fill`.

## The same owl as Gryt, byte for byte

The seed is the nickname, trimmed and lower-cased, so everyone called Kari
shares an owl. Every choice is `hash32(seed + "::" + channel)`, FNV-1a over
UTF-16 code units, so adding a new channel doesn't move anyone's beak.
Accessories are drawn with an exponential clock per candidate, keyed to
twelve digits, so adding one doesn't move the others either.

`scripts/owl-data.ts` runs the real generator with bun. It writes the 62
accessories into `owl_data.rs` and the SHA-256 of the SVG for 318 names into
`tests/owl_fixtures.tsv`: ordinary names, padding, capitals, `Ærlig Østby`,
`名前`, an emoji and a 64-character name. The Rust matched all 318 on the
first run.

Three things had to be JS's exactly: `Math.round`, which rounds a tie up
rather than away from zero, `Math.imul`, and number-to-string. Rust's
shortest float formatting is the same as JS's for these values.

## What the port had instead

A letter on a per-person colour, and in the member list a speaking halo
drawn around every avatar at 18% even in silence. The halo was handed the
avatar's size plus its reach, so at rest it already stuck out as a ring.
Gryt's member list has no halo at all: a 32px `Avatar`, at 0.4 opacity when
offline. The halo belongs to the voice channel's rows and tiles.

## Still to do

Servers are drawn as eggs in Gryt, from the same package. The rail and the
call capsule's server mark still draw a letter, and that's the rail's row.
The speaking halo's colour is `hsl(hueFromId(id) 60% 62%)` from `TILE_HUES`,
which the port can read now. That's the voice row's.
