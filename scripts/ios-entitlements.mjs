// `node scripts/ios-entitlements.mjs <bundle> <target .entitlements>` prints the entitlements one exported bundle
// is signed with: the keys its target asks for, with the values its embedded profile grants.
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const ALWAYS = ["application-identifier", "com.apple.developer.team-identifier", "get-task-allow", "beta-reports-active"];

const granted = (allowed, value) => allowed.some((a) => a === value || (typeof a === "string" && a.endsWith("*") && value.startsWith(a.slice(0, -1))));

export function expand(requested, settings) {
  const out = JSON.stringify(requested).replace(/\$\(([A-Z0-9_]+)\)/g, (m, name) => {
    if (!(name in settings)) throw new Error(`no ${name} in the project`);
    return settings[name];
  });
  return JSON.parse(out);
}

export function entitlementsFor(requested, profile) {
  const out = {};
  for (const key of ALWAYS) if (key in profile) out[key] = profile[key];
  const missing = [];
  for (const [key, want] of Object.entries(requested)) {
    if (!(key in profile)) {
      missing.push(key);
      continue;
    }
    const grant = profile[key];
    if (Array.isArray(want)) {
      const refused = want.filter((v) => !granted(Array.isArray(grant) ? grant : [grant], v));
      if (refused.length) missing.push(`${key} (${refused.join(", ")})`);
      out[key] = want;
    } else {
      out[key] = grant;
    }
  }
  if (missing.length) throw new Error(`the profile doesn't grant ${missing.join("; ")}`);
  return out;
}

function main() {
  const [bundle, targetFile] = process.argv.slice(2);
  if (!bundle || !targetFile) throw new Error("usage: ios-entitlements.mjs <bundle> <target .entitlements>");
  const toJson = (input) => JSON.parse(execFileSync("plutil", ["-convert", "json", "-o", "-", "-"], { input }).toString());
  const decoded = execFileSync("security", ["cms", "-D", "-i", join(bundle, "embedded.mobileprovision")]);
  const profile = toJson(execFileSync("plutil", ["-extract", "Entitlements", "xml1", "-o", "-", "-"], { input: decoded }));
  const pbxproj = readFileSync(new URL("../apple/App/Gryt.xcodeproj/project.pbxproj", import.meta.url), "utf8");
  const settings = Object.fromEntries([...pbxproj.matchAll(/^\s*(GRYT_[A-Z0-9_]+) = ([^;]+);/gm)].map((m) => [m[1], m[2]]));
  const requested = expand(toJson(readFileSync(targetFile)), settings);
  const plist = execFileSync("plutil", ["-convert", "xml1", "-o", "-", "-"], { input: JSON.stringify(entitlementsFor(requested, profile)) });
  process.stdout.write(plist);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main();
