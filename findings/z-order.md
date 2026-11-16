# What sits over what

The client's `style.css` keeps one z-index scale, because `@gryt/ui` sets
none. Its Dialog and Drawer portal to `body` and win on DOM order, which
loses to anything with a positive z-index (GRYT-188).

```css
--gryt-z-popover: 10; /* autocompletes, emoji picker, anchored menus */
--gryt-z-sheet: 20;   /* mobile server view and sheet */
--gryt-z-modal: 30;   /* @gryt/ui Dialog and Drawer */
--gryt-z-panel: 32;   /* the theme editor, over the dialog it opens from */
--gryt-z-menu: 35;    /* @gryt/ui popups, which open from any of the above */
--gryt-z-tour: 40;    /* onboarding coach marks */
--gryt-z-debug: 60;   /* debug overlay */
--gryt-z-chrome: 70;  /* Electron titlebar; window controls stay reachable */
--gryt-z-toast: 80;   /* transient notifications */
--gryt-z-splash: 90;  /* auth loading overlay */
```

The lightbox has no token. It's a bare `z-50`. The theme editor carried
the same `z-50` until GRYT-785, so every Select inside it opened behind it.

## Toasts sit over dialogs

`<Toaster>` in `main.tsx` takes `containerStyle={{ zIndex:
"var(--gryt-z-toast)" }}`. That puts a toast above every dialog and menu, so
a toast fired from inside server settings shows over the dialog.

The one thing above it is the incoming call card, at `calc(var(--gryt-z-toast)
+ 1)`, because both share the bottom-right corner and a toast once covered
its Decline button (GRYT-1759).

The call capsule sets no z-index at all, so a toast covers it.

## The port had it the other way round

GPUI paints later children over earlier ones, so order in `render` is the
whole z-index. The port mounted the toast stack before the menus and dialogs,
under a comment saying `main.tsx` puts those above it. That was wrong. Every
toast fired from inside the settings dialog drew under it: the
webhook, invite and bot toasts, and the server's own refusals.

It's now the second-last child, with the incoming call card last. The
lightbox is still drawn before the dialogs, where `z-50` says it should be
over them. Nobody can open a lightbox while a dialog covers the chat, so
that one stays as it is.
