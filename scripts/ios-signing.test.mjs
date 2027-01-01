import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { entitlementsFor, expand } from "./ios-entitlements.mjs";
import { bundleIds, sameSerial } from "./ios-profiles.mjs";

test("finds the app and its three extensions in the Xcode project, without the test bundles", () => {
  const pbxproj = readFileSync(new URL("../apple/App/Gryt.xcodeproj/project.pbxproj", import.meta.url), "utf8");
  assert.deepEqual(bundleIds(pbxproj), ["chat.gryt.app", "chat.gryt.app.share", "chat.gryt.app.notify", "chat.gryt.app.broadcast"]);
});

test("refuses a project with no extensions", () => {
  assert.throws(() => bundleIds("PRODUCT_BUNDLE_IDENTIFIER = chat.gryt.app;"), /extensions/);
});

test("matches certificate serials whatever their case and leading zeros", () => {
  assert.ok(sameSerial("00ab12", "AB12"));
  assert.ok(!sameSerial("ab12", "ab13"));
});

test("fills the app group from the project settings", () => {
  const got = expand({ "com.apple.security.application-groups": ["$(GRYT_APP_GROUP)"] }, { GRYT_APP_GROUP: "group.chat.gryt.app" });
  assert.deepEqual(got, { "com.apple.security.application-groups": ["group.chat.gryt.app"] });
  assert.throws(() => expand({ a: "$(GRYT_OTHER)" }, {}), /GRYT_OTHER/);
});

test("signs with the profile's push environment and the groups the target asks for", () => {
  const profile = {
    "application-identifier": "T.chat.gryt.app",
    "get-task-allow": false,
    "aps-environment": "production",
    "com.apple.security.application-groups": ["group.chat.gryt.app", "group.other"],
    "keychain-access-groups": ["T.*"],
  };
  const requested = { "aps-environment": "development", "com.apple.security.application-groups": ["group.chat.gryt.app"] };
  assert.deepEqual(entitlementsFor(requested, profile), {
    "application-identifier": "T.chat.gryt.app",
    "get-task-allow": false,
    "aps-environment": "production",
    "com.apple.security.application-groups": ["group.chat.gryt.app"],
  });
});

test("refuses a profile that lacks a group the target asks for", () => {
  const profile = { "com.apple.security.application-groups": ["group.other"] };
  assert.throws(() => entitlementsFor({ "com.apple.security.application-groups": ["group.chat.gryt.app"] }, profile), /group.chat.gryt.app/);
  assert.throws(() => entitlementsFor({ "aps-environment": "development" }, {}), /aps-environment/);
});
