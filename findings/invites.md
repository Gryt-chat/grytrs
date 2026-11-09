# The invites tab

`ServerInvitesTab.tsx`, ported as `invites.rs` in Core and in the client, with
`inviteLink`, `normalizeHost`, `normalizeCode` and `isPublicHost` from
`@gryt/core`'s `servers/address.ts`, and `pickShareableHost`, `pickPublicHost`
and `openServerLink` from the client's `common`.

The shared checkout has no `core` submodule, and the client's `node_modules`
has no `@gryt/core` either. So `address.ts` came off `Gryt-chat/core` on
GitHub.

## Copying an invite on a local server refuses

```ts
// A server started from the desktop app is connected to on 127.0.0.1, and a
// link naming that tells the receiver to connect to their own machine (GRYT-135).
const shareable = pickShareableHost(host, advertised);
```

On a loopback address with nothing better known, Copy writes nothing and
shows two toasts: what's wrong, for 7 seconds, and what fixes it, for 10.

> This server has no address anyone else can reach.
>
> Add a public IP or hostname under Settings → My servers, then copy the
> invite again.

When the desktop app runs the server itself, it knows two lists of
addresses. A typed-in one beats a detected LAN one. Either gets the
server's port, because the advertised list holds bare addresses for the SFU
to put its own port on. When it had to pick a different host, the toast
names it: "Copied invite link for chat.example.com:5099".

The dev server here is `127.0.0.1:5099`, and this POC runs no server of its
own. So Copy refused, and the clipboard kept what it had.

## The open-server link is stricter than an invite

An invite will name a LAN address. The code-less link for a server anyone can
join won't:

```ts
/**
 * The address a link to an open server should name. Unlike an invite, a LAN address won't
 * do: the link is for anyone, and the only addresses known to be public are typed-in ones.
 */
```

`isPublicHost` is what draws that line. Loopback, the private ranges,
link-local, CGNAT (which is where Tailscale lives), a bare name like `nas`
and the local suffixes like `.lan` and `.home.arpa` all fail it. A name whose
last label is all digits fails too, so `999.1.1.1` is a broken address
rather than a hostname.

## The role picker can't tell a refusal from an empty list

```ts
socket.emit("server:roles:definitions:list", { accessToken });
```

The dev server refused it with `forbidden: You do not have
permission to do that (manage_roles)`. The tab starts with an empty list and
never hears back, so it shows the empty case:

> No role can be handed out by an invite yet, so there's nothing to pick
> here. Turn on "Can be given out by an invite" for a role in the Role editor
> and it'll show up.

For somebody who can make invites but can't manage roles, that's the wrong
explanation. There may well be invite-grantable roles, and the Role editor it
points at isn't a tab they can open.

## The form's numbers parse the way JavaScript does

```ts
const mu = Math.max(1, Math.min(1000, parseInt(maxUses || "1", 10) || 1));
```

`parseInt` takes the digits it finds at the front, so "12abc" is 12. Zero is
falsy, so "0" falls through to 1 before the clamp, the same as "abc" does.
The ceiling is 1000.

The expiry is `parseFloat` and only counts above zero, so blank, "0", "-3"
and "soon" all mean it never expires. When there's no expiry the key is left
out of the payload rather than sent as null.

The custom code field drops anything outside `[a-zA-Z0-9_-]` as it's typed,
and the code is lowercased when it's sent. "Band Night!" became `BandNight`
in the field and `bandnight` on the server.

## Two flags that never show

```ts
setLoading(true);
try {
  socket.emit("server:invites:list", { accessToken });
} finally {
  setLoading(false);
}
```

`emit` doesn't wait for an answer, so `loading` is true for no time at all,
and the same goes for `creating` around the create. Refresh and Create are
disabled on those two flags, and in practice neither is ever disabled.

## The rest of the list

A new invite goes on the front with any older row for the same code taken
out first, and a revoke only changes that row's flag. A row with no code, or
a blank one, is dropped when the list arrives.

An unlimited invite counts what it has used, as "12 / ∞". A limited one
counts what's left, as "3 / 5", and with no numbers at all it says "?". The
expiry reads as "2d 3h 4m", drops the minutes on a whole hour, and says "0m"
in the last minute rather than nothing. It counts down on a one-minute
clock, which only runs while a live invite has an expiry.

## Checked against a dev server

Opening the tab asked for the list and the role definitions. The second was
refused as above. A real create with 5 uses, 24 hours, "Band Night!" and a
note came back as `bandnight` at the front, reading "Uses: 5 / 5 · Expires:
23h 59m". Copy refused on the loopback host, and Revoke set only the flag.

## What the port left out

The fields draw their text rather than taking the caret. The role picker
draws its current option, with the menu its own row. The expiry text is
worked out when the tab draws rather than on its own one-minute clock.
