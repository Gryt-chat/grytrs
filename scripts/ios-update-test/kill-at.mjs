// kill-at.mjs <pid of an app that's waiting to start> <folder> <start, or a file's ending, with /how many and +ms after>
import { readdirSync } from "node:fs";

const [pid, folder, at] = process.argv.slice(2);
const [, ending, count = 1, after = 0] = at.match(/^([^/+]+)(?:\/(\d+))?(?:\+(\d+))?$/);
const held = () => { try { return readdirSync(folder, { recursive: true }).filter((f) => !f.includes(".sb-")); } catch { return []; } };

process.kill(Number(pid), "SIGCONT");
const end = Date.now() + 20000;
while (ending !== "start" && held().filter((f) => f.endsWith(ending)).length < Number(count)) if (Date.now() > end) throw new Error(`no ${at} in 20 seconds`);
for (const until = Date.now() + Number(after); Date.now() < until;);
process.kill(Number(pid), "SIGKILL");
console.log(`killed with: ${held().sort().map((f) => f.replace(/srv_\w{6}[^.]*/, "srv")).join(" ") || "nothing"}`);
