// The sharp-made and hostile half of the corpus, next to the ffmpeg-made files run.sh writes into argv[2].
const sharp = require("sharp");
const fs = require("fs");
const path = require("path");
const zlib = require("zlib");
const dir = process.argv[2];
const w = (n, b) => fs.writeFileSync(path.join(dir, n), b);
const r = (n) => fs.readFileSync(path.join(dir, n));

function crc32(buf) { let c, crc = 0xffffffff; for (let n = 0; n < buf.length; n++) { c = (crc ^ buf[n]) & 0xff; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; crc = (crc >>> 8) ^ c; } return (crc ^ 0xffffffff) >>> 0; }
function chunk(type, data) { const len = Buffer.alloc(4); len.writeUInt32BE(data.length); const td = Buffer.concat([Buffer.from(type), data]); const crc = Buffer.alloc(4); crc.writeUInt32BE(crc32(td)); return Buffer.concat([len, td, crc]); }
function bombPng(wd, ht) {
  const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(wd, 0); ihdr.writeUInt32BE(ht, 4); ihdr[8] = 8; ihdr[9] = 2;
  // Rows of zeros compress to almost nothing: a few KB that claims wd*ht pixels.
  const row = Buffer.alloc(1 + wd * 3); const z = zlib.deflateSync(Buffer.concat(Array(64).fill(row)), { level: 9 });
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk("IHDR", ihdr), chunk("IDAT", z), chunk("IEND", Buffer.alloc(0))]);
}

(async () => {
  const photo = r("photo.jpg");
  w("orient6.jpg", await sharp(photo).resize(1200).withMetadata({ orientation: 6 }).jpeg().toBuffer());
  w("orient3.png", await sharp(r("test.png")).withMetadata({ orientation: 3 }).png().toBuffer());
  w("cmyk.jpg", await sharp(photo).resize(1200).toColourspace("cmyk").jpeg().toBuffer());
  w("p3.jpg", await sharp(photo).resize(1200).withIccProfile("p3").jpeg().toBuffer());
  w("png16.png", await sharp(r("test.png")).toColourspace("rgb16").png().toBuffer());
  const alpha = await sharp(r("test.png")).ensureAlpha().composite([{ input: Buffer.from('<svg width="1280" height="720"><circle cx="640" cy="360" r="300" fill="black"/></svg>'), blend: "dest-out" }]).png().toBuffer();
  w("alpha.png", alpha);
  w("palette.png", await sharp(r("test.png")).png({ palette: true, colours: 32 }).toBuffer());
  w("static.webp", await sharp(photo).resize(1600).webp({ quality: 80 }).toBuffer());
  w("lossless-alpha.webp", await sharp(alpha).webp({ lossless: true }).toBuffer());
  w("input.avif", await sharp(photo).resize(1600).avif({ quality: 50 }).toBuffer());
  w("anim.webp", await sharp(r("anim.gif"), { animated: true }).webp({ quality: 70 }).toBuffer());
  const huge = await sharp({ create: { width: 12000, height: 9000, channels: 3, background: "#336699" } }).png({ compressionLevel: 9 }).toBuffer();
  w("huge-108mp.png", huge);
  w("bomb-40000.png", bombPng(40000, 40000));
  w("cut.jpg", photo.subarray(0, Math.floor(photo.length / 2)));
  const png = r("test.png");
  w("cut.png", png.subarray(0, Math.floor(png.length * 0.6)));
  const gif = r("anim.gif");
  w("cut.gif", gif.subarray(0, Math.floor(gif.length * 0.5)));
  w("png-as-jpg.jpg", png);
  w("garbage.bin", require("crypto").randomBytes(5000));
  w("image.svg", Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect width="64" height="64" fill="red"/></svg>'));
  w("tiny-1x1.png", await sharp({ create: { width: 1, height: 1, channels: 4, background: { r: 10, g: 200, b: 30, alpha: 0.5 } } }).png().toBuffer());
  w("tall.jpg", await sharp(photo).resize(300, 3000, { fit: "fill" }).jpeg().toBuffer());
})().catch((e) => { console.error(e); process.exit(1); });
