// The parity steps. setup <corpus> <data dir>: a DATA_DIR with the server's three tables and a
// job for every file and use. wait <db>: returns once no job is left. diff <node dir> <rust dir>.
const { DatabaseSync } = require("node:sqlite");
const fs = require("fs");
const path = require("path");
const [step, ...args] = process.argv.slice(2);

function setup(corpus, dataDir) {
  fs.rmSync(dataDir, { recursive: true, force: true });
  fs.mkdirSync(path.join(dataDir, "gryt"), { recursive: true });
  const db = new DatabaseSync(path.join(dataDir, "gryt.db"));
  db.exec("PRAGMA journal_mode = WAL");
  db.exec(`CREATE TABLE server_config (id TEXT PRIMARY KEY DEFAULT 'config', upload_max_bytes INTEGER, avatar_thumb_px INTEGER, chat_video_mode TEXT NOT NULL DEFAULT 'original');
  CREATE TABLE files (file_id TEXT PRIMARY KEY, s3_key TEXT NOT NULL, mime TEXT, size INTEGER, width INTEGER, height INTEGER, thumbnail_key TEXT, thumbnail_px INTEGER, original_name TEXT, dominant_color TEXT, created_at TEXT NOT NULL, deleted_at TEXT, uploaded_by_server_user_id TEXT);
  CREATE TABLE image_jobs (job_id TEXT PRIMARY KEY, file_id TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'queued', raw_s3_key TEXT NOT NULL, raw_content_type TEXT NOT NULL, raw_bytes INTEGER NOT NULL DEFAULT 0, error_message TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);`);
  db.prepare("INSERT INTO server_config (id, upload_max_bytes, avatar_thumb_px) VALUES ('config', 200000, 192)").run();
  const MIME = { jpg: "image/jpeg", png: "image/png", gif: "image/gif", webp: "image/webp", avif: "image/avif", svg: "image/svg+xml", bin: "application/octet-stream" };
  const put = (key, src, mime) => {
    const p = path.join(dataDir, "gryt", key);
    fs.mkdirSync(path.dirname(p), { recursive: true });
    fs.copyFileSync(src, p);
    fs.writeFileSync(p + ".meta", JSON.stringify({ contentType: mime }));
  };
  const addFile = (id, key, mime, size, at) => db.prepare("INSERT INTO files (file_id, s3_key, mime, size, created_at) VALUES (?, ?, ?, ?, ?)").run(id, key, mime, size, at);
  let n = 0;
  const at = () => new Date(Date.UTC(2020, 0, 1) + n++ * 1000).toISOString();
  const files = fs.readdirSync(corpus).filter((f) => !f.startsWith(".")).sort();
  for (const f of files) {
    const src = path.join(corpus, f);
    const ext = f.split(".").pop();
    const mime = f === "png-as-jpg.jpg" ? "image/jpeg" : MIME[ext] ?? "application/octet-stream";
    const size = fs.statSync(src).size;
    const base = f.replace(/\W/g, "_");
    for (const [use, folder] of [["upload", "uploads"], ["banner", "banners"], ["avatar", "avatars"], ["emoji", "emojis"]]) {
      const id = `q-${use}-${base}`, key = `quarantine/${folder}/${id}`, t = at();
      put(key, src, mime);
      addFile(id, key, mime, size, t);
      db.prepare("INSERT INTO image_jobs (job_id, file_id, status, raw_s3_key, raw_content_type, raw_bytes, created_at, updated_at) VALUES (?, ?, 'queued', ?, ?, ?, ?, ?)").run(`job-${id}`, id, key, mime, size, t, t);
    }
    const id = `l-${base}`, key = `uploads/${id}.${ext}`, t = at();
    put(key, src, mime);
    addFile(id, key, mime, size, t);
    db.prepare("INSERT INTO image_jobs (job_id, file_id, status, raw_s3_key, raw_content_type, raw_bytes, created_at, updated_at) VALUES (?, ?, 'queued', ?, ?, ?, ?, ?)").run(`job-${id}`, id, key, mime, size, t, t);
  }
  {
    const id = "v-poster", key = "uploads/v-poster.mp4", t = at();
    put(key, path.join(corpus, "garbage.bin"), "video/mp4");
    addFile(id, key, "video/mp4", 5000, t);
    db.prepare("INSERT INTO image_jobs (job_id, file_id, status, raw_s3_key, raw_content_type, raw_bytes, created_at, updated_at) VALUES (?, ?, 'queued', ?, ?, ?, ?, ?)").run("job-v-poster", id, key, "video/mp4", 5000, t, t);
  }
  for (const f of ["photo.jpg", "alpha.png", "anim.gif", "input.avif", "garbage.bin"]) {
    const id = `c-${f.replace(/\W/g, "_")}`, key = `uploads/${id}`;
    put(key, path.join(corpus, f), MIME[f.split(".").pop()]);
    addFile(id, key, f.endsWith(".bin") ? "image/png" : MIME[f.split(".").pop()], 1, new Date(Date.UTC(2030, 0, 1) + n++ * 1000).toISOString());
  }
  for (const f of ["input.avif", "test.png"]) {
    const id = `a-${f.replace(/\W/g, "_")}`, key = `avatars/${id}.avif`;
    put(key, path.join(corpus, f), "image/avif");
    db.prepare("INSERT INTO files (file_id, s3_key, mime, size, thumbnail_key, thumbnail_px, dominant_color, created_at) VALUES (?, ?, 'image/avif', 1, ?, 128, '#000000', ?)").run(id, key, `thumbnails/${id}.avif`, at());
  }
  console.log(`${files.length} files, ${n} rows`);
}

function wait(dbPath) {
  const db = new DatabaseSync(dbPath, { readOnly: true });
  const until = Date.now() + 900000;
  const t = setInterval(() => {
    const { n } = db.prepare("SELECT COUNT(*) AS n FROM image_jobs WHERE status IN ('queued','processing')").get();
    if (n === 0 || Date.now() > until) { clearInterval(t); console.log(`left: ${n}`); }
  }, 500);
}

const rows = (dir, sql) => new DatabaseSync(path.join(dir, "gryt.db"), { readOnly: true }).prepare(sql).all();
const byId = (list, k) => Object.fromEntries(list.map((r) => [r[k], r]));

let a, b;

async function decode(file) {
  const img = require("sharp")(file, { animated: true, limitInputPixels: false });
  const meta = await img.metadata();
  const { data, info } = await img.ensureAlpha().raw().toBuffer({ resolveWithObject: true });
  // Premultiplied, so a fully transparent pixel's leftover colour doesn't count.
  for (let i = 0; i < data.length; i += 4) for (let c = 0; c < 3; c++) data[i + c] = Math.round(data[i + c] * data[i + 3] / 255);
  return { meta, data, info };
}
function psnr(x, y) {
  if (x.length !== y.length) return null;
  let se = 0;
  for (let i = 0; i < x.length; i++) { const d = x[i] - y[i]; se += d * d; }
  const mse = se / x.length;
  return mse === 0 ? Infinity : 10 * Math.log10((255 * 255) / mse);
}
function delays(buf) {
  const out = [];
  for (let i = 12; i + 8 <= buf.length;) {
    const id = buf.toString("latin1", i, i + 4), len = buf.readUInt32LE(i + 4);
    if (id === "ANMF") out.push(buf.readUIntLE(i + 8 + 12, 3));
    i += 8 + len + (len & 1);
  }
  return out;
}
async function compareFile(ka, kb) {
  const pa = path.join(a, "gryt", ka), pb = path.join(b, "gryt", kb);
  if (!fs.existsSync(pa) || !fs.existsSync(pb)) return { missing: [fs.existsSync(pa), fs.existsSync(pb)] };
  const [da, db] = await Promise.all([decode(pa), decode(pb)]);
  const sa = fs.statSync(pa).size, sb = fs.statSync(pb).size;
  const ma = JSON.parse(fs.readFileSync(pa + ".meta")).contentType, mb = JSON.parse(fs.readFileSync(pb + ".meta")).contentType;
  const r = {
    format: [da.meta.format, db.meta.format], dims: [`${da.info.width}x${da.info.height}`, `${db.info.width}x${db.info.height}`],
    pages: [da.meta.pages ?? 1, db.meta.pages ?? 1], alpha: [da.meta.hasAlpha, db.meta.hasAlpha], meta: [ma, mb],
    sizeRatio: +(sb / sa).toFixed(2), psnr: psnr(da.data, db.data),
    tags: [["exif", "icc", "xmp", "orientation"].filter((t) => da.meta[t]).join(","), ["exif", "icc", "xmp", "orientation"].filter((t) => db.meta[t]).join(",")],
  };
  if ((da.meta.pages ?? 1) > 1) r.delays = [delays(fs.readFileSync(pa)).join(","), delays(fs.readFileSync(pb)).join(",")];
  return r;
}

async function diff(nodeDir, rustDir) {
  [a, b] = [nodeDir, rustDir];
  const ja = byId(rows(a, "SELECT * FROM image_jobs"), "job_id"), jb = byId(rows(b, "SELECT * FROM image_jobs"), "job_id");
  const fa = byId(rows(a, "SELECT * FROM files"), "file_id"), fb = byId(rows(b, "SELECT * FROM files"), "file_id");
  const stats = { jobs: 0, statusSame: 0, errorSame: 0, rowSame: 0, colourSame: 0, colours: 0, files: 0, formatSame: 0, dimsSame: 0, psnr: [], ratio: [], thumbPsnr: [], tagsSame: 0 };
  const lines = [];
  for (const id of Object.keys(fa).sort()) {
    const x = fa[id], y = fb[id], job = `job-${id}`;
    const line = { id };
    if (ja[job]) {
      stats.jobs++;
      line.status = [ja[job].status, jb[job]?.status];
      if (line.status[0] === line.status[1]) stats.statusSame++;
      line.error = [ja[job].error_message, jb[job]?.error_message];
      if (line.error[0] === line.error[1]) stats.errorSame++;
    }
    const cols = ["s3_key", "mime", "width", "height", "thumbnail_key", "thumbnail_px"];
    line.rowDiff = cols.filter((c) => x[c] !== y?.[c]).map((c) => `${c}: ${x[c]} | ${y?.[c]}`);
    if (line.rowDiff.length === 0) stats.rowSame++;
    if (x.dominant_color || y.dominant_color) { stats.colours++; line.colour = [x.dominant_color, y.dominant_color]; if (x.dominant_color === y.dominant_color) stats.colourSame++; }
    if (x.s3_key === y.s3_key && !x.s3_key.startsWith("quarantine/") && (x.s3_key !== `uploads/${id}` || id.startsWith("c-")) && ja[job]?.status === "done" && x.mime?.startsWith("image/") && (id.startsWith("q-") || x.s3_key.endsWith(".avif") && id.startsWith("l-"))) {
      const r = await compareFile(x.s3_key, y.s3_key).catch((e) => ({ err: e.message }));
      line.body = r; stats.files++;
      if (r.format && r.format[0] === r.format[1]) stats.formatSame++;
      if (r.dims && r.dims[0] === r.dims[1]) stats.dimsSame++;
      if (r.tags && r.tags[0] === r.tags[1]) stats.tagsSame++;
      if (r.psnr != null) stats.psnr.push([r.psnr, id]);
      if (r.sizeRatio) stats.ratio.push([r.sizeRatio, id]);
    }
    if (x.thumbnail_key && x.thumbnail_key === y?.thumbnail_key) {
      const r = await compareFile(x.thumbnail_key, y.thumbnail_key).catch((e) => ({ err: e.message }));
      line.thumb = r;
      if (r.psnr != null) stats.thumbPsnr.push([r.psnr, id]);
    }
    lines.push(line);
  }
  for (const l of lines) {
    console.log(JSON.stringify(l));
    const p = [];
    if (l.status && l.status[0] !== l.status[1]) p.push("status " + l.status);
    if (l.error && l.error[0] !== l.error[1]) p.push("error " + JSON.stringify(l.error));
    if (l.rowDiff.length) p.push("row " + l.rowDiff.join("; "));
    if (l.colour && l.colour[0] !== l.colour[1]) p.push("colour " + l.colour);
    for (const k of ["body", "thumb"]) {
      const f = l[k];
      if (!f) continue;
      for (const c of ["format", "dims", "pages", "alpha", "tags", "delays"]) if (f[c] && f[c][0] !== f[c][1]) p.push(`${k} ${c} ${f[c]}`);
      if (f.sizeRatio > 1.4 || f.sizeRatio < 0.6) p.push(`${k} size x${f.sizeRatio}`);
      if (f.psnr != null && f.psnr < 30) p.push(`${k} psnr ${f.psnr.toFixed(1)}`);
    }
    if (p.length) console.log(`DIFF ${l.id}: ${p.join(" | ")}`);
  }
  const sum = (xs) => { const v = xs.map((x) => x[0]).filter(Number.isFinite).sort((p, q) => p - q); return v.length ? { n: xs.length, min: +v[0].toFixed(2), median: +v[Math.floor(v.length / 2)].toFixed(2), max: +v[v.length - 1].toFixed(2), worst: xs.sort((p, q) => p[0] - q[0]).slice(0, 3).map((x) => `${x[1]}=${(+x[0]).toFixed(2)}`) } : null; };
  console.log("SUMMARY", JSON.stringify({ ...stats, psnr: sum(stats.psnr), thumbPsnr: sum(stats.thumbPsnr), ratio: sum(stats.ratio) }, null, 1));
}

const steps = { setup, wait, diff };
if (!steps[step]) throw new Error("usage: parity.cjs setup|wait|diff ...");
Promise.resolve(steps[step](...args)).catch((e) => { console.error(e); process.exit(1); });
