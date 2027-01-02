// Runs the old app's own code inside it, over Metro's debugger.
import { createRequire } from "node:module";
import { join } from "node:path";

// trap: Metro wants an Origin header, which node's own WebSocket can't send.
const WebSocket = createRequire(join(process.env.MOBILE_DIR, "package.json"))("ws");
const metro = `http://localhost:${process.env.METRO_PORT ?? 8097}`;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export async function until(what, check, seconds = 60) {
  const end = Date.now() + seconds * 1000;
  for (let last; ; await sleep(300)) {
    try { const got = await check(); if (got) return got; last = null; } catch (e) { last = e; }
    if (Date.now() > end) throw new Error(`gave up waiting for ${what}${last ? `: ${last.message}` : ""}`);
  }
}

// What each evaluated function gets: the app's modules by path, and its React contexts by the names they hold.
const inside = `(() => {
  if (globalThis.__ut) return true;
  const mod = (path) => { for (const [id, m] of __r.getModules()) if (m.verboseName?.endsWith(path)) return __r(id); throw new Error("no module " + path); };
  const contexts = (...names) => {
    const found = [];
    const hook = globalThis.__REACT_DEVTOOLS_GLOBAL_HOOK__;
    for (const id of hook.renderers.keys()) for (const root of hook.getFiberRoots(id)) {
      const todo = [root.current];
      while (todo.length) {
        const f = todo.pop();
        const v = f.memoizedProps?.value;
        if (v && typeof v === "object" && names.every((n) => n in v)) found.push(v);
        if (f.sibling) todo.push(f.sibling);
        if (f.child) todo.push(f.child);
      }
    }
    return found;
  };
  const context = (...names) => { const c = contexts(...names)[0]; if (!c) throw new Error("no context with " + names); return c; };
  globalThis.__ut = { mod, context, contexts, done: {} };
  return true;
})()`;

export async function attach() {
  const page = await until("the old app on Metro", async () => (await (await fetch(`${metro}/json/list`)).json()).find((p) => p.appId === "chat.gryt.app"), 180);
  const ws = new WebSocket(page.webSocketDebuggerUrl, { origin: metro.replace("localhost", "127.0.0.1") });
  await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = () => no(new Error("the debugger refused")); });
  let id = 0;
  const waiting = new Map();
  ws.onmessage = ({ data }) => { const m = JSON.parse(data); waiting.get(m.id)?.(m); waiting.delete(m.id); };
  const evaluate = (expression) => new Promise((ok, no) => {
    const n = ++id;
    waiting.set(n, ({ result }) => (result?.exceptionDetails ? no(new Error(result.exceptionDetails.exception?.description ?? result.exceptionDetails.text)) : ok(result?.result?.value)));
    ws.send(JSON.stringify({ id: n, method: "Runtime.evaluate", params: { expression, returnByValue: true } }));
  });
  // Hermes doesn't await over the debugger, so the answer is left on a global and asked for.
  const call = async (fn, ...args) => {
    await until("the old app's code", () => evaluate(inside));
    const key = `k${++id}`;
    await evaluate(`void (async () => (${fn})(__ut, ...${JSON.stringify(args)}))().then((v) => { __ut.done.${key} = JSON.stringify({ v: v ?? null }); }, (e) => { __ut.done.${key} = JSON.stringify({ e: String(e?.stack ?? e) }); })`);
    const { v, e } = JSON.parse(await until("an answer from the old app", () => evaluate(`__ut.done.${key}`), 120));
    if (e) throw new Error(e);
    return v;
  };
  return { call, evaluate, close: () => ws.close() };
}
