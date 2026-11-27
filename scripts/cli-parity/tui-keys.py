# Drives a gryt binary's manager in a pty with the fake docker and records the docker calls,
# so the Go and Rust managers can be compared on what they run: tui-keys.py <bin> <cfg> <log>.
# A fourth argument replaces the keypresses: a Python list of (bytes, seconds to wait).
import os, pty, sys, time, select, struct, fcntl, termios

binary, cfg, log = sys.argv[1:4]
fake = os.path.join(os.path.dirname(os.path.abspath(__file__)), "fake")
keys = [(b"", 1.5), (b"s", 2.5), (b"j", 0.3), (b"s", 2.5), (b"k", 0.3), (b"r", 0.5), (b"l", 1.0), (b"\x1b", 0.5),
        (b"\r", 0.5), (b"\x1b", 0.5), (b"D", 0.3), (b"smoke", 0.3), (b"\r", 2.5), (b"q", 1.0)]
if len(sys.argv) > 4:
    keys = eval(sys.argv[4], {})  # the harness's own list, which may use + and *
pid, fd = pty.fork()
if pid == 0:
    os.environ.update(GRYT_CONFIG_DIR=cfg, PATH=fake + ":" + os.environ["PATH"], FAKE_DOCKER_LOG=log, TERM="xterm")
    os.execv(binary, [binary])
fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
for key, wait in keys:
    if key:
        os.write(fd, key)
    end = time.time() + wait
    while time.time() < end:
        if select.select([fd], [], [], 0.1)[0]:
            try:
                os.read(fd, 65536)
            except OSError:
                break
_, status = os.waitpid(pid, 0)
sys.exit(os.waitstatus_to_exitcode(status))
