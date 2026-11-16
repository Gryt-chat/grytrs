# The webhooks tab

`ServerWebhooksTab.tsx`, ported as `webhooks.rs` in Core and in the client.

## The one settings tab on HTTP

Every other tab in the server settings modal talks over the socket. This one
calls `GET`, `POST`, `PATCH` and `DELETE` on `/api/webhooks` with the access
token as a bearer header.

The bans and join-request tabs ask for the whole list again after a write, because the socket answers with
"done" and nothing else. A REST answer is the webhook itself, so this tab
patches its list in place:

```ts
setWebhooks((prev) => [created, ...prev]);
setWebhooks((prev) => prev.filter((w) => w.webhook_id !== id));
onUpdate({ ...webhook, ...updated });
```

A create goes on the front. A PATCH answer is spread over what was there,
so anything the server leaves out of the answer keeps its old value.

## No choices on create

```ts
const channelId = textChannels[0]?.id ?? "";
body: JSON.stringify({ channel_id: channelId, display_name: "New Webhook" }),
```

There's no dialog. A new webhook goes into the first text channel under the
name "New Webhook", and you rename it and move it on the card afterwards.
Create is disabled when there are no text channels, so `?? ""` never
actually sends an empty id.

Only `type === "text"` channels count, for the picker and for create.

## The URL is the secret

```ts
const webhookUrl = webhook.url ?? `${getServerHttpBase(host)}/api/webhooks/${webhook.webhook_id}/${webhook.token}`;
```

The token is in the path, so whoever has the URL can post as the webhook.
It's drawn in full under every card, at 0.6 opacity and cut off with an
ellipsis. The copy button puts it on the clipboard.

A newer server sends `url` and an older one doesn't, so the client builds it
from the id and token as a fallback.

## Delete has no confirmation

```tsx
<IconButton size="xsmall" onClick={() => onDelete(webhook.webhook_id)}>
```

The bin deletes on the first click. Anything posting through that URL stops
working at once, and there's no undo.

## A blank name never saves

```ts
const trimmed = value.trim();
if (trimmed && trimmed !== webhook.display_name) {
  save({ display_name: trimmed });
}
```

The field saves 600 ms after the last keystroke, and straight away when you
leave it. Either way, a blank or unchanged name sends nothing. So if you
clear the field and click away, it shows empty while the server keeps the
old name. The next time the tab loads, the old name comes back.

The channel picker has no wait and saves on change.

## Two bits of copy that differ from the other tabs

The loading line is `Loading...` with three full stops, where every other
settings tab writes an ellipsis. And the intro and the empty lines are
`text-sm` in the body colour, where the neighbouring tabs use the muted one.

With no text channels and no webhooks, two lines show together:

> No text channels available. Create a text channel first.
>
> No webhooks yet.

## Checked against a dev server

Every call here went to a real dev server. Opening the tab loaded
the one webhook already there. Create put "New Webhook" at the front in
`general`. A rename to "Deploys" and a move to `random` both came back
merged. A blank name sent nothing. Copy put the full URL on the clipboard,
and delete removed it, which a fresh `GET` confirmed.

## What the port left out

The name field draws its text rather than taking the caret, so nothing
starts the 600 ms wait and only leaving the field saves. The channel picker
draws its current option, and its menu is its own row. The avatar upload is
`uploadWebhookAvatar`, which isn't ported.

## One thing the port changed

The TSX fetches each of these tabs on mount. Here the bans, audit, requests
and bots tabs only loaded on Refresh, and webhooks has no Refresh button.
So `load_settings_tab` now asks for the list when any of the five opens.
