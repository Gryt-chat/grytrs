// The TS card normaliser and file URL key over crafted inputs, for the Rust tests. Run from a TS server checkout:
// node -r ts-node/register/transpile-only <this> . <client-rs>/crates/gryt-server/src/db/members_corpus.json
const path = require("node:path");
const fs = require("node:fs");
const { createRequire } = require("node:module");

const [serverDir, out] = process.argv.slice(2);
process.env.JWT_SECRET = "corpus-secret";
const req = createRequire(path.join(path.resolve(serverDir), "package.json"));
const { readStoredCardStyle } = req("./src/utils/memberCard.ts");
const { generateFileUrlKey } = req("./src/utils/fileUrl.ts");

const styles = [
  null, "", "not json", "[]", "5", "{}", '{"plain":true}', '{"plain":true,"pattern":"dots"}',
  '{"fill":"gradient","c1":"#ABCDEF","c2":" 123456 ","angle":45.0}', '{"fill":"gradient","c1":"abcdef"}',
  '{"fill":"solid","c1":"#abc"}', '{"fill":"owl","c1":"#abcdef"}', '{"angle":400,"fill":"gradient","c1":"#000000","c2":"#ffffff"}',
  '{"pattern":"none"}', '{"pattern":"Dots"}', '{"pattern":"' + "a".repeat(33) + '"}', '{"cover":"card","fade":"none","colours":"banner","fade2":1}',
  '{"pScale":100,"pRotate":0,"pOpacity":2,"pFade":"none","pSeed":65536,"pStroke":100,"edge":1}',
  '{"pScale":50.5,"pRotate":359,"pOpacity":40,"pFade":"radial","pSeed":0,"pStroke":300,"edge":0,"pLayer":"front","bannerSize":"card"}',
  '{"pInk":"#FfFfFf","pIcon":"heart-fill","pEmoji":"😀"}', '{"pEmoji":"a\\u0085"}', '{"pEmoji":""}', '{"pIcon":"Heart"}',
  '{"edge":6,"plain":true}', '{"bannerSize":"tall","pLayer":"back"}',
];
const card = styles.map((s) => ({ stored: s, out: readStoredCardStyle(s) }));

const payload = { grytUserId: "key:abc", serverUserId: "user_1", nickname: "Kari", serverHost: "chat.test:5000", tokenVersion: 3, userTokenVersion: 1 };
const older = { ...payload, userTokenVersion: undefined };
const nowMs = 1795651200123;
const fileUrlKeys = [payload, older].map((p) => ({ payload: p, nowMs, out: generateFileUrlKey(p, nowMs) }));

fs.writeFileSync(out, JSON.stringify({ secret: process.env.JWT_SECRET, card, fileUrlKeys }, null, 1) + "\n");
