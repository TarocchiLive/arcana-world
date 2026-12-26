package app

import (
	"slices"
	"testing"

	"arcana-world/internal/store"
	"arcana-world/internal/tts"
)

func TestOutputSelectionPreservesEmptyDisplaysAndOtherChannels(t *testing.T) {
	s, err := store.Open(t.TempDir(), store.Options{CredentialBackend: "memory"})
	if err != nil {
		t.Fatal(err)
	}
	cfg := s.Config()
	cfg.Overlay.Displays = []string{}
	cfg.Overlay.TextAlpha = 0
	cfg.OverlayDisabledEvents = []string{"follow", "unknown-event"}
	cfg.TTS, err = VoiceSettings(cfg.TTS, "kokoro", 0, map[string]map[string]string{
		"kokoro": {"voice": "0", "speed": "1.125"},
		"qwen":   {"language": " English "},
	})
	if err != nil {
		t.Fatal(err)
	}
	if err := SaveOutputs(s, cfg, []string{"chat"}, []string{"gift"}); err != nil {
		t.Fatal(err)
	}
	got, err := store.ReadConfig(s.Dir())
	if err != nil {
		t.Fatal(err)
	}
	if got.Overlay.Displays == nil || len(got.Overlay.Displays) != 0 || got.Overlay.TextAlpha != 0 || got.TTS.Volume != 0 {
		t.Fatal("explicitly hidden outputs reverted to default")
	}
	if !slices.Equal(got.OverlayDisabledEvents, []string{"chat", "unknown-event"}) || !slices.Equal(got.TTS.DisabledEvents, []string{"gift"}) {
		t.Fatal("lost a channel's event filter")
	}
	if got.TTS.Provider != "kokoro" || got.TTS.Values()["voice"] != "0" || got.TTS.Values()["speed"] != "1.125" || got.TTS.Providers["qwen"]["language"] != "English" {
		t.Fatal("lost provider-specific parameters")
	}
	cfg.Overlay.Width = 800
	if err := SaveOutputs(s, cfg, nil, []string{"gift", "gift"}); err == nil || s.Config().Overlay.Width != got.Overlay.Width {
		t.Fatal("invalid event selection partially committed")
	}
}

func TestVoiceDraftLeavesCurrentSettingsUntouched(t *testing.T) {
	current := tts.DefaultSettings()
	current.Provider = "kokoro"
	current.Providers["kokoro"] = map[string]string{"speed": "0.75"}
	original := current.Identity()
	for _, speed := range []string{"1.125", "NaN"} {
		draft, err := VoiceSettings(current, "kokoro", 50, map[string]map[string]string{
			"kokoro": {"speed": speed},
		})
		if speed == "1.125" && (err != nil || draft.Values()["speed"] != speed) {
			t.Fatalf("valid preview rejected: %v", err)
		}
		if speed == "NaN" && err == nil {
			t.Fatal("invalid preview accepted")
		}
		if current.Identity() != original {
			t.Fatal("preview changed the active configuration before saving")
		}
	}
}

func TestVoiceSettingsRejectsHiddenSecretsAndInvalidInactiveProvider(t *testing.T) {
	for _, fields := range []map[string]map[string]string{
		{"qwen": {"api_key": "credential"}},
		{"doubao": {"base_url": "https://name:password@example.org"}},
		{"piper": {"speed": "NaN"}},
		{"kokoro": {"voice": "103"}},
	} {
		if _, err := VoiceSettings(tts.DefaultSettings(), "edge", 50, fields); err == nil {
			t.Fatal("invalid public parameters were accepted for another provider")
		}
	}
}
