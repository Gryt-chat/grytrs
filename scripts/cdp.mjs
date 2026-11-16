// Drives Gryt's own Electron client over the Chrome DevTools Protocol, for
// comparing it with the port. Start Electron with --remote-debugging-port=9333.
//
//   node scripts/cdp.mjs eval "document.title"
//   node scripts/cdp.mjs rects "[aria-label='Send message']"   # x, y, w, h of each match
//   node scripts/cdp.mjs click "[aria-label='Add reaction']"
//   node scripts/cdp.mjs hover "[data-message-id]"
//   node scripts/cdp.mjs rclick 420,300
//   node scripts/cdp.mjs key Escape

const port = process.env.CDP_PORT || 9333;
const [verb, arg = ""] = process.argv.slice(2);

const targets = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
const page = targets.find((t) => t.type === "page" && !t.url.startsWith("devtools://"));
if (!page) {
  console.error("no page target on", port);
  process.exit(1);
}
const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((ok, fail) => {
  ws.onopen = ok;
  ws.onerror = fail;
});
let id = 0;
const waiting = new Map();
ws.onmessage = (e) => {
  const m = JSON.parse(e.data);
  if (m.id && waiting.has(m.id)) {
    waiting.get(m.id)(m);
    waiting.delete(m.id);
  }
};
const send = (method, params = {}) =>
  new Promise((ok) => {
    const n = ++id;
    waiting.set(n, ok);
    ws.send(JSON.stringify({ id: n, method, params }));
  });
const evaluate = async (expression) => {
  const r = await send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true });
  if (r.result?.exceptionDetails) throw new Error(JSON.stringify(r.result.exceptionDetails.exception?.description ?? r.result.exceptionDetails));
  return r.result?.result?.value;
};
const centre = async (selector) => {
  const box = await evaluate(`(() => { const el = document.querySelector(${JSON.stringify(selector)}); if (!el) return null; el.scrollIntoView({block: "nearest"}); const r = el.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; })()`);
  if (!box) throw new Error(`nothing matches ${selector}`);
  return box;
};

let out;
switch (verb) {
  case "eval":
    out = await evaluate(arg);
    break;
  case "rects":
    out = await evaluate(`[...document.querySelectorAll(${JSON.stringify(arg)})].map((el) => { const r = el.getBoundingClientRect(); const s = getComputedStyle(el); return { x: +r.x.toFixed(2), y: +r.y.toFixed(2), w: +r.width.toFixed(2), h: +r.height.toFixed(2), font: s.fontSize + " " + s.fontWeight + " " + s.fontFamily.split(",")[0], color: s.color, bg: s.backgroundColor, radius: s.borderRadius, text: (el.innerText || el.getAttribute("aria-label") || "").slice(0, 40) }; })`);
    break;
  case "click":
  case "hover": {
    const { x, y } = await centre(arg);
    await send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
    if (verb === "click") {
      await send("Input.dispatchMouseEvent", { type: "mousePressed", x, y, button: "left", clickCount: 1 });
      await send("Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button: "left", clickCount: 1 });
    }
    out = { x, y };
    break;
  }
  // A trusted right-click at "x,y". Gryt drops the menu's reaction row for a synthetic one.
  case "rclick": {
    const [x, y] = arg.split(",").map(Number);
    await send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
    await send("Input.dispatchMouseEvent", { type: "mousePressed", x, y, button: "right", clickCount: 1 });
    await send("Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button: "right", clickCount: 1 });
    out = { x, y };
    break;
  }
  case "key":
    await send("Input.dispatchKeyEvent", { type: "keyDown", key: arg, code: arg });
    await send("Input.dispatchKeyEvent", { type: "keyUp", key: arg, code: arg });
    out = "ok";
    break;
  case "type":
    await send("Input.insertText", { text: arg });
    out = "ok";
    break;
  // The page at device pixels. PrintWindow gets nothing from Electron's GPU surface.
  case "shot": {
    // Electron's window is hidden behind the port, so its animations barely move: end them first.
    await evaluate(`document.getAnimations().forEach((a) => { try { a.finish(); } catch {} }); new Promise((ok) => setTimeout(ok, 50))`);
    const r = await send("Page.captureScreenshot", { format: "png" });
    const { writeFileSync } = await import("node:fs");
    writeFileSync(arg, Buffer.from(r.result.data, "base64"));
    out = arg;
    break;
  }
  default:
    console.error("eval | rects | click | hover | key | type");
    process.exit(2);
}
console.log(typeof out === "string" ? out : JSON.stringify(out, null, 2));
ws.close();
process.exit(0);
