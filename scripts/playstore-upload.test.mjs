import assert from "node:assert/strict";
import { test } from "node:test";
import { commit, parseArgs } from "./playstore-upload.mjs";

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

function fakePlay({ commits, releases }) {
  const calls = [];
  globalThis.fetch = async (url, init) => {
    calls.push(`${init.method} ${url.replace(/^.*\/edits/, "")}`);
    if (url.endsWith(":commit")) {
      const next = commits.shift();
      if (next instanceof Error) throw next;
      return new Response(next === 200 ? "{}" : '{"error":{"message":"no"}}', { status: next });
    }
    if (init.method === "POST") return new Response('{"id":"check"}', { status: 200 });
    if (init.method === "GET") return new Response(JSON.stringify({ releases }), { status: 200 });
    return new Response(null, { status: 204 });
  };
  return calls;
}

const liveRelease = [{ status: "completed", versionCodes: ["7"] }];

test("a commit that answers 4xx succeeds when the version is already live", async () => {
  const calls = fakePlay({ commits: [400], releases: liveRelease });
  await commit("t", "e1", ["internal"], 7);
  assert.equal(calls.filter((c) => c.endsWith(":commit")).length, 1);
  assert.ok(calls.includes("GET /check/tracks/internal"));
});

test("a refused commit still fails when the version is not live", async () => {
  fakePlay({ commits: [400], releases: [{ status: "completed", versionCodes: ["6"] }] });
  await assert.rejects(commit("t", "e1", ["internal"], 7), /failed \(400\)/);
});

test("a commit that fails on the network is tried again", async () => {
  const calls = fakePlay({ commits: [new Error("socket hang up"), 200], releases: [] });
  await commit("t", "e1", ["internal"], 7);
  assert.equal(calls.filter((c) => c.endsWith(":commit")).length, 2);
});
