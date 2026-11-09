# Server notices

`ServerNoticePanel.tsx` and `useServerNotice.ts`, with the server half in
`server-src/src/socket/utils/clientNotices.ts`. Ported as `server_notice.rs`
in Core and in the desktop crate.

## Kinds and values, no text

The server sends `server:notice` with `{ kind, version }` and nothing else.
Every word in the panel ships in the client, so a server can't put a
sentence or a link in front of anyone. There's one kind so far,
`outdated_client`: a Windows build that downloads every update and installs
none of them.

The version is checked on both ends against `x.y.z`, each part up to four
digits. The server drops a notice that fails. The client checks again and
drops it in silence, along with any kind it doesn't know. Checked here with
`{"kind":"outdated_client","version":"see gryt-update.example"}`, which the
port refused, and then `1.4.2`, which it drew.

The server stores nothing and sends it again on each join while the
condition holds. A second notice replaces the first, so they never stack.

## Dismissing

Dismissal is per device, per host and per kind, and the server isn't told.
Two things follow from the key:

- It doesn't include the version. Dismiss the notice about 1.4.2, update,
  get stuck again on a later build, and that server's notice never shows.
- It's per host. Somebody on five servers that all send it dismisses it five
  times, though it's about their install.

Both are from reading the code. The comments explain why the server isn't
told, and say nothing about either of these.

## Where it sits

Under the channel header, in the server's part of the screen, since this is
somebody else's machine talking. Gryt's own security banner sits above the
header. The panel draws in forum channels too, because `ChatView` puts it
above both branches.

## What the port left out

Dismissals last until the app closes, where Gryt keeps them in
`localStorage`. The security banner in `notices.rs` does the same, so the
worst case is the notice coming back.
