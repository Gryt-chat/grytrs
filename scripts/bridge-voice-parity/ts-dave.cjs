// @discordjs/voice with DAVE on, against fake-dave.cjs: one clear packet once ready, then it answers each
// two-byte packet it hears from 222 or 333 with cc and the second byte.
const NM = process.env.NODE_MODULES;
const { joinVoiceChannel, VoiceConnectionStatus, EndBehaviorType } = require(NM + "/@discordjs/voice");
const out = [];
let methods;
const conn = joinVoiceChannel({
  channelId: "1001", guildId: "2002", selfDeaf: false, debug: false,
  adapterCreator: (m) => { methods = m; return { sendPayload: () => true, destroy: () => {} }; },
});
methods.onVoiceStateUpdate({ session_id: "sess", user_id: "111", channel_id: "1001", guild_id: "2002" });
methods.onVoiceServerUpdate({ token: "tok", guild_id: "2002", endpoint: process.argv[2] });
const play = (hex) => { const n = conn.state.networking; n.prepareAudioPacket(Buffer.from(hex, "hex")); n.dispatchAudio(); };
let started = false;
conn.on("stateChange", (_, s) => {
  if (s.status !== VoiceConnectionStatus.Ready || started) return;
  started = true;
  out.push(["ready"]);
  for (const user of ["222", "333"]) {
    const stream = conn.receiver.subscribe(user, { end: { behavior: EndBehaviorType.Manual } });
    stream.on("data", (b) => {
      out.push(["audio", user, b.toString("hex")]);
      if (b.length === 2) play("cc" + b.toString("hex").slice(2));
    });
    stream.on("error", () => out.push(["stream error", user]));
  }
  play("bb00");
  conn.state.networking.on("close", (code) => out.push(["closed", code]));
});
conn.on("error", (e) => out.push(["error", e.message]));
setTimeout(() => { console.log(JSON.stringify(out)); process.exit(0); }, Number(process.argv[3] || 12000));
