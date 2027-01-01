// Pushes a signed AAB to a Play track: open an edit, upload, set the track, commit.
import { createSign } from "node:crypto";
import { readFile } from "node:fs/promises";
import { basename } from "node:path";
import { pathToFileURL } from "node:url";

const PACKAGE_NAME = "chat.gryt.mobile";
const API = "https://androidpublisher.googleapis.com/androidpublisher/v3";
const UPLOAD = "https://androidpublisher.googleapis.com/upload/androidpublisher/v3";
const SCOPE = "https://www.googleapis.com/auth/androidpublisher";
// Production is left out on purpose: a typo must not become a public release.
export const TRACKS = ["internal", "alpha", "beta"];
const RETRY_MS = [1000, 3000, 9000];

export function parseArgs(argv) {
  const value = (flag) => {
    const i = argv.indexOf(flag);
    return i === -1 ? undefined : argv[i + 1];
  };
  const bundle = argv.find((a, i) => !a.startsWith("--") && !argv[i - 1]?.startsWith("--"));
  if (!bundle) throw new Error("no bundle given");
  const tracks = (value("--track") ?? "internal").split(",").filter(Boolean);
  if (tracks.length === 0) throw new Error("no track given");
  for (const t of tracks) if (!TRACKS.includes(t)) throw new Error(`unknown track ${JSON.stringify(t)}`);
  const code = value("--version-code");
  if (!/^\d+$/.test(code ?? "")) throw new Error("--version-code must be a number");
  return { bundle, tracks, versionCode: Number(code) };
}

async function fetchWithRetry(url, init, what) {
  for (let attempt = 0; ; attempt++) {
    const last = attempt >= RETRY_MS.length;
    try {
      const res = await fetch(url, init);
      // Only 429 and 5xx: retrying a 4xx would hide a clock-skew 401 or a 403 still propagating.
      if (!(res.status === 429 || res.status >= 500) || last) return res;
      console.log(`    ${what} answered ${res.status}; trying again`);
    } catch (error) {
      if (last) throw error;
      console.log(`    ${what} did not answer (${error.message}); trying again`);
    }
    await new Promise((r) => setTimeout(r, RETRY_MS[attempt]));
  }
}

async function failure(res, what) {
  const text = await res.text();
  let detail = text;
  try {
    detail = JSON.parse(text).error?.message ?? text;
  } catch {}
  return Object.assign(new Error(`${what} failed (${res.status}): ${detail}`), { status: res.status });
}

async function accessToken(key) {
  const now = Math.floor(Date.now() / 1000);
  const b64 = (o) => Buffer.from(JSON.stringify(o)).toString("base64url");
  const unsigned = `${b64({ alg: "RS256", typ: "JWT" })}.${b64({
    iss: key.client_email,
    scope: SCOPE,
    aud: "https://oauth2.googleapis.com/token",
    iat: now,
    exp: now + 3600,
  })}`;
  const signature = createSign("RSA-SHA256").update(unsigned).sign(key.private_key).toString("base64url");
  const res = await fetchWithRetry(
    "https://oauth2.googleapis.com/token",
    {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams({
        grant_type: "urn:ietf:params:oauth:grant-type:jwt-bearer",
        assertion: `${unsigned}.${signature}`,
      }),
    },
    "the token exchange",
  );
  if (!res.ok) throw await failure(res, "token exchange");
  return (await res.json()).access_token;
}

async function api(token, method, path, body, retry = true) {
  const init = {
    method,
    headers: { authorization: `Bearer ${token}`, ...(body ? { "content-type": "application/json" } : {}) },
    body: body ? JSON.stringify(body) : undefined,
  };
  const res = retry ? await fetchWithRetry(`${API}${path}`, init, `${method} ${path}`) : await fetch(`${API}${path}`, init);
  if (!res.ok) throw await failure(res, `${method} ${path}`);
  const text = await res.text();
  return text ? JSON.parse(text) : {};
}

async function live(token, tracks, versionCode) {
  const edit = await api(token, "POST", `/applications/${PACKAGE_NAME}/edits`);
  try {
    for (const track of tracks) {
      const { releases = [] } = await api(token, "GET", `/applications/${PACKAGE_NAME}/edits/${edit.id}/tracks/${track}`);
      if (!releases.some((r) => r.status === "completed" && r.versionCodes?.includes(String(versionCode)))) return false;
    }
    return true;
  } finally {
    await api(token, "DELETE", `/applications/${PACKAGE_NAME}/edits/${edit.id}`).catch(() => {});
  }
}

// A commit whose answer was lost may have gone through, and then a retry gets a 4xx, so ask the tracks.
export async function commit(token, editId, tracks, versionCode) {
  for (let attempt = 0; ; attempt++) {
    try {
      await api(token, "POST", `/applications/${PACKAGE_NAME}/edits/${editId}:commit`, undefined, false);
      return;
    } catch (error) {
      if (await live(token, tracks, versionCode).catch(() => false)) {
        console.log(`    the commit said ${error.message}, but versionCode ${versionCode} is live`);
        return;
      }
      const retryable = error.status === undefined || error.status === 429 || error.status >= 500;
      if (!retryable || attempt >= RETRY_MS.length) throw error;
      console.log(`    the commit failed (${error.message}); trying again`);
    }
    await new Promise((r) => setTimeout(r, RETRY_MS[attempt]));
  }
}

async function main() {
  let args;
  try {
    args = parseArgs(process.argv.slice(2));
  } catch (e) {
    console.error(`playstore-upload: ${e.message}\nUsage: node scripts/playstore-upload.mjs <bundle.aab> [--track internal[,alpha]] --version-code <n>\nTracks: ${TRACKS.join(", ")}. Set GRYT_PLAY_SERVICE_ACCOUNT to the key file.`);
    process.exit(1);
  }
  const keyPath = process.env.GRYT_PLAY_SERVICE_ACCOUNT;
  if (!keyPath) throw new Error("GRYT_PLAY_SERVICE_ACCOUNT is not set");
  const key = JSON.parse(await readFile(keyPath, "utf8"));
  if (!key.client_email || !key.private_key) throw new Error("the key file has no client_email and private_key");

  const bundle = await readFile(args.bundle);
  console.log(`==> ${basename(args.bundle)}, ${(bundle.length / 1024 / 1024).toFixed(1)} MB`);
  const token = await accessToken(key);
  const edit = await api(token, "POST", `/applications/${PACKAGE_NAME}/edits`);
  try {
    const res = await fetchWithRetry(
      `${UPLOAD}/applications/${PACKAGE_NAME}/edits/${edit.id}/bundles?uploadType=media`,
      { method: "POST", headers: { authorization: `Bearer ${token}`, "content-type": "application/octet-stream" }, body: bundle },
      "the upload",
    );
    if (!res.ok) throw await failure(res, "upload");
    const uploaded = await res.json();
    console.log(`    versionCode ${uploaded.versionCode}`);
    if (uploaded.versionCode !== args.versionCode) {
      throw new Error(`the bundle is versionCode ${uploaded.versionCode}, the build said ${args.versionCode}`);
    }
    // completed, not draft: a draft is a release nobody can install.
    for (const track of args.tracks) {
      await api(token, "PUT", `/applications/${PACKAGE_NAME}/edits/${edit.id}/tracks/${track}`, {
        track,
        releases: [{ versionCodes: [String(uploaded.versionCode)], status: "completed" }],
      });
      console.log(`==> track ${track}`);
    }
    await commit(token, edit.id, args.tracks, uploaded.versionCode);
    console.log(`==> committed to ${args.tracks.join(", ")}`);
  } catch (error) {
    // An abandoned edit shows as unfinished changes in the Console until it expires.
    await api(token, "DELETE", `/applications/${PACKAGE_NAME}/edits/${edit.id}`).catch(() => {});
    throw error;
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) await main();
