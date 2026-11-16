# GPUI cannot decode Gryt's avatars

Found 2026-11-08, while wiring avatar images into the Rust client.

## Fixed in the client, 2026-11-11

Option 2, with dav1d. Sivert picked it over rav1d for how long it's been around
and who keeps it up. It's VideoLAN's, and it's what Chrome and Firefox decode
AV1 with. vcpkg builds it on Windows with MSVC and fetches its own meson and
nasm, which got round the MinGW gcc problem. The first version re-encoded the
picture as PNG for GPUI. Now the pixels go over as PAM, a header in front of
raw RGBA. Option 1 still helps any client that isn't a browser and doesn't carry
a decoder.

## What happens

A current Gryt server re-encodes every avatar to AVIF and serves it as
`image/avif`. `packages/server/src/services/avatarImage.ts` calls
`.avif({ quality: AVATAR_QUALITY })` on all three branches, and
`packages/image-worker` writes `image/avif` for a still upload and
`image/webp` for an animated one.

GPUI's `image` dependency is set in Zed's workspace `Cargo.toml` with
`default-features = false` and the features `bmp dds exr ff gif hdr ico jpeg
png pnm qoi rayon tga tiff webp`. There is no AVIF decoder among them, and
`gpui::ImageFormat` has no `Avif` variant. So the bytes arrive and nothing can
read them.

Proven against a local server, not inferred:

```
http://127.0.0.1:5099/api/uploads/files/5ae6580c-…?u=…&k=…&e=…&s=…
  http   200 image/avif (2244 bytes)
```

The upload was a 64×64 PNG. The server handed back AVIF.

## How far it reaches

Narrower than it first looked, and the difference matters.

**Avatars are always AVIF**, because `avatarImage.ts` re-encodes them in the
server process whether or not the image worker runs.

**A chat attachment is only AVIF once the worker runs.** On a server without
one, `POST /api/uploads` stores what it was given, so a PNG stays a PNG and
this client draws it. Measured: a 265-byte PNG uploaded to a local server came
back `image/png` and rendered. With the worker running, `packages/image-worker`
writes `image/avif` for a still and `image/webp` for an animated one — so the
animated ones would keep working and the stills would not.

## What the client does about it

`crates/gryt-desktop/src/images.rs` counts the media types that arrive and
cannot be decoded, and the settings panel lists them. The avatar falls back to
the coloured initial tile, which is Gryt's own fallback, so the page still
looks right — but every avatar on a real server is an initial, and without the
notice that reads as a server with no avatars rather than a client that cannot
read them.

Animated WebP avatars do decode, so an animated avatar small enough to pass
through unchanged will show.

**It is not only Gryt's own uploads.** The Rich Presence icons are mirrored at
`cdn.jsdelivr.net/gh/Gryt-chat/rich-presence@main/icons/<appId>.avif`, so a
game's mark on a member card and in the member list hits the same wall from a
different direction. That mirror is Gryt's to publish, so a second format
beside the AVIF is as cheap there as on the server — cheaper, since nothing
is re-encoded per request.

## The options

1. **Serve a second format.** Keep a WebP copy beside the AVIF and pick by
   `Accept`, or take a `format=webp` parameter on `GET /api/uploads/files/:id`.
   WebP is already in GPUI's feature list and in every browser. This is the
   cheapest fix and it is on the Gryt side: `packages/image-worker` is
   review-required, `packages/server/src/routes` is not.
2. **Add an AV1 decoder to the client.** `image` with `avif-native` links
   libdav1d through `dav1d-sys`, which on Windows needs meson and nasm in the
   build. `rav1d` is a pure-Rust dav1d port but is not an image-decode API, so
   it would need an AVIF container parser in front of it.
3. **Leave it.** The initials are Gryt's fallback and they look right. This is
   what the POC does today.

Option 1 is the one worth doing, and it is worth doing whether or not the Rust
client ships: anything that is not a browser hits this. A native iOS or Android
client decodes AVIF on recent OS versions only, and the same is true of a
Windows build without the HEIF extension installed.

## Not the same question as the one in the plan

This is not about GPUI being young. The format is a deliberate choice on the
server for bytes over the wire, and it is correct for browsers. It just assumes
the client is one.
