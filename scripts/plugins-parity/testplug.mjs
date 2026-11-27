export function activate(api) {
  const id = api.id;
  if (id === "hello") {
    api.log.info(`hello from ${id} with ${api.capabilities.join(",")}`);
    api.on("member:left", (p) => { api.log.info(`left ${JSON.stringify(p.nickname)} ${JSON.stringify(p.reason)}`); });
  } else if (id === "badcap") api.on("message:created", () => {});
  else if (id === "noevent") api.on("message:deleted", () => {});
  else if (id === "throws") throw new Error("activate broke");
  else if (id === "mod") {
    api.on("message:created", async (p) => {
      const said = (r) => api.log.info(`${p.text}: ${r.ok ? "ok" : r.reason}`);
      const m = api.moderation;
      if (p.text === "kick me") said(await m.kick(p.userId, { reason: "asked" }));
      else if (p.text === "ban me") said(await m.ban(p.userId, { reason: "r".repeat(600), durationMs: 60000 }));
      else if (p.text === "delete this") said(await m.deleteMessage(p.channelId, p.messageId));
      else if (p.text === "kick nobody") said(await m.kick("nope"));
      else if (p.text === "kick blank") said(await m.kick("  "));
      else if (p.text === "delete dm") said(await m.deleteMessage("nochannel", p.messageId));
      else if (p.text === "delete blank") said(await m.deleteMessage(p.channelId, " "));
      else if (p.text === "delete twice") { said(await m.deleteMessage(p.channelId, p.messageId)); said(await m.deleteMessage(p.channelId, p.messageId)); }
    });
    api.on("member:left", async (p) => {
      const r = await api.moderation.kick(p.userId);
      api.log.info(`kick after ${JSON.stringify(p.reason)}: ${r.ok ? "ok" : r.reason}`);
    });
  } else if (id === "msg") {
    api.messaging.on("echo", (m) => {
      api.messaging.send("echo", { got: m.data, from: m.nickname }, [m.userId]);
      if (m.data === "bad sends") {
        const a = api.messaging.send("bad topic!", 1);
        const b = api.messaging.send("big", "x".repeat(9000));
        const c = api.messaging.send("deep", [[[[[[[[[1]]]]]]]]]);
        api.log.info(`bad sends ${a} ${b} ${c}`);
      }
    });
  } else if (id === "flaky") {
    api.on("message:created", () => { throw new Error("broke on message"); });
    api.messaging.on("echo", async () => { throw new Error("broke on echo"); });
  } else if (id === "watcher") {
    for (const e of ["message:created", "member:joined", "member:left"]) api.on(e, (p) => api.log.info(describe(e, p)));
  }
}

function describe(e, p) {
  const at = typeof p.at === "string" ? p.at : "";
  const atOk = at.length === 24 && at[10] === "T" && at.endsWith("Z");
  const j = JSON.stringify;
  const detail = e === "message:created" ? `${j(p.text)} ${j(p.attachmentCount)}` : e === "member:joined" ? `${j(p.nickname)} ${j(p.inviteCode)}` : `${j(p.nickname)} ${j(p.reason)}`;
  return `saw ${e} ${Object.keys(p).join(",")} ${detail} at=${atOk}`;
}
