import assert from "node:assert/strict";
import { test } from "node:test";
import { parseArgs } from "./playstore-upload.mjs";

test("defaults to internal", () => {
  assert.deepEqual(parseArgs(["a.aab", "--version-code", "5"]), { bundle: "a.aab", tracks: ["internal"], versionCode: 5 });
});

test("takes several tracks, flags before the bundle", () => {
  assert.deepEqual(parseArgs(["--track", "alpha,beta", "a.aab", "--version-code", "5"]).tracks, ["alpha", "beta"]);
});

test("refuses production, a missing bundle and a bad version code", () => {
  assert.throws(() => parseArgs(["a.aab", "--track", "production", "--version-code", "5"]), /unknown track/);
  assert.throws(() => parseArgs(["--version-code", "5"]), /no bundle/);
  assert.throws(() => parseArgs(["a.aab"]), /version-code/);
  assert.throws(() => parseArgs(["a.aab", "--version-code", "x"]), /version-code/);
});
