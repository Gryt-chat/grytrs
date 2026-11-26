// setup <corpus> <data dir> <chat mode>: a DATA_DIR with a poster, banner, avatar and chat job for
// every file. wait <db>: returns once no job is left. diff <node dir> <rust dir>.
const { DatabaseSync } = require("node:sqlite");
const { execFileSync } = require("child_process");
const fs = require("fs");
const path = require("path");
const [step, ...args] = process.argv.slice(2);

function setup(corpus, dataDir, mode) {
  fs.rmSync(dataDir, { recursive: true, force: true });
  fs.mkdirSync(path.join(dataDir, "gryt"), { recursive: true });
  const db = new DatabaseSync(path.join(dataDir, "gryt.db"));
  db.exec("PRAGMA journal_mode = WAL");
  db.exec(`CREATE TABLE server_config (id TEXT PRIMARY KEY DEFAULT 'config', upload_max_bytes INTEGER, avatar_thumb_px INTEGER, chat_video_mode TEXT NOT NULL DEFAULT 'original');
  CREATE TABLE files (file_id TEXT PRIMARY KEY, s3_key TEXT NOT NULL, mime TEXT, size INTEGER, width INTEGER, height INTEGER, thumbnail_key TEXT, thumbnail_px INTEGER, original_name TEXT, dominant_color TEXT, created_at TEXT NOT NULL, deleted_at TEXT, uploaded_by_server_user_id TEXT);
  CREATE TABLE image_jobs (job_id TEXT PRIMARY KEY, file_id TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'queued', raw_s3_key TEXT NOT NULL, raw_content_type TEXT NOT NULL, raw_bytes INTEGER NOT NULL DEFAULT 0, error_message TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);`);
  db.prepare("INSERT INTO server_config (id, upload_max_bytes, avatar_thumb_px, chat_video_mode) VALUES ('config', 20971520, 192, ?)").run(mode);
  let n = 0;
  for (const f of fs.readdirSync(corpus).filter((f) => !f.startsWith(".")).sort()) {
    const src = path.join(corpus, f);
    const size = fs.statSync(src).size;
    const base = f.replace(/\W/g, "_");
    for (const [use, key] of [["poster", `uploads/v-${base}.mp4`], ["banner", `quarantine/banners/b-${base}`], ["avatar", `quarantine/avatars/a-${base}`], ["upload", `quarantine/uploads/u-${base}`]]) {
      const id = `${use}-${base}`, t = new Date(Date.UTC(2020, 0, 1) + n++ * 1000).toISOString();
      const p = path.join(dataDir, "gryt", key);
      fs.mkdirSync(path.dirname(p), { recursive: true });
      fs.copyFileSync(src, p);
      fs.writeFileSync(p + ".meta", JSON.stringify({ contentType: "video/mp4" }));
      db.prepare("INSERT INTO files (file_id, s3_key, mime, size, created_at) VALUES (?, ?, 'video/mp4', ?, ?)").run(id, key, size, t);
      db.prepare("INSERT INTO image_jobs (job_id, file_id, status, raw_s3_key, raw_content_type, raw_bytes, created_at, updated_at) VALUES (?, ?, 'queued', ?, 'video/mp4', ?, ?, ?)").run(`job-${id}`, id, key, size, t, t);
    }
  }
  console.log(`${n} jobs, chat mode ${mode}`);
}

function wait(dbPath) {
  const db = new DatabaseSync(dbPath, { readOnly: true });
  const until = Date.now() + 1800000;
  const t = setInterval(() => {
    const { n } = db.prepare("SELECT COUNT(*) AS n FROM image_jobs WHERE status IN ('queued','processing')").get();
    if (n === 0 || Date.now() > until) { clearInterval(t); console.log(`left: ${n}`); }
  }, 500);
}

const rows = (dir, sql) => new DatabaseSync(path.join(dir, "gryt.db"), { readOnly: true }).prepare(sql).all();
const byId = (list, k) => Object.fromEntries(list.map((r) => [r[k], r]));

function probe(file) {
  const j = JSON.parse(execFileSync("ffprobe", ["-v", "error", "-count_packets", "-show_format", "-show_streams", "-of", "json", file], { maxBuffer: 1 << 26 }).toString());
  const streams = j.streams.map((s) => [s.codec_type, s.codec_name, s.width && `${s.width}x${s.height}`, s.pix_fmt, s.avg_frame_rate, s.channels && `${s.channels}ch`, s.sample_rate].filter(Boolean).join(":"));
  return { format: j.format.format_name, streams, duration: +(+j.format.duration).toFixed(1), packets: j.streams.map((s) => s.nb_read_packets).join(",") };
}

async function poster(file) {
  const sharp = require("sharp");
  const { data, info } = await sharp(file).raw().toBuffer({ resolveWithObject: true });
  const meta = await sharp(file).metadata();
  return { data, dims: `${info.width}x${info.height}`, format: meta.format, subsampling: meta.chromaSubsampling };
}
function psnr(x, y) {
  if (x.length !== y.length) return null;
  let se = 0;
  for (let i = 0; i < x.length; i++) { const d = x[i] - y[i]; se += d * d; }
  return se === 0 ? Infinity : 10 * Math.log10((255 * 255) / (se / x.length));
}

async function diff(a, b) {
  const ja = byId(rows(a, "SELECT * FROM image_jobs"), "job_id"), jb = byId(rows(b, "SELECT * FROM image_jobs"), "job_id");
  const fa = byId(rows(a, "SELECT * FROM files"), "file_id"), fb = byId(rows(b, "SELECT * FROM files"), "file_id");
  const st = { jobs: 0, statusSame: 0, errorSame: 0, rowSame: 0, videos: 0, probeSame: 0, bytesSame: 0, posters: 0, posterDimsSame: 0, psnr: [], sizeRatio: [] };
  const lines = [];
  for (const id of Object.keys(fa).sort()) {
    const x = fa[id], y = fb[id], job = `job-${id}`;
    const line = { id, status: [ja[job].status, jb[job]?.status], error: [ja[job].error_message, jb[job]?.error_message] };
    st.jobs++;
    if (line.status[0] === line.status[1]) st.statusSame++;
    if (line.error[0] === line.error[1]) st.errorSame++;
    const cols = ["s3_key", "mime", "width", "height", "thumbnail_key", "thumbnail_px", "dominant_color"];
    line.rowDiff = cols.filter((c) => x[c] !== y?.[c]).map((c) => `${c}: ${x[c]} | ${y?.[c]}`);
    if (line.rowDiff.length === 0) st.rowSame++;
    line.size = [x.size, y?.size];
    const pa = (k) => path.join(a, "gryt", k), pb = (k) => path.join(b, "gryt", k);
    if (x.s3_key.endsWith(".mp4") && !x.s3_key.startsWith("uploads/v-") && x.s3_key === y?.s3_key && fs.existsSync(pa(x.s3_key)) && fs.existsSync(pb(y.s3_key))) {
      st.videos++;
      const [p, q] = [probe(pa(x.s3_key)), probe(pb(y.s3_key))];
      line.video = { ts: p, rs: q, same: JSON.stringify(p) === JSON.stringify(q), bytesSame: fs.readFileSync(pa(x.s3_key)).equals(fs.readFileSync(pb(y.s3_key))) };
      if (line.video.same) st.probeSame++;
      if (line.video.bytesSame) st.bytesSame++;
      st.sizeRatio.push(+(fs.statSync(pb(y.s3_key)).size / fs.statSync(pa(x.s3_key)).size).toFixed(3));
    }
    if (x.thumbnail_key && x.thumbnail_key === y?.thumbnail_key && fs.existsSync(pa(x.thumbnail_key)) && fs.existsSync(pb(y.thumbnail_key))) {
      st.posters++;
      const [p, q] = [await poster(pa(x.thumbnail_key)), await poster(pb(y.thumbnail_key))];
      line.poster = { dims: [p.dims, q.dims], format: [p.format, q.format], subsampling: [p.subsampling, q.subsampling], psnr: psnr(p.data, q.data), sizes: [fs.statSync(pa(x.thumbnail_key)).size, fs.statSync(pb(y.thumbnail_key)).size] };
      if (p.dims === q.dims) st.posterDimsSame++;
      if (line.poster.psnr != null) st.psnr.push(line.poster.psnr);
    } else if (!!x.thumbnail_key !== !!y?.thumbnail_key) line.rowDiff.push("thumbnail presence");
    lines.push(line);
  }
  for (const l of lines) {
    console.log(JSON.stringify(l));
    const p = [];
    if (l.status[0] !== l.status[1]) p.push("status " + l.status);
    if (l.error[0] !== l.error[1]) p.push("error " + JSON.stringify(l.error));
    if (l.rowDiff.length) p.push("row " + l.rowDiff.join("; "));
    if (l.video && !l.video.same) p.push("video " + JSON.stringify([l.video.ts, l.video.rs]));
    if (l.poster) {
      if (l.poster.dims[0] !== l.poster.dims[1]) p.push("poster dims " + l.poster.dims);
      if (l.poster.psnr != null && l.poster.psnr < 30) p.push("poster psnr " + l.poster.psnr.toFixed(1));
    }
    if (p.length) console.log(`DIFF ${l.id}: ${p.join(" | ")}`);
  }
  const v = st.psnr.filter(Number.isFinite).sort((p, q) => p - q);
  console.log("SUMMARY", JSON.stringify({ ...st, psnr: v.length ? { n: v.length, min: +v[0].toFixed(1), median: +v[v.length >> 1].toFixed(1) } : null, identicalPosters: st.psnr.filter((p) => p === Infinity).length, sizeRatio: st.sizeRatio.length ? [Math.min(...st.sizeRatio), Math.max(...st.sizeRatio)] : null }));
}

const steps = { setup, wait, diff };
if (!steps[step]) throw new Error("usage: parity.cjs setup|wait|diff ...");
Promise.resolve(steps[step](...args)).catch((e) => { console.error(e); process.exit(1); });
