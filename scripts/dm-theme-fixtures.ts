// Fixtures for dm_theme_matches_gryt.rs, from @gryt/core's conversations/theme.ts.
//   node scripts/dm-theme-fixtures.ts <path to a Gryt-chat/core checkout>

import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const dir = process.argv[2];
if (!dir) throw new Error("usage: node scripts/dm-theme-fixtures.ts <path to a Gryt-chat/core checkout>");
const t = await import(pathToFileURL(join(dir, "src/conversations/theme.ts")).href);

const hex = (n: number) => n.toString(16).padStart(2, "0");
const greys = Array.from({ length: 16 }, (_, i) => `#${hex(i * 17).repeat(3)}`);
const hues = ["#1d4ed8", "#c2410c", "#be185d", "#15803d", "#767676", "#777777", "#fef08a", "#9333ea", "#0e7490", "#ca8a04"];
const colours = [...greys, ...hues];
const fills = [
  ...colours.map((color) => ({ kind: "solid", color })),
  ...colours.flatMap((from) => colours.map((to) => ({ kind: "gradient", from, to }))),
];

const base = { id: "custom", sent: { kind: "solid", color: "#1d4ed8" }, received: "#dbeafe", background: { kind: "none" } };
const odd = [
  null, [], "ocean", 7, {},
  { ...base, id: "" }, { ...base, id: "a".repeat(32) }, { ...base, id: "a".repeat(33) }, { ...base, id: "Custom" }, { ...base, id: "my_theme" }, { ...base, id: 3 },
  { ...base, sent: { kind: "solid", color: "#ABCDEF" } }, { ...base, sent: { kind: "solid", color: "#abc" } }, { ...base, sent: { kind: "solid", color: "1d4ed8" } },
  { ...base, sent: { kind: "solid", color: "#1d4ed8 " } }, { ...base, sent: { kind: "gradient", from: "#1d4ed8" } }, { ...base, sent: { kind: "picture" } }, { ...base, sent: null },
  { ...base, received: "#DBEAFE" }, { ...base, received: { kind: "solid", color: "#dbeafe" } }, { ...base, received: undefined },
  { ...base, background: { kind: "picture", file: "f1" } }, { ...base, background: { kind: "solid", color: "#zzzzzz" } }, { ...base, background: { kind: "gradient", from: "#000000", to: "#FFFFFF" } },
  { ...base, background: null }, { id: base.id, sent: base.sent, received: base.received }, { ...base, extra: true },
];
const stored = t.DM_THEME_PRESETS.map(t.dmThemeOfPreset);
const inputs = [...stored, ...odd, ...fills.map((sent) => ({ ...base, sent }))];
const customs = [
  ...colours.map((c) => ({ ...base, received: c, background: { kind: "solid", color: c } })),
  ...colours.slice(0, 12).flatMap((from) => colours.slice(10).map((to) => ({ ...base, background: { kind: "gradient", from, to } }))),
];

const out = {
  presets: t.DM_THEME_PRESETS,
  text: fills.map((fill) => ({ fill, text: t.dmThemeText(fill) })),
  parse: inputs.map((input) => ({ input: input === undefined ? null : input, output: t.parseDmTheme(input) })),
  look: [...stored, ...customs].flatMap((theme) => ["light", "dark"].map((mode) => ({ theme, mode, look: t.dmThemeLook(theme, mode), tokens: t.dmThemeTokens(theme, mode) }))),
};
writeFileSync(new URL("../crates/gryt-core/tests/dm_theme_fixtures.json", import.meta.url), JSON.stringify(out) + "\n");
console.log(`${out.text.length} fills, ${out.parse.length} themes`);
