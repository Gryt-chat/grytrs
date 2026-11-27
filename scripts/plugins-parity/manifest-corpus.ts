// eslint-disable-next-line @typescript-eslint/no-require-imports
const { readManifest } = require(`${process.env.TS_DIR}/src/plugins/manifest`);
const base = { id: "p", name: "P", version: "1.0.0", main: "p.wasm" };
const inputs: unknown[] = [
  null, [], "x", 3, {},
  base,
  { ...base, id: "  spaced  " }, { ...base, id: "Upper" }, { ...base, id: ".dot" }, { ...base, id: "a/b" }, { ...base, id: "a".repeat(64) }, { ...base, id: "a".repeat(65) },
  { ...base, id: "ok.id_with-dash" }, { ...base, id: 5 }, { ...base, id: "   " }, { ...base, id: "x\n" }, { ...base, id: "é" }, { ...base, id: "a\"b" },
  { ...base, name: undefined }, { ...base, name: " Spaced Name " }, { ...base, name: "" },
  { ...base, version: undefined }, { ...base, version: "1.0.0-beta+7" }, { ...base, version: "v 1" }, { ...base, version: "x".repeat(33) }, { ...base, version: "x".repeat(32) }, { ...base, version: "1.0é" },
  { ...base, main: undefined }, { ...base, main: "../x.wasm" }, { ...base, main: "/abs.wasm" }, { ...base, main: "\\win.wasm" }, { ...base, main: "dir/p.wasm" }, { ...base, main: "a..b.wasm" },
  { ...base, description: "d".repeat(250) }, { ...base, description: "  short  " }, { ...base, description: 7 }, { ...base, description: "😀".repeat(150) },
  { ...base, author: "a".repeat(100) }, { ...base, author: "" },
  { ...base, homepage: "https://example.com" }, { ...base, homepage: "http://Example.COM/a b?q=1#f" }, { ...base, homepage: "javascript:alert(1)" }, { ...base, homepage: "data:text/html,x" },
  { ...base, homepage: "ftp://example.com" }, { ...base, homepage: "not a url" }, { ...base, homepage: "https://" + "a".repeat(300) + ".com" }, { ...base, homepage: "  https://example.com/x  " }, { ...base, homepage: 5 },
  { ...base, capabilities: ["messaging", "messages:read", "messaging", "unknown", 5, "moderation", "members:read"] },
  { ...base, capabilities: "messaging" }, { ...base, capabilities: [] }, { ...base, capabilities: ["MESSAGING"] },
];
console.log(JSON.stringify(inputs.map((input) => ({ input: input === undefined ? null : JSON.parse(JSON.stringify(input)), output: readManifest(JSON.parse(JSON.stringify(input))) })), null, 1));
