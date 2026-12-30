# Translating Gryt

The translations live in [Gryt-chat/languages](https://github.com/Gryt-chat/languages), with [a guide](https://github.com/Gryt-chat/languages/blob/main/GUIDE.md) for anybody who wants to help. The apps download them from there, so a merged translation reaches people without a new version of the app.

This repository only has the English, in [`crates/gryt-core/lang/gryt.pot`](../crates/gryt-core/lang/gryt.pot). `node scripts/lang.mjs` makes it from the code, and the languages take it in every night. For moving text into it, see [LANG-GUIDE.md](LANG-GUIDE.md).
