# Prints every file under a config folder with its mode and contents, secrets and
# timestamps masked (set or empty), so two runs that generated different ones still compare.
import os, re, sys

root = sys.argv[1]
FIXTURE_TIME = "2026-11-01T10:00:00.5Z"  # what cases.sh writes, kept visible
mask = re.compile(r'("(?:jwtSecret|adminToken|createdAt|updatedAt|minioPassword)": ")([^"]*)"'
                  r'|^((?:JWT_SECRET|GRYT_ADMIN_TOKEN|S3_SECRET_ACCESS_KEY)=)(.*)$'
                  r'|((?:MINIO_ROOT_PASSWORD|S3_SECRET_ACCESS_KEY): ")([^"]*)"', re.M)

def masked(m):
    for i in (1, 3, 5):
        if m.group(i) is not None:
            value = m.group(i + 1)
            if value != FIXTURE_TIME:
                value = "<set>" if value else ""
            return m.group(i) + value + ('"' if i != 3 else "")

for dirpath, dirnames, filenames in sorted(os.walk(root)):
    dirnames.sort()
    rel = os.path.relpath(dirpath, root)
    print(f"{rel}/ {oct(os.stat(dirpath).st_mode & 0o777)}")
    for f in sorted(filenames):
        p = os.path.join(dirpath, f)
        print(f"--- {os.path.join(rel, f)} {oct(os.stat(p).st_mode & 0o777)}")
        print(mask.sub(masked, open(p, encoding="utf-8", errors="replace").read()))
