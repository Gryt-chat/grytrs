// Makes or reuses an App Store profile for the app and each extension over the App Store Connect API,
// installs them, and prints {bundle id: profile name} for a manual-signing export.
import { createSign } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

// xcodebuild -exportArchive reads the first, Xcode 26 the second.
const INSTALL_DIRS = [
  join(homedir(), "Library", "MobileDevice", "Provisioning Profiles"),
  join(homedir(), "Library", "Developer", "Xcode", "UserData", "Provisioning Profiles"),
];

export function bundleIds(pbxproj) {
  const ids = [...new Set([...pbxproj.matchAll(/PRODUCT_BUNDLE_IDENTIFIER = ([^;]+);/g)].map((m) => m[1].replace(/"/g, "")))]
    .filter((id) => !/tests$/.test(id))
    .sort((a, b) => a.length - b.length);
  if (ids.length < 2 || !ids.slice(1).every((id) => id.startsWith(`${ids[0]}.`))) {
    throw new Error(`expected the app and its extensions, found ${ids.join(", ") || "nothing"}`);
  }
  return ids;
}

export function sameSerial(a, b) {
  const norm = (s) => s.replace(/[^0-9a-f]/gi, "").replace(/^0+/, "").toUpperCase();
  return norm(a) === norm(b);
}

function token() {
  const id = process.env.GRYT_IOS_ASC_KEY_ID;
  const issuer = process.env.GRYT_IOS_ASC_ISSUER_ID;
  const path = process.env.GRYT_IOS_ASC_KEY_PATH;
  if (!id || !issuer || !path) throw new Error("set GRYT_IOS_ASC_KEY_ID, GRYT_IOS_ASC_ISSUER_ID and GRYT_IOS_ASC_KEY_PATH");
  const b64 = (o) => Buffer.from(JSON.stringify(o)).toString("base64url");
  const now = Math.floor(Date.now() / 1000);
  const unsigned = `${b64({ alg: "ES256", kid: id, typ: "JWT" })}.${b64({ iss: issuer, iat: now, exp: now + 600, aud: "appstoreconnect-v1" })}`;
  // Apple wants raw r||s; Node signs DER by default, which Apple calls a malformed token.
  const sig = createSign("SHA256").update(unsigned).sign({ key: readFileSync(path, "utf8"), dsaEncoding: "ieee-p1363" });
  return `${unsigned}.${sig.toString("base64url")}`;
}

async function api(path, init = {}) {
  const res = await fetch(`https://api.appstoreconnect.apple.com${path}`, {
    ...init,
    headers: { authorization: `Bearer ${token()}`, "content-type": "application/json" },
  });
  const text = await res.text();
  if (!res.ok) {
    let detail = text;
    try {
      detail = JSON.parse(text).errors.map((e) => `${e.title}: ${e.detail}`).join("\n");
    } catch {}
    throw new Error(`${res.status} ${init.method ?? "GET"} ${path}\n${detail}`);
  }
  return text ? JSON.parse(text) : null;
}

async function certificate(serial) {
  const { data } = await api("/v1/certificates?limit=200");
  const dist = data.filter((c) => c.attributes.certificateType === "DISTRIBUTION");
  const found = serial ? dist.filter((c) => sameSerial(c.attributes.serialNumber ?? "", serial)) : dist;
  if (found.length === 1) return found[0];
  throw new Error(`need exactly one distribution certificate${serial ? ` with serial ${serial}` : ""}, found ${found.length}`);
}

async function bundleResource(identifier) {
  const { data } = await api(`/v1/bundleIds?limit=200&filter[identifier]=${encodeURIComponent(identifier)}`);
  const found = data.find((b) => b.attributes.identifier === identifier);
  if (!found) throw new Error(`no App ID registered for ${identifier}`);
  return found;
}

async function ensurePush(bundle) {
  const { data } = await api(`/v1/bundleIds/${bundle.id}/bundleIdCapabilities`);
  if (data.some((c) => c.attributes.capabilityType === "PUSH_NOTIFICATIONS")) return false;
  await api("/v1/bundleIdCapabilities", {
    method: "POST",
    body: JSON.stringify({
      data: {
        type: "bundleIdCapabilities",
        attributes: { capabilityType: "PUSH_NOTIFICATIONS" },
        relationships: { bundleId: { data: { type: "bundleIds", id: bundle.id } } },
      },
    }),
  });
  return true;
}

// Same names as the React Native app's CI, which signs the same bundle ids, so both reuse one set.
async function profile(identifier, certId, wantsPush) {
  const name = `Gryt CI App Store ${identifier}`;
  const { data } = await api("/v1/profiles?limit=200&include=certificates");
  const existing = data.find((p) => p.attributes.name === name);
  const bundle = await bundleResource(identifier);
  const pushAdded = wantsPush && (await ensurePush(bundle));
  if (existing) {
    const carries = (existing.relationships?.certificates?.data ?? []).some((c) => c.id === certId);
    const hasPush = Buffer.from(existing.attributes.profileContent ?? "", "base64").includes("aps-environment");
    if (carries && existing.attributes.profileState === "ACTIVE" && (!wantsPush || (!pushAdded && hasPush))) return existing;
    await api(`/v1/profiles/${existing.id}`, { method: "DELETE" });
  }
  const { data: created } = await api("/v1/profiles", {
    method: "POST",
    body: JSON.stringify({
      data: {
        type: "profiles",
        attributes: { name, profileType: "IOS_APP_STORE" },
        relationships: {
          bundleId: { data: { type: "bundleIds", id: bundle.id } },
          certificates: { data: [{ type: "certificates", id: certId }] },
        },
      },
    }),
  });
  return created;
}

async function main() {
  const ids = bundleIds(readFileSync(new URL("../apple/App/Gryt.xcodeproj/project.pbxproj", import.meta.url), "utf8"));
  const cert = await certificate(process.env.GRYT_IOS_DIST_CERT_SERIAL);
  console.error(`certificate ${cert.id}, expires ${cert.attributes.expirationDate?.slice(0, 10)}`);
  const map = {};
  for (const id of ids) {
    const p = await profile(id, cert.id, id === ids[0]);
    for (const dir of INSTALL_DIRS) {
      mkdirSync(dir, { recursive: true });
      writeFileSync(join(dir, `${p.attributes.uuid}.mobileprovision`), Buffer.from(p.attributes.profileContent, "base64"));
    }
    map[id] = p.attributes.name;
    console.error(`  ${id}: ${p.attributes.name}, expires ${p.attributes.expirationDate?.slice(0, 10)}`);
  }
  console.log(JSON.stringify(map));
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) await main();
