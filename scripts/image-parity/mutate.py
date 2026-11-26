# Flips, cuts and splices corpus files and feeds each to `reencode`; any exit other than 0/1 is a crash.
import os, random, subprocess, sys, collections
corpus, binary, n = sys.argv[1], sys.argv[2], int(sys.argv[3])
seeds = ["tiny.png", "wide.png", "anim.gif", "palette.png", "static.webp", "input.avif", "alpha.png", "anim.webp", "orient6.jpg", "png16.png", "lossless-alpha.webp", "gray.jpg"]
random.seed(7)
codes = collections.Counter()
tmp = os.path.join(os.path.dirname(corpus), "mut.bin")
for i in range(n):
    b = bytearray(open(os.path.join(corpus, random.choice(seeds)), "rb").read())
    for _ in range(random.randint(1, 8)):
        op = random.random()
        p = random.randrange(len(b))
        if op < 0.5: b[p] = random.randrange(256)
        elif op < 0.7: b[p:p + 4] = random.choice([b"\xff\xff\xff\xff", b"\x00\x00\x00\x00", b"\x7f\xff\xff\xff"])
        elif op < 0.85: del b[p:p + random.randint(1, 64)]
        else: b = b[:p]
        if not b: b = bytearray(b"\x00")
    open(tmp, "wb").write(b)
    with open(tmp, "rb") as f:
        r = subprocess.run([binary, "reencode", random.choice(["upload", "banner", "avatar", "emoji"])], pass_fds=(3,), stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, timeout=120, preexec_fn=lambda: os.dup2(f.fileno(), 3))
    codes[r.returncode] += 1
    if r.returncode not in (0, 1):
        crash = os.path.join(os.path.dirname(corpus), f"crash-{i}.bin"); open(crash, "wb").write(b)
        print("CRASH", r.returncode, crash, r.stderr[-300:])
print(dict(codes))
