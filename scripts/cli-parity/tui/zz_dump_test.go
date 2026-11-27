package app

// Copied into internal/app by scripts/cli-parity/tui.sh, which diffs it against gryt-cli.
import (
	"fmt"
	"os"
	"testing"

	"github.com/Gryt-chat/cli/internal/config"
	gruntime "github.com/Gryt-chat/cli/internal/runtime"
)

func dumpProfiles() []config.Profile {
	p := func(id, name, host string, port int, backend, sfu string) config.Profile {
		return config.Profile{ID: id, Name: name, Host: host, Port: port, Security: config.SecurityBalanced, StorageBackend: backend, SFUWebSocketURL: sfu}
	}
	return []config.Profile{
		p("alpha", "Alpha", "0.0.0.0", 5270, "filesystem", "ws://localhost:5005"),
		p("beta", "Beta with a rather long name indeed", "0.0.0.0", 5271, "shared", "ws://localhost:5005"),
		p("gamma", "Gamma", "127.0.0.1", 5272, "s3", ""),
	}
}

func TestZZDump(t *testing.T) {
	out := os.Getenv("VIEW_DUMP")
	if out == "" {
		t.Skip()
	}
	f, _ := os.Create(out)
	defer f.Close()
	emit := func(name string, m Model) { fmt.Fprintf(f, "=== %s\n%s\n", name, m.View().Content) }
	base := func(beta bool) Model {
		dir := t.TempDir()
		store := config.NewStore(dir)
		if beta {
			_ = store.SetChannel("beta")
		}
		m := New(store, &gruntime.Fake{}, "v0.1.0")
		m.width, m.height = 100, 30
		return m
	}
	full := func(m Model) Model {
		m.profiles = dumpProfiles()
		m.states = map[string]gruntime.State{"alpha": gruntime.StateRunning, "gamma": gruntime.StateUnknown}
		m.containers = map[string]bool{config.SFUContainer: true}
		m.sharedUp = true
		return m
	}
	emit("empty", base(false))
	m := full(base(false))
	emit("three", m)
	m.selected = 3
	emit("sfu-selected", m)
	m.selected = 4
	m.sharedUp = false
	emit("minio-selected-voice-down", m)
	m = full(base(true))
	m.selected = 1
	m.notice, m.err = "Started Beta", "docker compose: boom"
	m.updateTag = "v9.9.9"
	emit("beta-notice-err-update", m)
	m.updating = true
	m.working = map[string]bool{"beta": true}
	emit("updating-working", m)
	m = full(base(false))
	m.width, m.height = 60, 12
	m.selected = 2
	emit("narrow", m)
	m.width, m.height = 100, 30
	m.states["gamma"] = gruntime.StateUnhealthy
	emit("unhealthy", m)
	m.mode, m.logs = modeLogs, "line one\nline two"
	emit("logs", m)
	m.logs = ""
	emit("logs-empty", m)
	m.height = 8
	m.logs = "1\n2\n3\n4\n5\n6\n7"
	emit("logs-tail", m)
}
