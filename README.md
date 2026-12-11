# client-rs

> [!WARNING]
> **AI wrote this client.** The whole port from Gryt's TypeScript client was written by Claude, with Sivert steering and testing it. It hasn't had line-by-line human review, and that includes the parts that handle your keys and encrypted messages. So don't trust it fully yet. Expect bugs, and please report them. The TypeScript desktop and web client is still the one Gryt ships. More in Gryt's [AI policy](https://docs.gryt.chat/docs/about/ai).

Planning and prototype for a native Rust Gryt client: GPUI on desktop, a shared Rust core, native UI on phones.

## Comments

No code comments by default, doc comments included. A one-line trap note, `// SAFETY:` and licence notices stay.
`node scripts/check-comments.mjs` fails on anything else; run it before committing (there is no CI).
