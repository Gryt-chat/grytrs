#!/usr/bin/env node
// Writes the Phosphor icons Gryt uses into crates/gryt-desktop/assets/icons as
// plain SVGs, taken from @phosphor-icons/react's own defs rather than
// redrawn. Run it when a component starts using an icon that is not here yet:
//
//   node scripts/icons.mjs
//
// Phosphor is MIT. The defs keep one path set per weight; Gryt names the
// weight in the component (PiGearFill, PiUsersBold), so the name carries it.
//
// The fill is a flat colour rather than currentColor: GPUI renders an SVG
// into an alpha mask and tints it with the element's text colour, and resvg
// drops a path whose fill it cannot resolve. currentColor gives a file that
// parses, renders nothing, and reports no error.

import fs from "node:fs";
import path from "node:path";

const DEFS = process.env.PHOSPHOR_DEFS
  ?? "../gryt/packages/client/node_modules/@phosphor-icons/react/dist/defs";
const OUT = path.join(import.meta.dirname, "..", "crates", "gryt-desktop", "assets", "icons");

/** The icons the ported components name, as `Icon:weight`. */
const WANTED = [
  "Bell:fill",
  "Checks:bold",
  "ChatsTeardrop:fill",
  "CornersOut:fill",
  "Heart:fill",
  "Phone:fill",
  "ArrowRight:bold",
  "Shuffle:bold",
  "Eyes:fill",
  "Eyeglasses:fill",
  "BaseballCap:fill",
  "Hoodie:fill",
  "DownloadSimple:bold",
  "Trash:fill",
  "Eyedropper:bold",
  "SquaresFour:fill",
  "PhoneCall:fill",
  "PhoneX:fill",
  "CornersIn:fill",
  "ChatTeardropText:fill",
  "ChatTeardropDots:fill",
  "SpeakerHigh:fill",
  "SpeakerLow:fill",
  "SpeakerX:fill",
  "FilmStrip:regular",
  "ArrowCounterClockwise:bold",
  "LockSimple:fill",
  "Robot:fill",
  "CaretDown:fill",
  "CaretRight:fill",
  "Plus:regular",
  "Microphone:fill",
  "MicrophoneSlash:fill",
  "Headphones:fill",
  "MagnifyingGlass:bold",
  "PushPin:fill",
  "Gear:fill",
  "House:fill",
  "CreditCard:fill",
  "GearSix:fill",
  "Users:bold",
  "UserPlus:fill",
  "ArrowBendUpLeft:bold",
  "SmileyWink:bold",
  "DotsThree:bold",
  "PencilSimple:bold",
  "TrashSimple:bold",
  "Broadcast:fill",
  "DoorOpen:bold",
  "SignIn:bold",
  "Hash:bold",
  "Paperclip:bold",
  "X:bold",
  "ArrowDown:bold",
  "Prohibit:fill",
  "ShieldCheck:fill",
  "Folder:fill",
  "ArrowUp:bold",

  "SmileyWink:fill",
  "TextB:bold",
  "TextItalic:bold",
  "TextStrikethrough:bold",
  "TextHOne:bold",
  "TextHTwo:bold",
  "TextHThree:bold",
  "ListBullets:bold",
  "ListNumbers:bold",
  "Quotes:bold",
  "Code:regular",
  "ShieldWarning:fill",
  "Info:fill",
  "ShieldSlash:fill",
  "ArrowsClockwise:fill",
  "Clock:fill",
  "ClockClockwise:fill",
  "WarningCircle:fill",
  "WifiSlash:fill",
  "Plugs:fill",
  "Pulse:bold",
  "Warning:fill",
  "XCircle:fill",
  "MinusCircle:fill",
  "Copy:fill",
  "DotsSixVertical:fill",
  "CheckCircle:fill",
  "LinkSimple:bold",
  "ArrowSquareOut:fill",
  "ArrowBendUpLeft:fill",
  "PushPinSlash:fill",
  "PencilSimple:fill",
  "TrashSimple:fill",
  "Flag:fill",
  "Image:fill",
  "FilePlus:fill",
  "ChartBar:fill",
  "CaretUp:fill",
  "SpeakerSlash:fill",
  "PhoneDisconnect:fill",
  "SignOut:fill",
  "At:bold",
  "CopySimple:bold",
  "Smiley:bold",
  "HandWaving:bold",
  "PawPrint:bold",
  "ForkKnife:bold",
  "AirplaneTilt:bold",
  "SoccerBall:bold",
  "Lightbulb:bold",
  "Heart:bold",
  "Flag:bold",
  "Sparkle:bold",
  "Play:fill",
  "Stop:fill",
  "Flask:fill",
  "UploadSimple:fill",
  "Prohibit:bold",
  "CaretLeft:bold",
  "DotsThreeVertical:bold",
  "ArrowsOutSimple:bold",
  "ArrowsInSimple:bold",
  "Minus:bold",
  "FileAudio:fill",
  "FileVideo:fill",
  "FileText:fill",
  "FileZip:fill",
  "File:fill",
  "Code:bold",
  "DownloadSimple:fill",
  "CloudArrowDown:fill",
  "CaretLeft:bold",
  "CaretRight:bold",
  "Check:bold",
  "Archive:fill",
  "EyeSlash:fill",
  "Lock:fill",
  "Plus:bold",
  "Copy:bold",
  "Info:bold",
  "CircleNotch:bold",
  "Boot:fill",
  "Bug:fill",
  "X:regular",
  "Signpost:regular",
  "BellSimple:fill",
  "DeviceMobile:fill",
  "DotsThreeCircle:fill",
  "HouseLine:fill",
  "Envelope:fill",
  "SignIn:fill",
  "ArrowsClockwise:bold",
  "User:fill",
  "Devices:fill",
  "Palette:fill",
  "FadersHorizontal:fill",
  "SlidersHorizontal:fill",
  "PuzzlePiece:fill",
  "Gift:fill",
  "MagnifyingGlass:fill",
  "CopySimple:regular",
  "Minus:regular",
  "Square:regular",
  "CaretDown:regular",
  "ArrowCounterClockwise:regular",
  "Link:regular",
  "ArrowsClockwise:regular",
  "Warning:regular",
  "PencilSimple:regular",
  "Pause:fill",
  "UploadSimple:regular",
  "ArrowCircleUp:fill",
  "Check:regular",
  "WarningCircle:regular",
  "TrashSimple:bold",
  "Camera:fill",
  "Link:fill",
  "HandWaving:fill",
  "Sparkle:fill",
  "Cloud:fill",
  "ArrowSquareOut:bold",
  "UsersThree:fill",
  "ListChecks:fill",
  "WebhooksLogo:fill",
  "ArrowsLeftRight:fill",
  "HardDrives:fill",
];

const kebab = (name) =>
  name.replace(/([a-z0-9])([A-Z])/g, "$1-$2").toLowerCase();

/** Everything inside the `["<weight>", ...]` entry of the defs map. */
function weightBlock(source, weight) {
  const start = source.indexOf(`"${weight}",`);
  if (start < 0) return null;
  // The entry ends at the next `[\n    "` of the following weight, or at the
  // map's close. Depth counting would be exact; the next weight key is enough,
  // because the weights are written in one flat list.
  const after = source.slice(start);
  const next = after.slice(1).search(/\n\s{2}\]/);
  return next < 0 ? after : after.slice(0, next + 1);
}

function paths(block) {
  const out = [];
  // `d: "…"` and `d="…"` both appear depending on how the element was emitted.
  for (const m of block.matchAll(/\bd:\s*"([^"]+)"/g)) out.push({ d: m[1] });
  let i = 0;
  for (const m of block.matchAll(/opacity:\s*"([\d.]+)"/g)) {
    // Duotone only; the fill and bold weights carry none.
    if (out[i]) out[i].opacity = m[1];
    i += 1;
  }
  return out;
}

fs.mkdirSync(OUT, { recursive: true });
let written = 0;
const missing = [];

for (const entry of WANTED) {
  const [name, weight] = entry.split(":");
  const file = path.join(DEFS, `${name}.es.js`);
  if (!fs.existsSync(file)) {
    missing.push(`${name} (no def)`);
    continue;
  }
  const block = weightBlock(fs.readFileSync(file, "utf8"), weight);
  if (!block) {
    missing.push(`${name}:${weight} (no weight)`);
    continue;
  }
  const ps = paths(block);
  if (ps.length === 0) {
    missing.push(`${name}:${weight} (no path)`);
    continue;
  }
  const body = ps.map((p) => `  <path d="${p.d}"/>`).join("\n");
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" fill="#000">\n${body}\n</svg>\n`;
  const out = path.join(OUT, `${kebab(name)}-${weight}.svg`);
  fs.writeFileSync(out, svg);
  written += 1;
}

console.log(`wrote ${written} icons to ${OUT}`);
if (missing.length) console.error(`missing: ${missing.join(", ")}`);

// The Rust side, so the table and the constants cannot drift from the files on
// disk. Everything between the markers in icons.rs is this script's; the rest
// of the module, the fonts included, is hand-written.
const RS = path.join(import.meta.dirname, "..", "crates", "gryt-desktop", "src", "icons.rs");
const files = fs.readdirSync(OUT).filter((f) => f.endsWith(".svg")).sort();
const CONST = (f) => f.replace(/\.svg$/, "").replace(/-/g, "_").toUpperCase();

const block = [
  "// GENERATED BEGIN",
  "/// Every icon, by the path `svg()` asks for.",
  "pub const ICONS: &[(&str, &[u8])] = &[",
  ...files.map((f) => `    ("icons/${f}", include_bytes!("../assets/icons/${f}")),`),
  "];",
  "",
  ...files.map((f) => `pub const ${CONST(f)}: &str = "icons/${f}";`),
  "",
  "",
].join("\n");

const src = fs.readFileSync(RS, "utf8");
const begin = src.indexOf("// GENERATED BEGIN");
const end = src.indexOf("// GENERATED END");
if (begin === -1 || end === -1) {
  console.error("icons.rs has no GENERATED markers; not touching it");
  process.exit(1);
}
fs.writeFileSync(RS, src.slice(0, begin) + block + src.slice(end));
console.log(`wrote ${files.length} constants into ${RS}`);
