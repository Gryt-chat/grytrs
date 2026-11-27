// SFUClient against sfu-fake.cjs on argv[2]; sfu.rs's virtual_voice_frames_match_the_ts_client asserts the same.
const { SFUClient } = require(process.env.GRYT_SERVER + "/src/sfu/client");
const out: unknown[] = [];
const c = new SFUClient("srv", "sec", `ws://127.0.0.1:${process.argv[2]}`);
c.virtualVoiceJoin("r1", "discord:7");
c.virtualVoiceJoin("r1", "discord-bridge", true);
c.setVirtualAudioHandler((listener: string, speaker: string, d: Buffer) => out.push(["heard", listener, speaker, d.toString("hex")]));
c.connect().then(() => setTimeout(() => {
  c.sendVirtualAudio("discord:7", new Uint8Array([1, 0, 0, 0, 0, 0, 0, 0, 9]));
  c.sendVirtualAudio("nobody", new Uint8Array([1, 0, 0, 0, 0, 0, 0, 0, 9]));
  c.virtualVoiceLeave("discord:7");
  c.virtualVoiceLeave("discord:7");
  c.sendVirtualAudio("discord:7", new Uint8Array([1, 0, 0, 0, 0, 0, 0, 0, 10]));
  c.virtualVoiceJoin("r2", "discord:8");
}, 500));
setTimeout(() => { console.log(JSON.stringify(out)); process.exit(0); }, 2000);
