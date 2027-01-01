// A made-up account service on loopback: one account, a key of its own, and refresh tokens that keep working.
import { createHash, createPrivateKey, createPublicKey, generateKeyPairSync, randomUUID, sign } from "node:crypto";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";

const [port, file] = process.argv.slice(2);
const here = `http://127.0.0.1:${port}`;
const held = existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) : { sub: randomUUID(), key: generateKeyPairSync("ec", { namedCurve: "P-256" }).privateKey.export({ format: "jwk" }), refresh: [] };
const save = () => writeFileSync(file, JSON.stringify(held));
save();
const key = createPrivateKey({ key: held.key, format: "jwk" });
const b64 = (v) => Buffer.from(JSON.stringify(v)).toString("base64url");
const jwt = (claims) => {
  const now = Math.floor(Date.now() / 1000);
  const text = `${b64({ alg: "ES256", typ: "JWT", kid: "test" })}.${b64({ iat: now, ...claims, exp: now + claims.exp })}`;
  return `${text}.${sign("sha256", Buffer.from(text), { key, dsaEncoding: "ieee-p1363" }).toString("base64url")}`;
};
const thumbprint = ({ crv, kty, x, y }) => createHash("sha256").update(JSON.stringify({ crv, kty, x, y })).digest("base64url");
const tokens = () => {
  held.refresh.push(randomUUID());
  save();
  const who = { iss: `${here}/realms/test`, sub: held.sub, preferred_username: "kari", email: "kari@example.com", exp: 300 };
  return { access_token: jwt({ ...who, typ: "Bearer" }), id_token: jwt(who), refresh_token: held.refresh.at(-1), expires_in: 300, token_type: "Bearer" };
};

createServer(async (req, res) => {
  let body = "";
  for await (const part of req) body += part;
  const answer = (status, v) => { console.log(new Date().toISOString(), req.method, req.url, status); res.writeHead(status, { "content-type": "application/json" }).end(JSON.stringify(v)); };
  if (req.url === "/.well-known/jwks.json") return answer(200, { keys: [{ ...createPublicKey(key).export({ format: "jwk" }), kid: "test", alg: "ES256", use: "sig" }] });
  if (req.url === "/test/sign-in") return answer(200, tokens());
  if (req.url === "/realms/test/protocol/openid-connect/token") return held.refresh.includes(new URLSearchParams(body).get("refresh_token")) ? answer(200, tokens()) : answer(400, { error: "invalid_grant" });
  if (req.url === "/api/v1/certificate") {
    const { jwk, proof } = JSON.parse(body);
    // As the real one does: which account key this is, so a server knows the person's next device.
    const seed = proof && thumbprint(JSON.parse(Buffer.from(proof.split(".")[0], "base64url")).jwk);
    return answer(200, { certificate: jwt({ iss: here, sub: held.sub, jwk, seed, preferred_username: "kari", exp: 7 * 86400 }) });
  }
  if (req.url.startsWith("/api/v1/account-key/")) return answer(200, { known: true, multi: true, resetAt: null, ok: true });
  answer(404, {});
}).listen(Number(port), "127.0.0.1");
