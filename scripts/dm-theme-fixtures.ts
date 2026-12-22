// Preset data and fixtures for dm_theme_matches_gryt.rs, from @gryt/core's conversations/theme.ts.
//   node scripts/dm-theme-fixtures.ts <path to a Gryt-chat/core checkout>

import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const dir = process.argv[2];
if (!dir) throw new Error("usage: node scripts/dm-theme-fixtures.ts <path to a Gryt-chat/core checkout>");
const load = (file: string) => import(pathToFileURL(join(dir, "src/conversations", file)).href);
const t = { ...(await load("theme.ts")), ...(await load("themePresets.ts")), ...(await load("themePatterns.ts")) };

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
const pattern = { id: "waves-1", scale: 300, rotate: 359, opacity: 40, fade: "radial", ink: "#FFFFFF", stroke: 40, seed: 65535, icon: "heart", emoji: "\u{1F989}" };
const patterns = [
  pattern, { id: "nope" }, { id: "my-owl" }, { id: "none" }, { id: "WAVES-1" }, "waves-1", null, [], { scale: 100 },
  ...t.DM_THEME_PATTERN_IDS.map((id: string) => ({ id })),
  { ...pattern, scale: 49 }, { ...pattern, scale: 301 }, { ...pattern, rotate: -1 }, { ...pattern, rotate: 360 }, { ...pattern, rotate: 1.5 },
  { ...pattern, opacity: 2 }, { ...pattern, opacity: 41 }, { ...pattern, stroke: 39 }, { ...pattern, stroke: 301 }, { ...pattern, seed: 65536 },
  { ...pattern, scale: "100" }, { ...pattern, fade: "up" }, { ...pattern, fade: "none" }, { ...pattern, ink: "red" }, { ...pattern, ink: "#abc" },
  { ...pattern, icon: "Heart" }, { ...pattern, icon: "a".repeat(48) }, { ...pattern, icon: "a".repeat(49) }, { ...pattern, icon: "" },
  { ...pattern, emoji: "party" }, { ...pattern, emoji: "" }, { ...pattern, emoji: "\u{1F989}".repeat(96) }, { ...pattern, emoji: "\u{1F989}".repeat(97) },
  { ...pattern, emoji: "1\u{FE0F}\u{20E3}" }, { ...pattern, emoji: "\u{1F989}\n" }, { ...pattern, emoji: "\u{1F989}\u{85}" }, { ...pattern, extra: 1 },
];
const stored = t.DM_THEME_PRESETS.map(t.dmThemeOfPreset);
const inputs = [...stored, ...odd, ...patterns.map((p) => ({ ...base, pattern: p })), ...fills.map((sent) => ({ ...base, sent }))];
const customs = [
  ...colours.map((c) => ({ ...base, received: c, background: { kind: "solid", color: c } })),
  ...colours.slice(0, 12).flatMap((from) => colours.slice(10).map((to) => ({ ...base, background: { kind: "gradient", from, to } }))),
];

const ramp = Array.from({ length: 24 }, (_, i) => [`#${hex(i * 3).repeat(3)}`, `#${hex(255 - i * 5).repeat(3)}`]).flat();
const surfaces = [...greys, ...hues, ...ramp, ...t.DM_THEME_PRESETS.flatMap((p: { light: { background: object }; dark: { background: object } }) => [p.light, p.dark].flatMap((l) => Object.values(l.background).slice(1)))];
const out: Record<string, unknown[]> = {
  text: fills.map((fill) => ({ fill, text: t.dmThemeText(fill) })),
  parse: inputs.map((input) => ({ input: input === undefined ? null : input, output: t.parseDmTheme(input) })),
  look: [...stored, ...customs].flatMap((theme) => ["light", "dark"].map((mode) => ({ theme, mode, look: t.dmThemeLook(theme, mode), tokens: t.dmThemeTokens(theme, mode) }))),
  pattern: [...new Set(surfaces)].flatMap((surface) => ["light", "dark"].flatMap((mode) => [0.25, 0.9].map((wanted, i) => {
    const [ink, muted] = mode === "dark" ? [["#ffffff", "#ff8800"][i], "#888888"] : [["#000000", "#ff8800"][i], "#5b5d65"];
    return { surface, ink, muted, mode, wanted, backdrop: t.dmThemeBackdrop(surface, mode), alpha: t.dmThemePatternAlpha(surface, ink, muted, mode, wanted) };
  }))),
};
out.ink = [undefined, ...colours].flatMap((ink) => ["light", "dark"].map((mode) => ({ pattern: ink ? { id: "waves-1", ink } : null, mode, ink: t.dmThemePatternInk(ink ? { id: "waves-1", ink } : undefined, mode) })));
writeFileSync(new URL("../crates/gryt-core/data/dm_theme_presets.json", import.meta.url), JSON.stringify(t.DM_THEME_PRESETS) + "\n");
writeFileSync(new URL("../crates/gryt-core/tests/dm_theme_fixtures.json", import.meta.url), JSON.stringify(out) + "\n");
console.log(`${t.DM_THEME_PRESETS.length} presets, ${out.text.length} fills, ${out.parse.length} themes, ${out.pattern.length} pattern cases, ${out.ink.length} inks`);
