// @discordjs/voice as the bridge runs it (DAVE on; the fake keeps it at protocol 0), against fake-voice.cjs: three packets once ready, then quiet; a packet back when it hears "ff".
const NM = process.env.NODE_MODULES;
const { joinVoiceChannel, VoiceConnectionStatus, EndBehaviorType } = require(NM + "/@discordjs/voice");
const endpoint = process.argv[2];
const out = [];
let methods;
const conn = joinVoiceChannel({
  channelId: "c1", guildId: "g1", selfDeaf: false, debug: false,
  adapterCreator: (m) => { methods = m; return { sendPayload: () => true, destroy: () => {} }; },
});
methods.onVoiceStateUpdate({ session_id: "sess", user_id: "111", channel_id: "c1", guild_id: "g1" });
methods.onVoiceServerUpdate({ token: "tok", guild_id: "g1", endpoint });
const net = () => conn.state.networking;
const play = (hex) => { net().prepareAudioPacket(Buffer.from(hex, "hex")); net().dispatchAudio(); };
let started = false;
conn.on("stateChange", (_, s) => {
  if (s.status === VoiceConnectionStatus.Ready && !started) {
    started = true;
    out.push(["ready"]);
    const stream = conn.receiver.subscribe("222", { end: { behavior: EndBehaviorType.Manual } });
    stream.on("data", (b) => {
      out.push(["audio", "222", b.toString("hex")]);
      if (b.toString("hex") === "ff") play("bb04");
    });
    stream.on("error", (e) => out.push(["stream error", e.message]));
    play("bb01"); play("bb02"); play("bb03");
    net().setSpeaking(false);
    net().on("close", (code) => out.push(["closed", code]));
  }
});
conn.on("error", (e) => out.push(["error", e.message]));
setTimeout(() => { console.log(JSON.stringify(out)); process.exit(0); }, 6000);
