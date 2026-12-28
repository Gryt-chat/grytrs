# The image worker in Rust

The third piece of the server-side port, after `SERVER.md` and `SFU.md`: `crates/gryt-image-worker`,
a library and a `gryt-image-worker` binary, ported from `packages/image-worker` (TypeScript on
sharp and libvips, plus ffmpeg in a jail for video).

## What the worker does

It has no API of its own. It polls the server's `image_jobs` table, and for each queued job it
reads the upload from `DATA_DIR/<S3_BUCKET>/<key>`, writes new files next to it, and updates the
`files` row. Which job it is depends on the key and the content type:

- **Quarantine** (`quarantine/{uploads,banners,avatars,emojis}/…`). The upload is never served as
  sent. It's decoded and written out again at the size its use needs: an AVIF, or an animated WebP
  for a GIF or animated WebP. A thumbnail goes to `thumbnails/<id>.avif`, and the row gets the new
  key, type, size, width, height, thumbnail and dominant colour. Anything that won't decode fails
  the job and stays in quarantine, which the server never serves. The original is deleted only
  after the row has moved.
- **Legacy pictures** (any other `image/*` key). The file stays where it is. It gets a 320px AVIF
  thumbnail and a colour, and it's swapped for an AVIF only when it's over the server's upload
  limit and the AVIF fits under it.
- **Video.** A poster frame for a chat video, or a transcode for banner, avatar and chat videos.
- **Two backfills.** Colours for `image/*` rows that have none, and avatar thumbnails rebuilt at
  the server's `avatar_thumb_px`.

`/health` on `HEALTH_PORT` reports counters and `capabilities`. The server only quarantines
uploads once that lists `quarantine-v1`, and sends videos to quarantine once it also lists
`video-v1` and `chatvideo-v1`.

## What has to stay the same

Either worker has to work with either server, so these match exactly:

- the rows it reads and the columns it writes, including which columns it leaves alone and when
  it writes NULL;
- the keys and `.meta` files it writes, and when it deletes the original;
- the job outcome (`done` or `error`), and the error text wherever the TS worker writes its own
  words rather than a decoder's;
- the environment variables and their clamps, and the `/health` and `/version` bodies;
- the image jail's protocol: the upload as fd 3, a 4-byte length, a JSON header, then the file and
  its thumbnail. `gryt-image-worker reencode <use>` is the program the jail runs, in place of
  `node reencodeEntry.js`.

## Parity

The same job queue, copied twice, with the Node worker on one copy and the Rust worker on the other.
A script then compares every job and row, and decodes each output file with sharp to compare
format, dimensions, frame count and delays, metadata, file size and PSNR. The scripts are in
`scripts/image-parity`.

Parity means:

- the same job status, and the same `files` columns apart from `size` and `dominant_color`;
- the same output format and dimensions, the same orientation handling (EXIF applied on
  quarantine, after the resize on a legacy thumbnail, as sharp does), and no EXIF, ICC or XMP in
  the output;
- AVIF size within 0.6x–1.4x of libvips', and PSNR against the Node worker's file of at least
  30 dB for the picture and 29 dB for its thumbnail on photographic input. The two AVIF encoders
  differ (rav1e here, libaom there), so the bytes never match;
- animated WebP within 0.8x–1.25x of libvips' size, with the same frame count and delays. Both go
  through libwebp's WebPAnimEncoder with the same settings, but the frames reaching it were
  resized by different code.

The corpus has 29 files run through each of the four uses plus the legacy path: photos, PNG with
and without alpha, palette and 16-bit PNG, a grey JPEG, static, lossless and animated WebP, AVIF,
GIFs of 20, 300 and 400 frames, EXIF orientations 3 and 6, CMYK, Display P3, 1×1, 12×12,
1000×100 and 300×3000. The hostile ones are a 108-megapixel PNG, a 40000×40000 PNG of 7.5 KB,
truncated JPEG, PNG and GIF, a PNG named `.jpg`, random bytes and an SVG.

Results on 2026-11-26, 146 jobs, after review fixes:

| | Same |
|---|---|
| Job status | 145 / 146 |
| `files` rows, apart from size and colour | 152 / 153 |
| Output format | 91 / 91 |
| Output dimensions | 87 / 91 |
| Dominant colour | 106 / 117 |
| PSNR, photographic AVIF | 34–40 dB, thumbnails 29–37 dB |
| Size ratio, AVIF (Rust / Node) | 0.64–1.28, median 0.92 |
| Size ratio, animated WebP | 0.94–1.12, PSNR 26–33 dB, delays 12 / 12 |

The reviewer's inputs give the same outcome as sharp: a 926-byte AVIF claiming 16384×8192 and a
402-frame 500×500 GIF are refused over the pixel cap, a JPEG with a stray byte after SOI and a
10000×1 avatar go through, and a 17 MB 300-frame GIF comes out at 2.9 MB (sharp: 2.7 MB) with a
peak of 311 MB.

The differences, all known:

- **CMYK JPEGs** are converted the way libvips does it: through the embedded CMYK profile, or
  libvips' own `cmyk.icm` (public domain, vendored in `data/`) when there's none, perceptual
  intent, with the black point compensation lcms adds for libvips' v4 sRGB. PSNR against the Node
  worker is 31–37 dB in the parity run and 36–48 dB on 16 more CMYK and YCCK files, against 17 dB
  before; RGB JPEGs of the same pictures give 36–49 dB.
- **SVG on the legacy path.** sharp renders it with librsvg. Here it's refused, like everywhere else
  in the worker. The server refuses SVG uploads, so no job carries one.
- **A truncated GIF** keeps the frames that decoded. libvips also keeps the half-decoded one, so
  it has one frame more.
- **Animated WebP with an EXIF orientation** plays as stored here. sharp turns the whole stack of
  frames as one picture, so it refuses a 90° or 270° one and plays a 180° one backwards. Phones
  don't record animated WebP, so no real upload is expected to carry the tag.
- **Decoder error text** for broken files: libvips' words against ours. Inside the jail both
  worker versions write "The upload could not be decoded" anyway.
- **Colours** differ on near-ties. The Node worker takes the colour from its own lossy output, we
  take it from the pixels before encoding, and synthetic test patterns have several bins with
  almost the same count.
- **Opaque alpha.** ravif leaves out an alpha plane that is fully opaque; libheif writes it.

## Bounds on hostile input

- Past 64 MB a file isn't read at all, and reads stop at the cap instead of loading a larger file.
- The pixel count comes from the header before any pixel is decoded: 100 megapixels, counting every
  frame in the file for an animation, counted from the GIF blocks or WebP chunks (sharp's
  `limitInputPixels` with `pages: -1`). At most 300 frames are decoded.
- An AVIF's size comes from its `ispe` boxes first, and one with no `ispe` is refused. But `ispe`
  doesn't have to match the frames, and image runs dav1d with no frame size limit as soon as it
  opens the file. So every frame in the colour and alpha items goes through dav1d first, with its
  frame size limit set to the same 100 megapixels. An item with no frame is refused too, since
  image would wait for one forever. The server's upload check does the same.
- The decoders get image's default 512 MB allocation limit. A JPEG with no EOI after its scan
  is refused as truncated, as libjpeg would.
- Box averaging before Lanczos keeps the resampling buffers near the output size, and a cover fit
  computes only the window it keeps. A 99-megapixel upload peaks at about 1.3 GB RSS. The jail's
  2 GB cap is RLIMIT_AS, address space rather than RSS, and rayon's thread stacks count against
  it. Whether the peak fits under it on Linux hasn't been measured.
- No `unwrap` on anything from a file, a panic in a job is caught and fails that job, and the
  jail's answer is read back as untrusted.
- Some crashes can't be caught as a panic, like a C decoder faulting or the kernel killing the
  worker for memory. Those take the whole process down. So each job and each backfilled file gets
  a count in `DATA_DIR/image-tries` before it starts, and the count is cleared when it finishes. A
  job that's started three times without finishing fails with "Gave up after 3 attempts that
  never finished". The backfills skip a file after three.
- Storage keys from the database that climb out of the uploads folder are refused.
- The colour backfill never reads a quarantined row. The Node worker's does, which decodes an
  upload the jail refused outside the jail (GRYT-2360).
- libwebp is C, and only encodes: it sees pixels this worker decoded, never the upload.
- Pictures are only decoded inside the image jail, by the worker and by the server alike. With no
  jail, the worker leaves legacy jobs, the colour backfill and avatar thumbnails alone, and the
  server refuses picture uploads. `GRYT_ALLOW_UNJAILED_IMAGES=1` lifts that, and so does
  `NODE_ENV` set to `development` or `test`. Both are for development only, and both print a
  warning at startup. Any other `NODE_ENV`, or an empty or missing one, keeps the jail on. The Node
  worker turns it off for anything but `production`.

## Slices

1. **Pictures.** Quarantine re-encodes and thumbnails, the legacy path, both backfills, the image
   jail entry and client, `/health`. **Done.** Until slice 2, a poster job finished with no poster and
   a quarantined video failed, which the server never sends without `video-v1`.
2. **Video.** `video.rs`: the ffmpeg arguments, the ffjail client for ffmpeg (the same `run` as
   the image jail), the `prlimit` fallback and `GRYT_ALLOW_HOST_FFMPEG`, the poster JPEG, banner
   and avatar transcodes, and chat video with its three modes. `/health` lists `video-v1` and
   `chatvideo-v1` once ffjail has run a test command, as in the Node worker. **Done.** ffmpeg stays
   the decoder, so parity is the arguments, the outcomes and the poster. See "Video parity".

## Video parity

`scripts/video-parity`: the same job queue (a poster, banner, avatar and chat job per file) with
the Node worker on one copy and this one on the other, and ffprobe on every output. 23 clips: H.264
(with AAC, MP3 or Opus, or silent), VP9, AV1, HEVC in MOV, 10-bit H.264, a clip rotated by display
matrix, portrait, 321x181, 0.5 s, one frame, 8K, ten minutes, and the refused ones: AVI, FLV,
audio only, truncated twice, random bytes, empty. Run in all three chat modes, 92 jobs each.

| | Same |
|---|---|
| Job status and error text | 92 / 92 |
| `files` rows, size included | 92 / 92 |
| Output container, codecs, dimensions, frame rate, duration, packets | 48 / 48 |
| Output bytes | 48 / 48 in `original`, 47 / 48 in `balanced` and `small` |
| Poster dimensions | 64 / 64 |

The one file that differs in bytes is the ten-minute clip, with the same size and the same probe.
Probably SVT-AV1's threaded encode, since the arguments and ffmpeg are the same.

Posters aren't the same bytes. libvips writes 4:2:0 JPEG and image's encoder writes 4:4:4, so ours
is about 1.8x bigger (11.7 KB against 6.4 KB at 320x180). PSNR against the Node poster is 24.5 to
29.5 dB, on a synthetic pattern that is all fine detail.

What the parity run didn't check: ffmpeg inside the jail. ffjail is Linux only (chroot, seccomp,
RLIMIT_AS), so on the Mac ffmpeg ran directly with an empty environment, and there was no `prlimit`
either. The jail's argument list, `JAIL_FAILED` handling and the `-version` test run are ported and
unit-tested, but they haven't run against a real ffjail. Peak memory under the 1 GB and 1.5 GB caps
is unmeasured as well.

## Not in these slices

The desktop app's media sandbox (`desktopSandbox.ts`), where the Electron app decodes in a
sandboxed renderer over Node IPC. A Rust worker has no Node parent to talk to, so on the desktop
the Node worker stays until the app has another way in. Nor is there a jail on Windows.

## Docker image

`crates/gryt-image-worker/Dockerfile`, built from the repository root. It's the Node worker's image
with this binary in place of node and sharp: the same pinned ffmpeg, dav1d and SVT-AV1, ffjail.c
fetched from the image-worker repository by commit and hash, and `docker/entrypoint.sh` starting
the image jail as `/gryt-image-worker reencode <use>`. The binary is static musl, so the jail
holds that one file. Nothing deploys or publishes it yet.

A server hosted from the app has no Docker and no ffjail. There the worker runs with
`IMAGEJAIL_SOCKET=self`, and each picture is decoded in a process of its own that first gives up files
and network: Seatbelt on macOS, seccomp on Linux, an AppContainer on Windows. If that fails it answers
125 and the server refuses pictures. There's no ffmpeg either, so videos get no poster.

Checked on 2026-11-27 with `scripts/image-parity`'s queue under a 512 MB memory limit: both jails
pass their test run, and against the same binary run outside Docker 145 / 146 jobs, 153 / 153
rows and 91 / 91 output files are identical. The rest is the jail's own error text and a poster
job that has ffmpeg in the image. A real H.264 clip got its poster through the ffmpeg jail.
