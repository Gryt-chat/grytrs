# Forum tags

Found while porting `ForumTagChip` and `ForumTagsField`.

## The name and the id are different things

`slugifyTag` lowercases, folds anything but a letter or a digit to a dash,
squeezes the runs, trims the ends and cuts at forty. The **name** keeps what
was typed. So "macOS Sonoma" is stored as
`{ id: "macos-sonoma", name: "macOS Sonoma" }`, and the chip shows the name.

I checked it against the dev server: creating a forum with Linux, macOS and
Voice wrote

```json
[{"id":"linux","name":"Linux"},{"id":"macos","name":"macOS"},{"id":"voice","name":"Voice"}]
```

into `channels.forum_tags`, which is a JSON column rather than a table.

## A name that slugs to nothing gets a random id

`slugifyTag` falls back to `tag-${Math.random()...}` when the name has no
letters or digits in it at all. So typing "!!!" makes a tag whose id nobody
chose and whose name is "!!!".

The port answers None there instead and the caller refuses the tag. That is a
drift, and a deliberate one: a random id is not reproducible, and the only
thing it buys is a chip that cannot be typed as a shortcode anyway.

## Three refusals that all look like nothing happening

Empty draft, a slug already in the palette, and forty tags already there: all
three clear the field and change nothing. No message, no shake. The field
makes no promise it will add what you typed.

Forty is the cap, and it is only in `ForumTagsField` — nothing on the wire or
in the dialog says so.

## The swatch is square on purpose

`ForumTagChip`'s comment: "A square swatch, because a round one next to a
round pill reads as a bullet." 7px at 2px radius, and `--gryt-accent-9` when
the tag has no colour.

Nothing in the two dialogs sets a colour or an emoji, though the chip draws
both. They come from the forum view, where a topic's tags are picked.

## `Chip`'s own delete button is load-bearing

The field used to draw its own remove button; the comment says it was
replaced because `Chip`'s `onDelete` already draws one and labels it
"Remove". Worth knowing when porting: the X is part of the component, not of
this field.
