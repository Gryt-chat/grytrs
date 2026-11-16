# Advanced settings aren't cyan

Found while porting `settingsComponents.tsx`.

```tsx
const ADVANCED_COLOR = "cyan" as const;
// …
<span className="font-medium text-sm" color={advanced ? ADVANCED_COLOR : undefined}>{title}</span>
```

The comment above `ADVANCED_COLOR` says advanced settings are titled in cyan
at step 11, so they read as extra rather than as something you skipped. They
aren't. `color` on a plain `<span>` is an HTML attribute nobody reads, so the
title comes out in the ordinary text colour.

It's a leftover from Radix Themes. There this was a `<Text color="cyan">`,
which turned the prop into a class. When the component became a `<span>` the
prop came along and stopped doing anything. Nothing errors, and the page looks
fine, so nobody noticed.

The theme has no cyan scale any more. The closest is `--gryt-secondary-11`,
which is #9afaff, so the fix is probably `text-gryt-secondary-11` on that
span. The port draws what Gryt draws today, which is no colour, and will
follow whichever way this goes.
