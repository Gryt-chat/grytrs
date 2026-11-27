// A fake SFU control endpoint: logs every frame a Gryt server's SFU client sends, and sends room audio back.
const WebSocket = require(process.env.NODE_MODULES + "/ws");
const port = Number(process.argv[2]);
const log = [];
const wss = new WebSocket.Server({ port, host: "127.0.0.1" });
wss.on("connection", (ws, req) => {
  log.push(["url", req.url]);
  ws.on("message", (m, bin) => {
    if (bin) return log.push(["bin", Buffer.from(m).toString("hex")]);
    const e = JSON.parse(m.toString());
    if (e.event === "keep_alive" || e.event === "sync_request") return;
    log.push(["text", e.event, JSON.parse(e.data)]);
    if (e.event === "virtual_voice_join" && e.data.includes("discord-bridge")) {
      const peer = Buffer.from("virtual:discord-bridge");
      const frame = (op, p, user, d) => Buffer.concat([Buffer.from([op, p.length]), p, Buffer.from([user.length]), Buffer.from(user), Buffer.from(d)]);
      setTimeout(() => {
        ws.send(frame(2, peer, "a", [1, 0, 0, 0, 0, 0, 0, 0, 7]));
        ws.send(frame(1, peer, "a", [1, 0, 0, 0, 0, 0, 0, 0, 8]));
        ws.send(frame(2, Buffer.from("discord-bridge"), "a", [9]));
        ws.send(Buffer.from([2, 30, 1]));
        ws.send(frame(2, peer, "", []));
      }, 200);
    }
  });
});
setTimeout(() => { console.log(JSON.stringify(log)); process.exit(0); }, Number(process.argv[3] || 3000));
