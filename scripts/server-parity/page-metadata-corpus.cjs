// parsePageMetadata over a set of pages, for the Rust tests. Run from a TS server checkout:
// node -r ts-node/register/transpile-only <this> . <client-rs>/crates/gryt-server/src/page_metadata_corpus.json
const path = require("node:path");
const fs = require("node:fs");
const { createRequire } = require("node:module");

const [serverDir, outPath] = process.argv.slice(2);
const req = createRequire(path.join(path.resolve(serverDir), "package.json"));
const { parsePageMetadata } = req("./src/utils/pageMetadata.ts");
const base = "https://example.com/blog/post?id=1";
const pages = [
  "", "<html><head></head></html>",
  `<meta property="og:title" content="Hello">`, `<META PROPERTY="OG:TITLE" CONTENT="Upper">`, `<meta content="Reversed" property="og:title">`,
  `<meta name='twitter:title' content='Single'>`, `<meta property=og:title content=Bare>`, `<meta property=og:title>no content<meta content=x>`,
  `<meta itemprop="og:title" content="Item">`, `<meta property="og:title" content="">`, `<meta property="og:title" content="  ">  <meta name="twitter:title" content="Fallback">`,
  `<meta property="og:title" content="A &amp; B &#39;q&#39; &#x1F600; &#xD800; &#0; &bogus; &AMP; &#12ab; &hellip;">`,
  `<title>  Plain\n   title  </title>`, `<title></title><meta name="description" content="d">`, `<TITLE lang="en">T&amp;T</TITLE>`,
  `<meta property="og:description" content="OG d"><meta name="twitter:description" content="tw">`,
  `<meta property="og:image" content="/img/a.png"><meta property="og:image:width" content="1200px"><meta property="og:image:height" content="30000">`,
  `<meta property="og:image:secure_url" content="//cdn.example.org/x.jpg"><meta property="og:image" content="ignored.png"><meta property="og:image:width" content="-5">`,
  `<meta name="twitter:image:src" content="https://t.co/i.png"><meta property="og:image:alt" content="Alt">`, `<meta property="og:image" content="http://[bad">`,
  `<meta property="og:site_name" content="Site"><meta name="application-name" content="App">`, `<meta name="application-name" content="App">`,
  `<link rel="icon" href="/favicon.png"><link rel="apple-touch-icon" href="/touch.png">`, `<link rel="Shortcut Icon" href="sc.ico">`, `<link href="m.svg" rel="mask-icon">`,
  `<link rel="stylesheet" href="s.css"><link rel="icon" href="">`, `<link rel="icon apple-touch-icon" href='both.png'>`, `<link\nrel="icon"\nhref="nl.png">`, `<linkrel="icon" href="x.png">`,
  `<meta name="theme-color" content="#FFF">`, `<meta name="theme-color" content="rgb(1, 2, 3)">`, `<meta name="theme-color" content="hsl(120 50% 50% / 0.5)">`, `<meta name="theme-color" content="RebeccaPurple">`, `<meta name="theme-color" content="url(x)">`,
  `<link rel="alternate" type="application/json+oembed" href="/oembed?url=x&amp;f=json">`, `<link type='application/json+oembed' href=https://o.example/e rel=alternate>`, `<link rel="alternate" type="application/rss+xml" href="/feed">`,
  `<meta property="og:type" content="video.other"><meta property="article:author" content="Ann"><meta property="article:published_time" content="2020-01-01T00:00:00Z">`,
  `<meta name="author" content="Bob"><meta itemprop="datePublished" content="2021">`,
  `<meta property="og:title" content="One"><meta property="og:title" content="Two">`, `<meta property="og:title"\ncontent="Multi\nline">`, `<meta property="og:title" data-x=">" content="gt">`,
  `<meta property="og:titlex" content="near"><meta property="og:title" content="exact">`, `<meta name="description" content="a"/><meta name="description" content="b"/>`,
  `<meta property="og:title"content="tight">`, `<meta property = "og:title" content = "spaced">`, `<meta property="og:title" content="nbsp">`, `<meta property="og:title" content="tab\there">`,
];
const out = pages.map((html) => ({ html, base, meta: parsePageMetadata(html, base) }));
out.push({ html: `<link rel="icon" href="a.png">`, base: "http://h.example:8080/x/y", meta: parsePageMetadata(`<link rel="icon" href="a.png">`, "http://h.example:8080/x/y") });
out.push({ html: "", base: "http://h.example:8080/x/y", meta: parsePageMetadata("", "http://h.example:8080/x/y") });
fs.writeFileSync(outPath, JSON.stringify(out, null, 0));
console.log(out.length, "pages");
