#!/usr/bin/env node
// Collects the text the apps show and keeps the language files in step. See docs/TRANSLATING.md and docs/LANG-GUIDE.md.
//
//   node scripts/lang.mjs                        write the template and bring every language up to date with it
//   node scripts/lang.mjs --check                what CI runs: fails when the template is stale or a line is broken
//   node scripts/lang.mjs missing [nb]           what each language lacks
//   node scripts/lang.mjs unwrapped [path]       text not translated yet, per file, or line by line under a path

import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const root = join(import.meta.dirname, "..");
const folder = join(root, "crates/gryt-core/lang");
const template = join(folder, "gryt.pot");
const read = (f) => readFileSync(f, "utf8").replaceAll("\r\n", "\n");

const APPS = [
  ["crates/gryt-core/src", "Everywhere"],
  ["crates/gryt-session/src", "Everywhere"],
  ["crates/gryt-desktop/src", "Desktop"],
  ["crates/gryt-ffi/src", "Phones"],
  ["apple/App/Gryt", "iPhone"],
  ["apple/App/Share", "iPhone"],
  ["apple/App/Notify", "iPhone"],
  ["apple/App/Broadcast", "iPhone"],
  ["apple/Sources", "iPhone"],
  ["android/app/src/main/kotlin", "Android"],
  ["android/core/src/main/kotlin", "Android"],
];
const files = execFileSync("git", ["-C", root, "ls-files", "-co", "--exclude-standard", ...APPS.map((a) => a[0])], { encoding: "utf8" })
  .split("\n")
  .filter((f) => /\.(rs|swift|kt)$/.test(f) && !/\/bin\/|\/tests?\//.test(f))
  .sort();

// ── Reading code ──────────────────────────────────────────────────────────

const ident = /[A-Za-z0-9_]/;

// Every string in a file, with what it's an argument of. Comments, attributes and tests are left out.
function strings(src, lang) {
  const found = [];
  const calls = [];
  const line = lineCounter(src);
  let i = 0;

  const callee = (at) => /([A-Za-z_][A-Za-z0-9_]*!?)\s*$/.exec(src.slice(Math.max(0, at - 60), at))?.[1] ?? "";

  function add(at) {
    const call = calls.at(-1);
    const entry = { at, line: line(at), value: "", holes: 0, calls: calls.map((c) => c.name), call, first: call?.texts === 0 };
    if (call) call.texts++;
    found.push(entry);
    return entry;
  }

  function escaped() {
    const next = src[i + 1];
    const long = /^\\u(?:\{([0-9a-fA-F_]+)\}|([0-9a-fA-F]{4}))|^\\x([0-9a-fA-F]{2})/.exec(src.slice(i, i + 14));
    if (long) {
      i += long[0].length;
      return String.fromCodePoint(parseInt((long[1] ?? long[2] ?? long[3]).replaceAll("_", ""), 16));
    }
    i += 2;
    if (next === "\n") {
      while (/\s/.test(src[i])) i++;
      return "";
    }
    return { n: "\n", t: "\t", r: "\r", 0: "\0" }[next] ?? next;
  }

  function string(quote, hashes) {
    const at = i - quote.length - hashes.length;
    const entry = add(at);
    const raw = hashes.length > 0;
    const end = quote + hashes;
    while (i < src.length && !src.startsWith(end, i)) {
      const hole = lang === "swift" ? (src.startsWith(`\\${hashes}(`, i) ? ")" : "") : lang === "kt" && src.startsWith("${", i) ? "}" : "";
      if (hole) {
        i += hole === ")" ? 2 + hashes.length : 2;
        entry.holes++;
        entry.value += "{}";
        code(hole);
        i++;
      } else if (lang === "kt" && src[i] === "$" && /[A-Za-z_]/.test(src[i + 1])) {
        i++;
        while (ident.test(src[i])) i++;
        entry.holes++;
        entry.value += "{}";
      } else if (src[i] === "\\" && !raw && quote.length === 1) entry.value += escaped();
      else entry.value += src[i++];
    }
    i += end.length;
    entry.end = i;
  }

  function code(until) {
    const depth = calls.length;
    while (i < src.length) {
      const c = src[i];
      if (until && c === until && calls.length === depth) return;
      if (src.startsWith("//", i)) {
        while (i < src.length && src[i] !== "\n") i++;
      } else if (src.startsWith("/*", i)) {
        i = src.indexOf("*/", i) + 2 || src.length;
      } else if (lang === "rs" && c === "#" && (src[i + 1] === "[" || src.startsWith("![", i + 1))) {
        const test = /^#\[(?:cfg\((?:all\()?test\b|test\])/.test(src.slice(i, i + 20));
        i = matching(src, src.indexOf("[", i));
        if (test) {
          const body = src.indexOf("{", i);
          const semi = src.indexOf(";", i);
          i = semi >= 0 && semi < body ? semi : matching(src, body);
        }
      } else if (lang === "rs" && !ident.test(src[i - 1] ?? "") && /^(?:br|cr|r)#*"/.test(src.slice(i, i + 12))) {
        const hashes = /#*(?=")/.exec(src.slice(i))[0];
        i = src.indexOf('"', i) + 1;
        const end = src.indexOf(`"${hashes}`, i);
        Object.assign(add(i), { value: src.slice(i, end), end: end + 1 + hashes.length });
        i = end + 1 + hashes.length;
      } else if (lang === "swift" && c === "#" && /^#+"/.test(src.slice(i, i + 6))) {
        const hashes = /^#+/.exec(src.slice(i))[0];
        i += hashes.length + 1;
        string('"', hashes);
      } else if (lang !== "rs" && src.startsWith('"""', i)) {
        i += 3;
        string('"""', "");
      } else if (c === '"') {
        i++;
        string('"', "");
      } else if (c === "'" && lang !== "swift") {
        const char = /^'(?:\\(?:u\{[0-9a-fA-F_]+\}|u[0-9a-fA-F]{4}|x[0-9a-fA-F]{2}|.)|[^\\'\n]{1,2})'/.exec(src.slice(i, i + 14));
        i += char ? char[0].length : 1;
      } else {
        if ("([{".includes(c)) calls.push({ name: c === "(" ? callee(i) : c, at: i, texts: 0 });
        else if (")]}".includes(c) && calls.length > depth) calls.pop().end = i;
        i++;
      }
    }
  }
  code();
  return found.map((s) => ({ ...s, before: src.slice(Math.max(0, s.at - 40), s.at), after: src.slice(s.end, s.end + 40), args: s.call ? src.slice(s.end, s.call.end) : "" }));
}

function matching(src, at) {
  let depth = 0;
  for (let i = at; i < src.length; i++) {
    const c = src[i];
    if (c === '"') {
      const raw = /r(#*)$/.exec(src.slice(Math.max(0, i - 8), i));
      if (raw) i = src.indexOf(`"${raw[1]}`, i + 1) + raw[1].length;
      else for (i++; i < src.length && src[i] !== '"'; i++) if (src[i] === "\\") i++;
    } else if (c === "'") {
      const char = /^'(?:\\(?:u\{[0-9a-fA-F_]+\}|x[0-9a-fA-F]{2}|.)|[^\\'\n]{1,2})'/.exec(src.slice(i, i + 14));
      if (char) i += char[0].length - 1;
    } else if (src.startsWith("//", i)) i = src.indexOf("\n", i);
    else if ("([{".includes(c)) depth++;
    else if (")]}".includes(c) && --depth === 0) return i + 1;
  }
  return src.length;
}

function lineCounter(src) {
  const starts = [0];
  for (let i = src.indexOf("\n"); i >= 0; i = src.indexOf("\n", i + 1)) starts.push(i + 1);
  return (at) => {
    let [lo, hi] = [0, starts.length];
    while (hi - lo > 1) starts[(lo + hi) >> 1] <= at ? (lo = (lo + hi) >> 1) : (hi = (lo + hi) >> 1);
    return lo + 1;
  };
}

// ── Collecting ────────────────────────────────────────────────────────────

const WRAPS = new Set(["tr", "trc", "trf", "trf!", "spans!", "trn", "trn!", "msg", "msgc", "plural"]);
const gapsIn = (s) => [...new Set([...s.matchAll(/\{([a-z0-9_]+)\}/g)].map((m) => m[1]))].sort();
const problems = [];

function collect() {
  const entries = new Map();
  for (const file of files) {
    const all = strings(read(join(root, file)), file.split(".").pop());
    for (let i = 0; i < all.length; i++) {
      const s = all[i];
      const name = s.call?.name.replace("!", "");
      if (!s.first || !WRAPS.has(s.call.name)) continue;
      const where = `${file}:${s.line}`;
      const next = all.slice(i + 1).find((o) => o.call === s.call);
      const entry = { context: "", id: s.value, plural: null, files: new Set() };
      if (name === "trc" || name === "msgc") {
        if (!next) continue;
        Object.assign(entry, { context: s.value, id: next.value });
      }
      if (name === "trn" || name === "plural") {
        if (!next) problems.push(`${where}: a count needs both English forms written out`);
        entry.plural = next?.value ?? "";
      }
      if (s.holes || (next?.holes && (entry.plural !== null || entry.context))) problems.push(`${where}: put values in named gaps, as in trf("{name} left"), not in the string itself`);
      if (name === "trf" || name === "spans" || name === "trn") {
        const given = new Set([...s.args.matchAll(/[A-Za-z_][A-Za-z0-9_]*/g)].map((m) => m[0]));
        const lost = gapsIn(entry.id + (entry.plural ?? "")).filter((g) => !given.has(g) && !(name === "trn" && g === "count"));
        if (lost.length) problems.push(`${where}: nothing given for {${lost.join("}, {")}}`);
      }
      const key = `${entry.context}\u0004${entry.id}`;
      const known = entries.get(key) ?? entry;
      if (known.plural !== entry.plural) problems.push(`${where}: "${entry.id}" is used both with and without a count, give one of them a context`);
      known.files.add(file);
      entries.set(key, known);
    }
  }
  for (const [id, file] of serverSays()) {
    const key = `server\u0004${id}`;
    if (!entries.has(key)) entries.set(key, { context: "server", id, plural: null, files: new Set() });
    entries.get(key).files.add(file);
  }
  const byPlace = (e) => [...e.files][0];
  return [...entries.values()].sort((a, b) => (byPlace(a) < byPlace(b) ? -1 : byPlace(a) > byPlace(b) ? 1 : a.id < b.id ? -1 : a.id > b.id ? 1 : a.context < b.context ? -1 : 1));
}

// The server writes English and isn't told which language you use, so its sentences are matched in lang::server.
const SERVER = ["crates/gryt-server/src", "Server"];
const SAYS = /^(error|err|fail|fail_with|refuse|bad)$/;
const LINKED = /\[@\{\}\]\(mention:\{\w+\}\)/g;
const THEME = ["{who} changed the theme", "{who} changed the theme to {theme}", "{who} removed the theme"];

function serverSays() {
  const found = [];
  const files = execFileSync("git", ["-C", root, "ls-files", SERVER[0]], { encoding: "utf8" }).split("\n").filter((f) => f.endsWith(".rs") && !/\/(tests?|bin|cli|db|auth|host|config|management|oembed|link_preview|rest|picture|webhook\w*|discord\/(commands|avatar))(\/|\.rs)/.test(f)).sort();
  for (const file of files) {
    for (const s of strings(read(join(root, file)), "rs")) {
      const calls = s.calls.filter((c) => /^\w/.test(c));
      if (calls.some((c) => /^(e?print(ln)?!|panic!|expect|assert\w*!|matches!|prepare|execute\w*|query\w*|log|warn|info|raw)$/.test(c))) continue;
      const linked = s.value.replace(LINKED, "\u0000");
      const said = /"message":\s*(format!\()?$/.test(s.before) || calls.slice(-2).some((c) => SAYS.test(c)) || (/[.!]$/.test(s.value) && !/^SELECT|^INSERT/.test(s.value));
      if (linked === s.value ? !said || !/^[A-Z"][^\n]*\s\S/.test(s.value) : !/[a-z]{3}/.test(linked)) continue;
      const args = s.call?.name === "format!" ? s.args.split(",").slice(1) : [];
      const who = ["who", "whom"];
      const used = [];
      const id = linked
        .replace(/\u0000/g, () => (args.shift(), `{${who.shift()}}`))
        .replace(/\{(?!whom?\})(\w*)(?::[^{}]*)?\}/g, (_, name) => {
          const gap = gapName(name || args.shift() || "");
          used.push(gap);
          return `{${gap}${used.filter((g) => g === gap).length > 1 ? used.length : ""}}`;
        });
      if (!/^\{who\} \{\w+\}$/.test(id)) found.push([id, file]);
    }
  }
  return [...found, ...THEME.map((id) => [id, `${SERVER[0]}/dm.rs`])];
}

const gapName = (code) => {
  const word = /(\w+)(?:\([^()]*\))?\s*$/.exec(code)?.[1].toLowerCase() ?? "value";
  return /max|limit/.test(word) ? "max" : { iso: "date", u: "date", perm: "permission", e: "why", ceil: "seconds", refusal_text: "why", unwrap_or_default: "kind" }[word] ?? (/^\d/.test(word) ? "size" : word);
};

// ── Language files ────────────────────────────────────────────────────────

const quote = (s) => `"${s.replaceAll("\\", "\\\\").replaceAll('"', '\\"').replaceAll("\n", "\\n").replaceAll("\t", "\\t")}"`;
const unquote = (s) => s.slice(1, -1).replace(/\\(.)/g, (_, c) => ({ n: "\n", t: "\t" })[c] ?? c);
const keyOf = (e) => `${e.context}\u0004${e.id}`;

function show(e, forms, notes = []) {
  const apps = [...new Set([...e.files].map((f) => [...APPS, SERVER].find((a) => f.startsWith(a[0]))[1]))];
  const out = [...notes.filter((n) => !n.startsWith("#,")), `#. ${apps.join(", ")}`, ...[...e.files].map((f) => `#: ${f}`), ...notes.filter((n) => n.startsWith("#,"))];
  if (e.context) out.push(`msgctxt ${quote(e.context)}`);
  out.push(`msgid ${quote(e.id)}`);
  if (e.plural === null) out.push(`msgstr ${quote(forms[0] ?? "")}`);
  else out.push(`msgid_plural ${quote(e.plural)}`, ...forms.map((f, i) => `msgstr[${i}] ${quote(f)}`));
  return `${out.join("\n")}\n`;
}

function parse(text) {
  const [header, ...blocks] = text.trimEnd().split(/\n\s*\n/);
  const entries = new Map();
  for (const block of blocks) {
    const e = { context: "", id: "", plural: null, forms: [], notes: [] };
    let into = "";
    for (const line of block.split("\n").map((l) => l.trim())) {
      if (line.startsWith("#")) {
        if (/^#(,| |$)/.test(line)) e.notes.push(line);
        continue;
      }
      const [, word, text] = /^([a-z_]*(?:\[\d+\])?)\s*(".*")$/.exec(line) ?? [];
      if (text === undefined) continue;
      if (word) into = word;
      const value = unquote(text);
      if (into === "msgctxt") e.context += value;
      else if (into === "msgid") e.id += value;
      else if (into === "msgid_plural") e.plural = (e.plural ?? "") + value;
      else {
        const n = Number(/\d+/.exec(into)?.[0] ?? 0);
        e.forms[n] = (e.forms[n] ?? "") + value;
      }
    }
    if (e.id) entries.set(keyOf(e), e);
  }
  return { header, entries, forms: Number(/nplurals=(\d+)/.exec(header)?.[1] ?? 2) };
}

const done = (e) => e && e.forms.length > 0 && e.forms.every(Boolean) && !e.notes.some((n) => /^#,.*fuzzy/.test(n));

function broken(english, e) {
  const all = gapsIn(english.id + (english.plural ?? ""));
  for (const f of e.forms.filter(Boolean)) {
    const has = gapsIn(f);
    const odd = [...has.filter((g) => !all.includes(g)), ...all.filter((g) => !has.includes(g) && !(english.plural !== null && g === "count"))];
    if (odd.length) return `{${odd.join("}, {")}} isn't in both`;
    if (/[\p{Cc}\u202a-\u202e\u2066-\u2069]/u.test(f.replaceAll("\n", "")) || (f.includes("\n") && !english.id.includes("\n"))) return "has a line break or a hidden character";
  }
  return null;
}

const languages = readdirSync(folder).filter((f) => f.endsWith(".po")).sort().map((f) => ({ code: f.slice(0, -3), path: join(folder, f) }));
const HEADER = `# The English text of Gryt's apps. Made by scripts/lang.mjs, so don't edit it by hand.
msgid ""
msgstr ""
"Content-Type: text/plain; charset=UTF-8\\n"
"Content-Transfer-Encoding: 8bit\\n"
"Plural-Forms: nplurals=2; plural=(n != 1);\\n"
`;

function run(write) {
  const entries = collect();
  const pot = [HEADER, ...entries.map((e) => show(e, e.plural === null ? [""] : ["", ""]))].join("\n");
  const stale = read(template) !== pot;
  if (write) writeFileSync(template, pot);
  console.log(`${entries.length} English texts`);
  for (const { code, path } of languages) {
    const po = parse(read(path));
    if (!read(join(root, "crates/gryt-core/src/lang.rs")).includes(`../lang/${code}.po`)) problems.push(`${code}.po isn't in FILES in crates/gryt-core/src/lang.rs`);
    for (const e of entries) {
      const mine = po.entries.get(keyOf(e));
      const why = mine && broken(e, mine);
      if (why) problems.push(`${code}.po: "${e.id}": ${why}`);
    }
    if (write) writeFileSync(path, [po.header + "\n", ...entries.map((e) => {
      const mine = po.entries.get(keyOf(e));
      const forms = e.plural === null ? 1 : po.forms;
      return show(e, Array.from({ length: forms }, (_, i) => mine?.forms[i] ?? ""), mine?.notes);
    })].join("\n"));
    console.log(`${code}: ${entries.filter((e) => done(po.entries.get(keyOf(e)))).length} of ${entries.length}`);
  }
  problems.forEach((p) => console.error(p));
  if (stale && !write) console.error("The template is out of date. Run node scripts/lang.mjs and commit crates/gryt-core/lang.");
  process.exit(problems.length || (stale && !write) ? 1 : 0);
}

function missing(only) {
  const entries = [...parse(read(template)).entries.values()];
  for (const { code, path } of languages.filter((l) => !only || l.code === only)) {
    const po = parse(read(path));
    const lacks = entries.filter((e) => !done(po.entries.get(keyOf(e))));
    console.log(`${code} lacks ${lacks.length} of ${entries.length}`);
    lacks.forEach((e) => console.log(`  ${e.context ? `(${e.context}) ` : ""}${quote(e.id)}`));
  }
}

// ── What isn't translated yet ─────────────────────────────────────────────

// Not shown to people: logs, lookups, comparisons and names of things.
const QUIET = /^(e?print(ln)?!|panic!|expect|unreachable!|unimplemented!|todo!|(debug_)?assert(_eq|_ne)?!|matches!|include_(str|bytes)!|env!|option_env!|concat!|var|var_os|new_command|get|get_mut|remove_item|get_item|set_item|starts_with|ends_with|strip_prefix|strip_suffix|contains|split|splitn|rsplit|split_once|rsplit_once|find|rfind|replace|trim_start_matches|trim_end_matches|eq_ignore_ascii_case|join|arg|args|env|id|probe|key|storage_key|register_font|font_family|with_extension|from_static|verb|usage|log|warn|info|error_log|precondition|preconditionFailure|fatalError|assert|assertionFailure|NSLog|print|hasPrefix|hasSuffix|components|firstRange|string|bool|data|object|stringArray|dictionary|forKey|notification|Regex|Logger|check|require|error|getString|getStringSet|getBoolean|putString|putBoolean|optString|optJSONObject|optJSONArray|getJSONArray|getJSONObject|getInt|has|opt|startsWith|endsWith|removePrefix|removeSuffix|substringAfter|substringBefore|loadLibrary|getSharedPreferences|parse|Suppress|ofPattern|OptIn|SuppressLint|named|KeyBinding|tourTarget|NSNumber|NSSound|NSString|selector|class|Name|URL|Uri|Instant|bind|header|method|field|debug_struct|write!|writeln!|bail|from_utf8|Command|metadata|get_or_insert|rgb|hex|CodingKey|Font|custom)$/;
const SHOWN = /^(child|children|lift|tip|tooltip|aria_label|aria_description|heading|plain_heading|Text|TextField|SecureField|Button|Label|Toggle|alert|confirmationDialog|navigationTitle|accessibilityLabel|accessibilityHint|accessibilityValue|Txt|Hint|GrytButton|YouRow|YouGroup|SwitchRow|ChoiceRow)$/;

function visible(s, lang, spots) {
  const text = s.value.replace(/\{[^{}]*\}/g, "\u0000");
  const words = text.match(/\p{L}[\p{L}’']*/gu) ?? [];
  if (!words.some((w) => w.length > 1)) return false;
  if (WRAPS.has(s.call?.name)) return false;
  if (s.calls.some((c) => /^(e?print(ln)?!|panic!|(debug_)?assert(_eq|_ne)?!|expect|unreachable!|log|NSLog|print|precondition|fatalError|check|require)$/.test(c)) || QUIET.test(s.call?.name ?? "")) return false;
  if (/^\s*(?:=>|\||:(?!:)|to\b|->|\]\s*[=.;)]?|if\b)/.test(s.after) && !(lang !== "rs" && /^\s*:/.test(s.after) && s.calls.at(-1) !== "[")) return false;
  if (/(?:[=!]=\s*|\|\s*|\bcase\s+|\bcase [^\n:]*,\s*|\[)$/.test(s.before) && !(s.before.endsWith("[") && /^\s*[,\]]/.test(s.after) && /\s/.test(s.value.trim()))) return false;
  if (/^\s*[!=]=/.test(s.after)) return false;
  if (/:\/\/|::|->|=>|^[#/.\\@$<%*&?]|\.(?:rs|png|svg|json|webp|jpe?g|ttf|otf|wasm|dll|so|dylib|exe|plist|log|wav|mp3|po)$|^\s*(?:SELECT|INSERT|UPDATE|CREATE|PRAGMA|DELETE FROM)\b|\$\d|;\s*$|^[a-z]+\/[a-z0-9.+*-]+|^[\w-]+: |^gryt[-.:]|^M\d|^translate\(| unreadable: |^\w+_\w+ | needs (?:a|an|the|text|each|content|your) /.test(text) && !/^\p{Lu}[^_]* [^_]*$/u.test(text)) return false;
  const lone = !/\s/.test(text.replaceAll("\u0000", "").trim());
  if (lone) {
    const word = text.replaceAll("\u0000", "").trim();
    if (SHOWN.test(s.call?.name ?? "") || spots.test(s.before)) return /^(?:\p{Lu}[\p{L}’'-]+|\p{Ll}+)[.…!?:]?$/u.test(word) && !/[a-z][A-Z]/.test(word);
    return /^\p{Lu}\p{Ll}+[.…!?:]?$/u.test(word);
  }
  return !/^[a-z0-9 _-]+$/.test(text) || SHOWN.test(s.call?.name ?? "") || spots.test(s.before) || words.length > 3;
}

const SPOTS = {
  rs: /(?:label|title|text|hint|body|line|placeholder|description):\s*(?:Some\()?$/,
  swift: /(?:label|title|text|hint|body|detail|message|prompt|value):\s*$/,
  kt: /(?:label|title|text|hint|body|detail|message|contentDescription|onClickLabel|onLongClickLabel)\s*=\s*$/,
};

function unwrapped(under) {
  const allow = read(join(root, "scripts/lang-allow.txt")).split("\n").map((l) => l.trim()).filter((l) => l && !l.startsWith("#"));
  const quiet = new Set(allow.filter((l) => l.startsWith('"')).map((l) => JSON.parse(l)));
  const skipped = allow.filter((l) => !l.startsWith('"'));
  const totals = new Map();
  const texts = new Set();
  for (const file of files.filter((f) => !under || f.startsWith(under))) {
    if (skipped.some((p) => (p.endsWith("/") ? file.startsWith(p) : file === p))) continue;
    const lang = file.split(".").pop();
    const hits = strings(read(join(root, file)), lang).filter((s) => !quiet.has(s.value) && visible(s, lang, SPOTS[lang]));
    if (!hits.length) continue;
    hits.forEach((s) => texts.add(s.value));
    const app = APPS.find((a) => file.startsWith(a[0]))[0];
    totals.set(app, (totals.get(app) ?? 0) + hits.length);
    console.log(`${String(hits.length).padStart(5)}  ${file}`);
    if (under) hits.forEach((s) => console.log(`       ${s.line}: ${quote(s.value)}`));
  }
  console.log("");
  for (const [app, n] of totals) console.log(`${String(n).padStart(5)}  ${app}`);
  console.log(`${String([...totals.values()].reduce((a, b) => a + b, 0)).padStart(5)}  in all, ${texts.size} different`);
}

const [mode, arg] = process.argv.slice(2);
if (mode === "unwrapped") unwrapped(arg);
else if (mode === "missing") missing(arg);
else run(mode !== "--check");
