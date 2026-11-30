// The same uploads to a TS and a Rust server with no image worker, then a diff of answers, rows and stored files.
//   NODE_PATH=<modules with jose, socket.io-client, sharp> node uploads.cjs <svg_corpus.json> <work> <first port>
const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const zlib = require("node:zlib");
const { execFileSync } = require("node:child_process");
const jose = require("jose");
const { io } = require("socket.io-client");
const sharp = require("sharp");

const [svgCorpus, work, port] = process.argv.slice(2);
const sides = [["ts", `http://127.0.0.1:${port}`], ["rs", `http://127.0.0.1:${Number(port) + 1}`]];
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function rng(seed) {
  let s = seed >>> 0;
  return () => ((s = (Math.imul(s, 1664525) + 1013904223) >>> 0) / 2 ** 32);
}

function pngChunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const td = Buffer.concat([Buffer.from(type, "latin1"), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(zlib.crc32(td));
  return Buffer.concat([len, td, crc]);
}

function pngClaiming(w, h) {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr.set([8, 2, 0, 0, 0], 8);
  return Buffer.concat([Buffer.from("89504e470d0a1a0a", "hex"), pngChunk("IHDR", ihdr), pngChunk("IDAT", zlib.deflateSync(Buffer.alloc(4))), pngChunk("IEND", Buffer.alloc(0))]);
}

async function pictures(dir) {
  const ff = (out, ...a) => execFileSync("ffmpeg", ["-hide_banner", "-loglevel", "error", "-y", ...a, path.join(dir, out)]);
  ff("still.png", "-f", "lavfi", "-i", "mandelbrot=size=640x480", "-frames:v", "1", "-pix_fmt", "rgb24");
  ff("anim-small.gif", "-f", "lavfi", "-i", "testsrc2=size=96x96:rate=10:duration=1");
  ff("anim-big.gif", "-f", "lavfi", "-i", "testsrc2=size=640x480:rate=5:duration=1");
  ff("still.bmp", "-f", "lavfi", "-i", "testsrc2=size=64x48", "-frames:v", "1");
  ff("still.tiff", "-f", "lavfi", "-i", "testsrc2=size=64x48", "-frames:v", "1", "-pix_fmt", "rgb24");
  const ycbcr = (out, size, pix, algo = "packbits") => ff(out, "-f", "lavfi", "-i", `testsrc2=size=${size}`, "-frames:v", "1", "-pix_fmt", pix, "-compression_algo", algo);
  ycbcr("ycbcr-420.tiff", "66x50", "yuv420p");
  ycbcr("ycbcr-420-big.tiff", "1201x901", "yuv420p", "deflate");
  ycbcr("ycbcr-410-lzw.tiff", "66x50", "yuv410p", "lzw");
  ycbcr("ycbcr-422.tiff", "66x50", "yuv422p", "raw");
  ycbcr("ycbcr-444.tiff", "66x50", "yuv444p");
  const read = (n) => fs.readFileSync(path.join(dir, n));
  const still = (w, h) => sharp(read("still.png")).resize(w, h, { fit: "fill" });
  const png = read("still.png");
  return [
    ["png", "image/png", png],
    ["jpg-big", "image/jpeg", await still(3000, 2000).jpeg().toBuffer()],
    ["png-tiny", "image/png", await still(12, 12).png().toBuffer()],
    ["png-wide", "image/png", await still(1000, 100).png().toBuffer()],
    ["webp", "image/webp", await still(300, 200).webp().toBuffer()],
    ["avif", "image/avif", await still(300, 200).avif().toBuffer()],
    ["gif-small", "image/gif", read("anim-small.gif")],
    ["gif-big", "image/gif", read("anim-big.gif")],
    ["webp-anim", "image/webp", await sharp(read("anim-big.gif"), { animated: true }).webp().toBuffer()],
    ["bmp", "image/bmp", read("still.bmp")],
    ["tiff", "image/tiff", read("still.tiff")],
    ...["420", "420-big", "410-lzw", "422", "444"].map((n) => [`tiff-ycbcr-${n}`, "image/tiff", read(`ycbcr-${n}.tiff`)]),
    ["tiff-ycbcr-jpeg", "image/tiff", await still(300, 200).tiff({ compression: "jpeg" }).toBuffer()],
    ["png-truncated", "image/png", png.subarray(0, 300)],
    ["png-garbage", "image/png", crypto.createHash("sha512").update("g").digest()],
    ["text-as-jpeg", "image/jpeg", Buffer.from("hello, not a picture")],
    ["png-as-octet", "application/octet-stream", png],
    ["png-as-text", "text/plain", png],
    ["png-40000-wide", "image/png", pngClaiming(40000, 40000)],
    ["png-empty", "image/png", Buffer.alloc(0)],
  ];
}

function videos(dir) {
  const src = (size, extra = "") => ["-f", "lavfi", "-i", `testsrc2=size=${size}:rate=10:duration=0.3${extra}`];
  const h264 = ["-c:v", "libx264", "-pix_fmt", "yuv420p"];
  const ff = (out, ...a) => {
    execFileSync("ffmpeg", ["-hide_banner", "-loglevel", "error", "-y", ...a, path.join(dir, out)]);
    return out;
  };
  const made = [
    [ff("h264.mp4", ...src("64x36"), ...h264), "video/mp4"],
    [ff("h264-faststart.mp4", ...src("64x36"), ...h264, "-movflags", "+faststart"), "video/mp4"],
    [ff("h264-frag.mp4", ...src("64x36"), ...h264, "-movflags", "frag_keyframe+empty_moov"), "video/mp4"],
    [ff("h264-audio.mp4", ...src("64x36"), "-f", "lavfi", "-i", "sine=duration=0.3", ...h264, "-c:a", "aac", "-movflags", "+faststart"), "video/mp4"],
    [ff("odd-321x181.mp4", ...src("321x181"), ...h264), "video/mp4"],
    [ff("portrait.mp4", ...src("36x64"), ...h264), "video/mp4"],
    [ff("h264.mov", ...src("64x36"), ...h264), "video/quicktime"],
    [ff("hevc.mov", ...src("64x36"), "-c:v", "libx265", "-tag:v", "hvc1", "-pix_fmt", "yuv420p", "-x265-params", "log-level=none"), "video/quicktime"],
    [ff("vp9.webm", ...src("64x36"), "-c:v", "libvpx-vp9", "-b:v", "100k"), "video/webm"],
    [ff("vp8.webm", ...src("64x36"), "-c:v", "libvpx", "-b:v", "100k"), "video/webm"],
    [ff("h264.mkv", ...src("64x36"), ...h264), "video/x-matroska"],
    [ff("anamorphic.mkv", ...src("64x36"), "-vf", "setsar=2", ...h264), "video/x-matroska"],
    [ff("anamorphic.webm", ...src("64x36"), "-vf", "setsar=3/2", "-c:v", "libvpx-vp9", "-b:v", "100k"), "video/webm"],
    [ff("audio-only.m4a", "-f", "lavfi", "-i", "sine=duration=0.3", "-c:a", "aac"), "video/mp4"],
  ];
  for (const deg of [90, 180, 270, -90]) {
    made.push([ff(`rot${deg}.mp4`, "-display_rotation", String(deg), "-i", path.join(dir, "h264-faststart.mp4"), "-c", "copy", "-movflags", "+faststart"), "video/mp4"]);
  }
  made.push([ff("rot90.mov", "-display_rotation", "90", "-i", path.join(dir, "h264.mov"), "-c", "copy"), "video/quicktime"]);
  const out = made.map(([n, t]) => [n, t, fs.readFileSync(path.join(dir, n))]);
  const rand = rng(2532);
  for (const [n, t, buf] of out.filter(([n]) => /^(h264-faststart\.mp4|rot90\.mp4|vp9\.webm|anamorphic\.mkv|h264-frag\.mp4|rot90\.mov)$/.test(n))) {
    for (const cut of [4, 8, 11, 12, 16, 40, 100, 300, 700, 1500, buf.length - 1]) out.push([`${n} cut ${cut}`, t, buf.subarray(0, cut)]);
    for (let i = 0; i < 20; i++) {
      const b = Buffer.from(buf);
      const at = Math.floor(rand() * Math.min(b.length, 3000));
      b[at] = i % 3 === 0 ? 0xff : i % 3 === 1 ? 0 : Math.floor(rand() * 256);
      out.push([`${n} flip ${at}`, t, b]);
    }
  }
  const huge = Buffer.alloc(4096);
  huge.writeUInt32BE(1, 0);
  huge.write("ftyp", 4, "latin1");
  huge.writeUInt32BE(0x001fffff, 8);
  out.push(["box-size-64bit", "video/mp4", huge]);
  const loops = Buffer.concat(Array.from({ length: 3000 }, () => Buffer.from("0000000866726565", "hex")));
  out.push(["3000-free-boxes", "video/mp4", Buffer.concat([Buffer.from("0000000866747970", "hex"), loops])]);
  const ebmlUnknown = Buffer.concat([Buffer.from("1a45dfa3801853806701ffffffffffffff", "hex"), Buffer.alloc(2000, 0xec)]);
  out.push(["ebml-unknown-size", "video/webm", ebmlUnknown]);
  out.push(["garbage", "video/mp4", crypto.createHash("sha512").update("v").digest()]);
  out.push(["empty", "video/mp4", Buffer.alloc(0)]);
  return out;
}

async function identity() {
  const k = await jose.generateKeyPair("ES256", { extractable: true });
  const j = await jose.exportJWK(k.publicKey);
  const jwk = { crv: j.crv, kty: j.kty, x: j.x, y: j.y };
  const sub = "key:" + (await jose.calculateJwkThumbprint(jwk));
  const now = Math.floor(Date.now() / 1000);
  const cert = await new jose.SignJWT({ jwk, iss: "gryt:self", sub, iat: now, exp: now + 3600 }).setProtectedHeader({ alg: "ES256" }).sign(k.privateKey);
  return { k, sub, cert };
}

async function join(url, id) {
  const s = await new Promise((r) => { const s = io(url, { transports: ["websocket"], reconnection: false }); s.on("connect", () => r(s)); });
  const once = (events) => new Promise((r) => events.forEach((e) => s.once(e, (d) => r([e, d]))));
  s.emit("server:join", { nickname: "Kari" });
  const [, ch] = await once(["server:challenge", "server:error"]);
  const now = Math.floor(Date.now() / 1000);
  const assertion = await new jose.SignJWT({ nonce: ch.nonce, iss: id.sub, sub: id.sub, aud: ch.serverHost, iat: now, exp: now + 60 }).setProtectedHeader({ alg: "ES256" }).sign(id.k.privateKey);
  s.emit("server:verify", { certificate: id.cert, assertion });
  const [e, j] = await once(["server:joined", "server:error"]);
  s.close();
  if (e !== "server:joined") throw new Error(url + " " + JSON.stringify(j));
  return j.accessToken;
}

const B = "----upload-parity";
const part = (headers, body) => Buffer.concat([Buffer.from(`--${B}\r\n${headers.join("\r\n")}\r\n\r\n`), Buffer.from(body), Buffer.from("\r\n")]);
const field = (name, value) => part([`Content-Disposition: form-data; name="${name}"`], value);
const file = (name, type, body, at = "file") => part([`Content-Disposition: form-data; name="${at}"; filename="${name}"`, `Content-Type: ${type}`], body);
const form = (parts) => Buffer.concat([...parts, Buffer.from(`--${B}--\r\n`)]);

function diff(a, b, at = "") {
  if (JSON.stringify(a) === JSON.stringify(b)) return [];
  if (a && b && typeof a === "object" && typeof b === "object") {
    return [...new Set([...Object.keys(a), ...Object.keys(b)])].flatMap((k) => diff(a[k], b[k], `${at}.${k}`));
  }
  return [`${at}: TS ${JSON.stringify(a)} | RS ${JSON.stringify(b)}`];
}

(async () => {
  const dir = path.join(work, "corpus");
  fs.mkdirSync(dir, { recursive: true });
  const svgs = JSON.parse(fs.readFileSync(svgCorpus, "utf8")).map((c) => [c.name, Buffer.from(c.input, "base64"), c.rust]);
  const pics = await pictures(dir);
  const vids = videos(dir);
  const cases = [];
  for (const [n, b, known] of svgs) cases.push({ name: `svg ${n}`, route: "", known, parts: [file(`${n}.svg`, "image/svg+xml", b)] });
  for (const [n, b] of svgs.slice(0, 12)) cases.push({ name: `svg ${n} as octet`, route: "", parts: [file(`${n}.svg`, "application/octet-stream", b)] });
  for (const route of ["/avatar", "/banner", "/group-icon", "/webhook-avatar"]) {
    for (const [n, b] of svgs.slice(0, 6).concat(svgs.filter(([n]) => /script|onload/.test(n)).slice(0, 3))) {
      cases.push({ name: `svg ${n}`, route, parts: [file("p.svg", "image/svg+xml", b)] });
    }
    for (const [n, t, b] of pics) cases.push({ name: n, route, cut: true, parts: [file(`p-${n}`, t, b)] });
    cases.push({ name: "video", route, parts: [file("v.mp4", "video/mp4", vids[0][2])] });
  }
  for (const [n, b] of svgs.slice(0, 6).concat(svgs.filter(([n]) => /script|two-roots|text-before|entities-numeric/.test(n)).slice(0, 5))) {
    cases.push({ name: `svg ${n}`, route: "/icon", parts: [file("i.svg", "image/svg+xml", b)] });
  }
  for (const [n, t, b] of pics) {
    cases.push({ name: n, route: "/icon", cut: true, parts: [file(`i-${n}`, t.replace(/image\/(bmp|tiff)/, "image/png"), b)] });
  }
  for (const [n, t, b] of pics) {
    cases.push({ name: n, route: "", parts: [file(n, t, b)] });
    cases.push({ name: `${n} claimed`, route: "", parts: [field("width", "640"), field("height", "480"), file(n, t, b)] });
    cases.push({ name: `${n} half claim`, route: "", parts: [field("width", "640"), field("height", "x"), file(n, t, b)] });
  }
  for (const [n, t, b] of vids) {
    cases.push({ name: n, route: "", parts: [file(n.split(" ")[0], t, b)] });
    cases.push({ name: `${n} claimed`, route: "", parts: [field("width", "1279.6"), field("height", "720"), file(n.split(" ")[0], t, b)] });
  }
  for (const [n, t, b] of vids.slice(0, 3)) {
    cases.push({ name: `${n} claimed too wide`, route: "", parts: [field("width", "40000"), field("height", "10"), file(n, t, b)] });
    cases.push({ name: `${n} labelled octet`, route: "", parts: [file(n, "application/octet-stream", b)] });
  }

  const pic = (n) => pics.find((p) => p[0] === n)[2];
  for (const [n, t, b] of pics) cases.push({ name: n, route: "/emojis", parts: [field("name", `e_${n.replace(/-/g, "_")}`), file(n, t, b)] });
  for (const [n, t, from] of [["png", "image/gif", "png"], ["png", "image/webp", "png"], ["png", "image/avif", "png"], ["gif", "image/png", "gif-small"], ["tiff", "image/gif", "tiff-ycbcr-420"]]) {
    cases.push({ name: `${from} claimed ${t}`, route: "/emojis", parts: [field("name", `c_${from.replace(/-/g, "_")}_${t.slice(6)}`), file(`x.${n}`, t, pic(from))] });
  }
  const batch = [["png", "image/png"], ["gif-small", "image/gif"], ["tiff-ycbcr-410-lzw", "image/tiff"], ["png-garbage", "image/png"]];
  cases.push({ name: "batch", route: "/emojis", parts: [field("names", JSON.stringify(batch.map(([n]) => `b_${n.replace(/-/g, "_")}`))), ...batch.map(([n, t]) => file(n, t, pic(n), "files"))] });
  cases.push({ name: "queued", route: "/emojis/stage", parts: [field("names", JSON.stringify(batch.map(([n]) => `q_${n.replace(/-/g, "_")}`))), ...batch.map(([n, t]) => file(n, t, pic(n), "files"))] });
  const zipped = path.join(dir, "zip");
  fs.mkdirSync(zipped, { recursive: true });
  for (const [n, ext] of [["png", "png"], ["gif-small", "gif"], ["webp-anim", "webp"], ["avif", "avif"], ["tiff-ycbcr-420", "tiff"], ["png-garbage", "png"]]) fs.writeFileSync(path.join(zipped, `z_${n.replace(/-/g, "_")}.${ext}`), pic(n));
  execFileSync("zip", ["-q", "-j", path.join(dir, "emoji.zip"), ...fs.readdirSync(zipped).sort().map((f) => path.join(zipped, f))]);
  cases.push({ name: "zip", route: "/emojis", parts: [file("set.zip", "application/zip", fs.readFileSync(path.join(dir, "emoji.zip")), "files")] });

  const id = await identity();
  const results = {};
  for (const [side, url] of sides) {
    const token = await join(url, id);
    const data = path.join(work, `data-${side}`);
    const sql = (q) => JSON.parse(execFileSync("sqlite3", ["-json", path.join(data, "gryt.db"), q]).toString() || "[]");
    const me = sql("SELECT server_user_id FROM users")[0].server_user_id;
    const stored = async (key, cut) => {
      if (!key) return null;
      const p = path.join(data, "gryt", key);
      if (!fs.existsSync(p)) return "missing";
      const bytes = fs.readFileSync(p);
      const meta = fs.existsSync(`${p}.meta`) ? fs.readFileSync(`${p}.meta`, "utf8") : null;
      const m = await Promise.resolve().then(() => sharp(bytes, { animated: true }).metadata()).then((m) => ({ format: m.format, width: m.width, height: m.height, pages: m.pages ?? 1 }), () => null);
      return { sha: cut ? "<cut>" : crypto.createHash("sha256").update(bytes).digest("hex"), meta, picture: m };
    };
    const rows = [];
    const named = new Map();
    for (const c of cases) {
      const res = await fetch(c.route === "/icon" ? `${url}/api/server/icon` : c.route.startsWith("/emojis") ? `${url}/api${c.route}` : `${url}/api/uploads${c.route}`, { method: "POST", body: form(c.parts), headers: { "content-type": `multipart/form-data; boundary=${B}`, authorization: `Bearer ${token}` } });
      const text = await res.text();
      let body;
      try { body = JSON.parse(text); } catch { body = text.slice(0, 120); }
      if (c.route.startsWith("/emojis")) {
        const jobs = (body?.jobs ?? []).map((j) => j.job_id).filter(Boolean);
        for (const j of jobs) for (let i = 0; i < 150 && sql(`SELECT 1 FROM emoji_jobs WHERE job_id = '${j}' AND status IN ('queued', 'processing')`).length; i++) await sleep(200);
        const names = [body?.name, ...(body?.results ?? []).map((r) => r.name), ...(body?.jobs ?? []).map((j) => j.name)].filter((n) => typeof n === "string");
        const emojis = [];
        for (const n of names) for (const row of sql(`SELECT name, s3_key FROM emojis WHERE name = '${n}'`)) emojis.push({ ...row, stored: await stored(row.s3_key, true) });
        const states = jobs.flatMap((j) => sql(`SELECT name, status, error_message, raw_content_type, out_s3_key, out_content_type FROM emoji_jobs WHERE job_id = '${j}'`));
        const unid = (v) => JSON.parse(JSON.stringify(v ?? null).replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "<uuid>"));
        rows.push([`${c.route} ${c.name}`, res.status, unid(body), emojis, states]);
        continue;
      }
      const ids = [body?.fileId, body?.avatarFileId, body?.bannerFileId].filter((v) => typeof v === "string");
      for (let i = 0; body?.processing && i < 150 && sql(`SELECT 1 FROM files WHERE file_id = '${ids[0]}' AND s3_key LIKE '%.avif'`).length; i++) await sleep(200);
      if (body?.processing) await sleep(500);
      const mask = (v) => JSON.parse(ids.reduce((s, f, i) => s.split(f).join(`<id${i}>`), JSON.stringify(v ?? null).split(me).join("<me>")));
      const files = [];
      for (const f of ids) {
        for (const row of sql(`SELECT * FROM files WHERE file_id = '${f}'`)) {
          delete row.created_at;
          const cut = c.cut && !String(row.mime).includes("svg");
          if (cut) row.size = "<cut>";
          // sharp's dominant for this file isn't its histogram's peak (GRYT-2539).
          if (c.name === "tiff-ycbcr-444") row.dominant_color = "<not compared>";
          files.push({ ...row, stored: await stored(row.s3_key, cut), thumb: await stored(row.thumbnail_key, true), jobs: sql(`SELECT raw_s3_key, raw_content_type, raw_bytes, status FROM image_jobs WHERE file_id = '${f}'`) });
        }
      }
      ids.forEach((f) => named.set(f, `${c.route} ${c.name}`));
      const user = Object.values(sql("SELECT avatar_file_id, banner_file_id FROM users")[0]).map((f) => f && (named.get(f) ?? "unknown"));
      if (c.route === "/icon") {
        const icon = sql("SELECT icon_url FROM server_config")[0]?.icon_url ?? null;
        const unhost = (v) => JSON.parse(JSON.stringify(v ?? null).replace(/127\.0\.0\.1_\d+/g, "<host>").replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "<uuid>"));
        const file = icon && !icon.startsWith("http") ? await stored(icon, !icon.endsWith(".svg")) : null;
        rows.push([`/icon ${c.name}`, res.status, unhost(body), unhost(icon), file]);
        continue;
      }
      rows.push([`${c.route || "/"} ${c.name}`, res.status, mask(body), mask(files), user]);
    }
    results[side] = rows;
  }

  let diffs = 0;
  let known = 0;
  results.ts.forEach((a, i) => {
    const b = results.rs[i];
    const k = cases[i].known;
    if (k && b[1] === 400 && b[2]?.message === k) return void known++;
    const d = diff(a, b);
    diffs += d.length;
    if (d.length || process.env.VERBOSE) console.log(`${a[0]}: ${a[1]} ${String(JSON.stringify(a[2])).slice(0, 140)} ${d.length ? d.length + " DIFF" : "same"}`);
    d.slice(0, 6).forEach((l) => console.log("    ", l.slice(0, 300)));
  });
  const videoRows = results.ts.filter((r) => /\.(mp4|mov|webm|mkv|m4a)|box|ebml|garbage|empty/.test(r[0]) && r[3]?.[0]?.width != null).length;
  console.log(`CASES ${results.ts.length} (videos with a size: ${videoRows}) KNOWN ${known} DIFFS ${diffs}`);
  process.exit(diffs ? 1 : 0);
})().catch((e) => { console.error(e); process.exit(2); });
