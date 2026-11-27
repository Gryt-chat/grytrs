# Compares what the fake Discord voice server saw from each client, and what each client heard.
import json, sys
B = sys.argv[1]
def parts(path):
    log = json.load(open(path))
    ws = [e for e in log if e[0] == "ws" and e[2] != "heartbeat"]
    udp = [e for e in log if e[0] == "udp" and e[1] != "keepalive"]
    beats = sorted({json.dumps(e[2:]) for e in log if e[0] == "ws" and e[2] == "heartbeat"})
    alive = [e for e in log if e[1] == "keepalive"][:1]
    return {"ws": ws, "udp": udp, "heartbeats": beats, "first keepalive": alive}
diffs = 0
for tag in sys.argv[2:]:
    a, b = parts(f"{B}/fake-ts{tag}.json"), parts(f"{B}/fake-rs{tag}.json")
    a["client"], b["client"] = [[e[0]] if e[0] == "stream error" else e for e in json.load(open(f"{B}/ts-client{tag}.json"))], [[e[0]] if e[0] == "stream error" else e for e in json.load(open(f"{B}/rs-client{tag}.json"))]
    for k in a:
        same = a[k] == b[k]
        diffs += not same
        print("same" if same else "DIFF", tag or "-", k, json.dumps(a[k])[:3000])
        if not same: print("     RS", json.dumps(b[k])[:3000])
print("TOTAL", diffs)
