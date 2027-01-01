#!/usr/bin/env python3
"""What the servers and the phone say about who the phone is, before and after the native app replaces the React Native one.
  check.py before <old app dir> <out.json> <server db>...
  check.py wait <before.json> <since, ISO UTC> <seconds> <server db>...
  check.py after <before.json> <since> <round> <old app dir> <gryt.xml> <server db>..."""
import base64
import hashlib
import json
import os
import shutil
import sqlite3
import sys
import tempfile
import time
import xml.etree.ElementTree as ET

OLD_FILES = ["databases/RKStorage", "shared_prefs/SecureStore.xml", "files/SQLite/gryt-archive.db"]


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
    rows = con.execute("SELECT gryt_user_id, server_user_id, nickname, dm_key_binding, last_seen FROM users ORDER BY created_at").fetchall()
    roles = {}
    for user, role in con.execute("SELECT server_user_id, role FROM roles ORDER BY role"):
        roles.setdefault(user, []).append(role)
    con.close()
    return {s: {"gryt_user_id": g, "nickname": n, "roles": roles.get(s, []), "binding": binding(b), "last_seen": seen} for g, s, n, b, seen in rows}


def servers_at(dbs):
    return {os.path.basename(os.path.dirname(os.path.abspath(db))): members(db) for db in dbs}


def raw(p):
    return hashlib.sha256(open(p, "rb").read()).hexdigest() if os.path.exists(p) else None


# A database's rows, read from a copy with its WAL, so the check doesn't change what it reads.
def rows(p):
    if not os.path.exists(p):
        return None
    with tempfile.TemporaryDirectory() as tmp:
        for part in ("", "-wal"):
            if os.path.exists(p + part):
                shutil.copy(p + part, os.path.join(tmp, "db" + part))
        con = sqlite3.connect(os.path.join(tmp, "db"))
        dump = "\n".join(con.iterdump())
        con.close()
    return hashlib.sha256(dump.encode()).hexdigest()


def hashes(old_dir):
    files = {f: (raw if f.endswith(".xml") else rows)(os.path.join(old_dir, f)) for f in OLD_FILES}
    return {"content": files, "bytes": {f + part: raw(os.path.join(old_dir, f + part)) for f in OLD_FILES for part in ("", "-wal")}}


def listed(servers):
    return [[s["host"], s.get("name") or s["host"]] for s in servers if s.get("host")]


def fail(errors, ok):
    for e in errors:
        print(f"::error::{e}")
    if not errors:
        print(ok)
    sys.exit(1 if errors else 0)


def before(old_dir, out, *dbs):
    con = sqlite3.connect(os.path.join(old_dir, "databases/RKStorage"))
    row = con.execute("SELECT value FROM catalystLocalStorage WHERE key = 'servers'").fetchone()
    con.close()
    seen = {"servers": listed(json.loads(row[0])) if row else [], "at": servers_at(dbs), "files": hashes(old_dir)}
    json.dump(seen, open(out, "w"), indent=2)
    print(json.dumps(seen, indent=2))
    errors = []
    if len(seen["servers"]) != len(dbs):
        errors.append(f"The React Native app has {len(seen['servers'])} servers saved, not {len(dbs)}.")
    for name, people in seen["at"].items():
        errors += [f"{name}: {m['nickname']} has no DM key on the server, so the seed can't be compared." for m in people.values() if not m["binding"]]
    if not seen["files"]["content"]["files/SQLite/gryt-archive.db"]:
        errors.append("The React Native app has no message archive.")
    fail(errors, "Read the React Native app and the servers.")


def reconnected(old, dbs, since):
    now = servers_at(dbs)
    return now, {name: [s for s, m in people.items() if s in old["at"][name] and m["last_seen"] > since] for name, people in now.items()}


def wait(before_json, since, seconds, *dbs):
    old = json.load(open(before_json))
    deadline = time.time() + int(seconds)
    while True:
        _, back = reconnected(old, dbs, since)
        if all(back.values()) or time.time() > deadline:
            break
        time.sleep(3)
    print(json.dumps(back))


def native_prefs(path):
    return {el.get("name"): el.text if el.tag == "string" else el.get("value") for el in ET.parse(path).getroot()}


def after(before_json, since, round, old_dir, prefs_xml, *dbs):
    old = json.load(open(before_json))
    now, back = reconnected(old, dbs, since)
    prefs = native_prefs(prefs_xml)
    servers = listed(json.loads(prefs.get("gryt.servers") or "[]"))
    print(json.dumps({"servers": servers, "at": now, "oldAppTaken": prefs.get("gryt.oldAppTaken"), "oldMessagesTaken": prefs.get("gryt.oldMessagesTaken")}, indent=2))

    errors = []
    for flag in ("gryt.oldAppTaken", "gryt.oldMessagesTaken"):
        if prefs.get(flag) != "true":
            errors.append(f"{flag} isn't set, so the native app didn't finish taking the old app's data.")
    if servers != old["servers"]:
        errors.append(f"Servers, their order or names changed: the React Native app had {old['servers']}, the native app has {servers}.")
    for name, people in now.items():
        was = old["at"][name]
        if sorted(people) != sorted(was):
            errors.append(f"{name}: members changed from {sorted(was)} to {sorted(people)}. The phone joined as somebody new.")
        if not back[name]:
            errors.append(f"{name}: no member it had before connected, so the phone isn't back as itself.")
        for s in set(people) & set(was):
            a, b = was[s], people[s]
            if a["gryt_user_id"] != b["gryt_user_id"] or a["roles"] != b["roles"]:
                errors.append(f"{name}: {s} was {a['gryt_user_id']} {a['roles']}, is {b['gryt_user_id']} {b['roles']}.")
            if a["binding"] and b["binding"]:
                for part, what in (("identity", "identity key"), ("dm", "DM key, derived from the seed"), ("scope", "DM key scope"), ("sub", "member id in the DM key binding")):
                    if a["binding"][part] != b["binding"][part]:
                        errors.append(f"{name}: {a['nickname']} ({s}): {what} differs. Before {a['binding'][part]}, after {b['binding'][part]}.")
            elif a["binding"]:
                errors.append(f"{name}: {a['nickname']} ({s}) lost its DM key on the server.")
        if round == "1" and not any(people[s]["binding"] and was[s]["binding"] and people[s]["binding"]["iat"] != was[s]["binding"]["iat"] for s in back[name]):
            errors.append(f"{name}: the native app didn't publish its DM key, so its seed can't be compared.")
    files = hashes(old_dir)
    changed = [f for f, h in files["content"].items() if h != old["files"]["content"][f]]
    if changed:
        errors.append(f"The old app's data changed: {changed}.")
    touched = [f for f, h in files["bytes"].items() if h != old["files"]["bytes"][f]]
    if touched:
        print(f"::warning::The old app's files were written to with the same rows: {touched}.")
    fail(errors, f"Same person on {len(now)} servers, same servers in the same order, and the old app's data untouched.")


if __name__ == "__main__":
    commands = {"before": before, "wait": wait, "after": after}
    if len(sys.argv) < 2 or sys.argv[1] not in commands:
        sys.exit(__doc__)
    commands[sys.argv[1]](*sys.argv[2:])
