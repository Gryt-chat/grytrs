package app

// Copied into internal/app by scripts/cli-parity/tui.sh, which diffs it against gryt-cli.
import (
	"fmt"
	"os"
	"path/filepath"
	"testing"

	tea "charm.land/bubbletea/v2"
	"github.com/Gryt-chat/cli/internal/config"
	"github.com/Gryt-chat/cli/internal/management"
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
	emit := func(name string, m Model) {
		fmt.Fprintf(f, "=== %s\n%s\n", name, m.View().Content)
	}
	n := 0
	base := func(beta bool) Model {
		n++
		dir := filepath.Join(os.Getenv("VIEW_ROOT"), fmt.Sprintf("g%d", n))
		_ = os.RemoveAll(dir)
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
	m = full(base(false))
	m.mode, m.selected = modeDetail, 0
	m.versions = map[string]string{"alpha": "1.2.0"}
	m.serverLatest = "v1.3.0"
	emit("detail-behind", m)
	m.serverLatest, m.publicIP, m.updateTag, m.err = "v1.2.0", "203.0.113.7", "v9.9.9", "boom"
	emit("detail-current-public", m)
	m.selected = 2
	emit("detail-bound", m)
	m.mode, m.selected, m.removeInput = modeRemove, 0, "alx"
	emit("remove-wrong", m)
	m.removeInput = "al"
	m.profiles = m.profiles[:1]
	emit("remove-last", m)
	m = full(base(false))
	m.mode = modeSettings
	emit("settings-reading", m)
	m.settingsErr, m.settingsErrKind = "The server is not answering.", management.ErrUnreachable
	emit("settings-unreachable", m)
	m.settingsErrKind = nil
	emit("settings-error", m)
	m.settingsErr = ""
	m.settings = &management.Settings{JoinPolicy: "invite", Discoverable: true, ProfanityMode: "censor"}
	m.settingsCursor, m.settingsBusy = 3, true
	emit("settings-rows", m)
	m.width, m.settingsCursor = 40, 1
	emit("settings-narrow", m)
	m = full(base(false))
	m.mode, m.wizard = modeWizard, newWizard(config.PortsInUse(m.profiles))
	emit("wizard-name", m)
	m.wizard.next()
	emit("wizard-error", m)
	m.wizard.update(tea.KeyPressMsg{Code: 'M', Text: "M"})
	m.wizard.update(tea.KeyPressMsg{Code: 'y', Text: "y"})
	m.wizard.update(tea.KeyPressMsg{Code: tea.KeyLeft})
	emit("wizard-typed", m)
	m.wizard.next()
	m.wizard.next()
	m.wizard.next()
	emit("wizard-security", m)
	m.wizard.update(tea.KeyPressMsg{Code: tea.KeyRight})
	emit("wizard-community", m)
	m.wizard.next()
	m.wizard.next()
	m.wizard.next()
	m.wizard.update(tea.KeyPressMsg{Code: tea.KeyDown})
	emit("wizard-reach", m)
	for i := 0; i < 10; i++ {
		m.wizard.update(tea.KeyPressMsg{Code: tea.KeyDown})
	}
	m.wizard.update(tea.KeyPressMsg{Code: ' ', Text: " "})
	m.wizard.next()
	emit("wizard-domain", m)
	for _, c := range "wss://x" {
		m.wizard.update(tea.KeyPressMsg{Code: c, Text: string(c)})
	}
	emit("wizard-complete", m)
	m.busy = true
	emit("wizard-saving", m)
	m.busy = false
	m.wizard.previous()
	emit("wizard-back", m)
	m.profiles[1].SFUWebSocketURL = "ws://localhost:5005,wss://b.example,wss://a.example"
	m.wizard = wizardFromProfile(m.profiles[1])
	m.wizard.step = 6
	emit("wizard-edit-reach", m)
	m.wizard.step = 7
	m.wizard.focus()
	emit("wizard-edit-domain", m)
	m.wizard.step = 0
	m.wizard.focus()
	emit("wizard-edit-name", m)
}
