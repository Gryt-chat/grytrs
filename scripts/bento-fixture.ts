// Writes the fixture `bento_matches_the_real_thing.rs` asserts against, by
// running Gryt's own `lib/bentoLayout.ts` and printing what it returns:
//
//   node scripts/bento-fixture.ts > crates/gryt-core/tests/fixtures/bento.json
//
// Node 24 strips the types itself and the file imports nothing, so there is
// no build step. GRYT_CLIENT points at the client checkout; the default is
// the sibling superproject.
//
// Re-run it when `bentoLayout.ts` changes. A diff in the fixture is the
// Rust's problem, not the fixture's.

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";

const CLIENT = process.env.GRYT_CLIENT ?? "../gryt/packages/client";
const SRC = "src/packages/socket/src/lib/bentoLayout.ts";

// From origin/main, not the working tree: a submodule checkout here is often
// behind, and a fixture built from a stale rule proves nothing.
const source = execFileSync("git", ["-C", CLIENT, "show", `origin/main:${SRC}`], {
  encoding: "utf8",
  maxBuffer: 8 << 20,
});
const temp = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "bento-")), "bentoLayout.ts");
fs.writeFileSync(temp, source);
const { computeBentoLayout } = await import(pathToFileURL(temp).href);

type BentoItem = { id: string; kind: "share" | "cam" | "avatar"; ratio?: number };

const cases: Array<{ name: string; items: BentoItem[]; w: number; h: number; gap: number }> = [];
const mk = (n: number, kind: BentoItem["kind"]): BentoItem[] =>
  Array.from({ length: n }, (_, i) => ({ id: `${kind}${i}`, kind }));

for (const n of [1, 2, 3, 4, 5, 6, 7, 9, 12]) {
  cases.push({ name: `avatars-${n}-wide`, items: mk(n, "avatar"), w: 900, h: 640, gap: 12 });
  cases.push({ name: `avatars-${n}-narrow`, items: mk(n, "avatar"), w: 320, h: 620, gap: 12 });
}
cases.push({ name: "share+2", items: [{ id: "s", kind: "share" }, ...mk(2, "avatar")], w: 1000, h: 700, gap: 12 });
cases.push({ name: "cam+3", items: [{ id: "c", kind: "cam" }, ...mk(3, "avatar")], w: 1000, h: 700, gap: 12 });
cases.push({ name: "phone-cam", items: [{ id: "p", kind: "cam", ratio: 9 / 16 }], w: 800, h: 600, gap: 12 });
cases.push({ name: "share+cam+4", items: [{ id: "s", kind: "share" }, { id: "c", kind: "cam" }, ...mk(4, "avatar")], w: 1100, h: 720, gap: 12 });
cases.push({ name: "two-shares", items: [{ id: "s0", kind: "share" }, { id: "s1", kind: "share", ratio: 4 / 3 }, ...mk(3, "avatar")], w: 1100, h: 720, gap: 12 });
cases.push({ name: "zero-ratio", items: [{ id: "z", kind: "cam", ratio: 0 }, ...mk(2, "avatar")], w: 900, h: 640, gap: 12 });

const out: Record<string, unknown> = {};
for (const c of cases) {
  out[c.name] = {
    w: c.w, h: c.h, gap: c.gap,
    items: c.items,
    rects: computeBentoLayout(c.items, c.w, c.h, c.gap).map((r) => ({
      id: r.id, kind: r.kind,
      x: +r.x.toFixed(6), y: +r.y.toFixed(6),
      width: +r.width.toFixed(6), height: +r.height.toFixed(6),
    })),
  };
}
console.log(JSON.stringify(out, null, 1));
