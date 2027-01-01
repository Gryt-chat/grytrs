#!/usr/bin/env python3
"""Compares who the phone is before and after the native app is installed over the React Native one.
Usage: check.py before <RKStorage> <server db> <out.json> | wait <server db> <before.json> <seconds> | after <gryt.xml> <server db> <before.json>"""
import base64
import hashlib
import json
import sqlite3
import sys
import time
import xml.etree.ElementTree as ET


def unb64(s):
    return base64.urlsafe_b64decode(s + "=" * (-len(s) % 4))


def thumbprint(jwk):
    canonical = json.dumps({k: jwk[k] for k in ("crv", "kty", "x", "y")}, separators=(",", ":"))
    return base64.urlsafe_b64encode(hashlib.sha256(canonical.encode()).digest()).rstrip(b"=").decode()


# Public parts only: the key that signed it, the seed's DM key for this server, and the member it names.
def binding(jwt):
    if not jwt:
        return None
    header, payload = (json.loads(unb64(p)) for p in jwt.split(".")[:2])
    return {"identity": thumbprint(header["jwk"]), "dm": payload.get("dm"), "scope": payload.get("scope"), "sub": payload.get("sub"), "iat": payload.get("iat")}


def members(db):
    con = sqlite3.connect(db, timeout=10)
    rows = con.execute("SELECT gryt_user_id, server_user_id, nickname, dm_key_binding FROM users ORDER BY created_at").fetchall()
    con.close()
    return [{"gryt_user_id": g, "server_user_id": s, "nickname": n, "binding": binding(b)} for g, s, n, b in rows]


def hosts(servers):
    return sorted(s["host"] for s in servers if s.get("host"))


def fail(errors):
    for e in errors:
        print(f"::error::{e}")
    sys.exit(1 if errors else 0)


def before(rkstorage, server_db, out):
    con = sqlite3.connect(rkstorage)
    row = con.execute("SELECT value FROM catalystLocalStorage WHERE key = 'servers'").fetchone()
    con.close()
    seen = {"servers": hosts(json.loads(row[0])) if row else [], "members": members(server_db)}
    json.dump(seen, open(out, "w"), indent=2)
    print(json.dumps(seen, indent=2))
    errors = []
    if not seen["servers"]:
        errors.append("The React Native app has no servers saved.")
    if not seen["members"]:
        errors.append("The server has no members after the React Native app joined.")
    errors += [f"{m['nickname']} has no DM key on the server, so the seed can't be compared." for m in seen["members"] if not m["binding"]]
    fail(errors)


def native_prefs(path):
    prefs = {}
    for el in ET.parse(path).getroot():
        prefs[el.get("name")] = el.text if el.tag == "string" else el.get("value")
    return prefs


def republished(now, was):
    return [m for m in now if m["binding"] and was.get(m["server_user_id"], {}).get("binding") and m["binding"]["iat"] != was[m["server_user_id"]]["binding"]["iat"]]


def wait(server_db, before_json, seconds):
    was = {m["server_user_id"]: m for m in json.load(open(before_json))["members"]}
    deadline = time.time() + int(seconds)
    while not republished(members(server_db), was) and time.time() < deadline:
        time.sleep(3)


def after(prefs_xml, server_db, before_json):
    old = json.load(open(before_json))
    was = {m["server_user_id"]: m for m in old["members"]}
    now = members(server_db)
    published = republished(now, was)
    prefs = native_prefs(prefs_xml)
    servers = hosts(json.loads(prefs.get("gryt.servers") or "[]"))
    print(json.dumps({"servers": servers, "members": now, "oldAppTaken": prefs.get("gryt.oldAppTaken"), "oldMessagesTaken": prefs.get("gryt.oldMessagesTaken")}, indent=2))

    errors = []
    if prefs.get("gryt.oldAppTaken") != "true":
        errors.append("The native app didn't finish taking the old app's data (gryt.oldAppTaken isn't set).")
    if servers != old["servers"]:
        errors.append(f"Server list changed: the React Native app had {old['servers']}, the native app has {servers}.")
    same = lambda ms: sorted((m["gryt_user_id"], m["server_user_id"]) for m in ms)
    if same(now) != same(old["members"]):
        errors.append(f"The server's members changed: before {same(old['members'])}, after {same(now)}. The phone joined as somebody new.")
    if not published:
        errors.append("The native app never published its DM key, so it can't be shown to be the same person.")
    for m in published:
        a, b = was[m["server_user_id"]]["binding"], m["binding"]
        for part, what in (("identity", "identity key"), ("dm", "DM key, derived from the seed"), ("scope", "DM key scope"), ("sub", "member id in the DM key binding")):
            if a[part] != b[part]:
                errors.append(f"{m['nickname']} ({m['server_user_id']}): {what} differs. Before {a[part]}, after {b[part]}.")
    if not errors:
        print(f"Same person: {len(now)} member(s), the same servers {servers}, and the same seed-derived DM key.")
    fail(errors)


if __name__ == "__main__":
    cmd, *args = sys.argv[1:]
    commands = {"before": before, "wait": wait, "after": after}
    if cmd not in commands:
        sys.exit(__doc__)
    commands[cmd](*args)
