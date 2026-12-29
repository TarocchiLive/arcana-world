package overlay

import (
	"bytes"
	"context"
	"encoding/json"
	"io"
	"os"
	"reflect"
	"testing"
	"time"

	"arcana-world/internal/ipc"
	"arcana-world/internal/ipc/wire"
)

func TestServeControlEOFCancelsNative(t *testing.T) {
	input, parent, err := os.Pipe()
	if err != nil {
		t.Fatal(err)
	}
	defer parent.Close()
	output, host, err := os.Pipe()
	if err != nil {
		t.Fatal(err)
	}
	defer host.Close()
	defer output.Close()
	ctx, cancel := context.WithTimeout(t.Context(), 5*time.Second)
	defer cancel()
	stop := context.AfterFunc(ctx, func() { _ = output.Close() })
	defer stop()
	done := make(chan error, 1)
	go func() {
		done <- Serve(ctx, input, host, func(nativeCtx context.Context, cfg Config, updates <-chan Config, ready func()) error {
			if cfg.Displays != "[]" || cfg.Text != "initial native state" {
				t.Error("lost hidden display selection or initial text")
			}
			ready()
			<-nativeCtx.Done()
			return nil
		})
	}()
	var frame wire.OverlayFrame
	read := func() {
		t.Helper()
		if err := ipc.Read(output, ipc.OverlayLimit, &frame); err != nil {
			t.Fatal(err)
		}
	}
	read()
	if err := ipc.Check(frame.GetHello(), "overlay-native", "snapshot-v1"); err != nil {
		t.Fatal(err)
	}
	cfg := DefaultConfig()
	cfg.Text, cfg.Displays = "initial native state", "[]"
	if err := writeConfig(new(ipc.Encoder), parent, cfg); err != nil {
		t.Fatal(err)
	}
	read()
	if !frame.GetReady() {
		t.Fatalf("unexpected ready response %T", frame.Body)
	}
	if err := parent.Close(); err != nil {
		t.Fatal(err)
	}
	read()
	if !frame.GetStopped() {
		t.Fatalf("expected stopped on EOF, got %T", frame.Body)
	}
	select {
	case err := <-done:
		if err != nil {
			t.Fatal(err)
		}
	case <-ctx.Done():
		t.Fatal("control EOF did not stop native host")
	}
}

func TestNativeKeepsLatestPendingSnapshot(t *testing.T) {
	var frames bytes.Buffer
	cfg := DefaultConfig()
	for _, text := range []string{"initial", "superseded", "latest"} {
		cfg.Text = text
		if err := writeConfig(new(ipc.Encoder), &frames, cfg); err != nil {
			t.Fatal(err)
		}
	}
	initial, updates := make(chan Config, 1), make(chan Config, 1)
	if err := readConfigs(t.Context(), &frames, initial, updates); err != io.EOF {
		t.Fatal(err)
	}
	close(initial)
	close(updates)
	if (<-initial).Text != "initial" || (<-updates).Text != "latest" {
		t.Fatal("native host did not keep the initial and most recent frames")
	}
}

func TestElegantSnapshotOwnsChatSpansAndDisplaySelection(t *testing.T) {
	cfg := DefaultConfig()
	cfg.Backend, cfg.Displays = BackendGPUI, `["screen-a","screen-b"]`
	cfg.Text, cfg.TextRoles = "状态", "n"
	cfg.Elegant.ShowInTaskbar = true
	cfg.Elegant.AnimationDurationMS = 0
	messages := []ChatMessage{{
		Username: "桃", NameEnd: 3, RoomID: 42, Sequence: 7,
		Emotes: []Emote{{Start: 4, End: 7, URL: "https://example.org/heart"}},
	}}
	cfg.AppendChat("桃 [x]", "c", messages)
	messages[0].Emotes[0].URL = ""
	var stream bytes.Buffer
	if err := writeConfig(new(ipc.Encoder), &stream, cfg); err != nil {
		t.Fatal(err)
	}
	var frame wire.OverlayFrame
	if err := ipc.Read(&stream, ipc.OverlayLimit, &frame); err != nil {
		t.Fatal(err)
	}
	s := frame.GetConfig()
	if !s.GetExplicitDisplays() || !reflect.DeepEqual(s.Displays, []string{"screen-a", "screen-b"}) || !s.Elegant.GetShowInTaskbar() || s.Elegant.AnimationDurationMs != 0 {
		t.Fatalf("lost display or explicit appearance preferences: %v", s)
	}
	if s.Text != "状态\n\n桃 [x]" || s.TextRoles != "nnc" || len(s.ChatMessages) != 1 {
		t.Fatalf("invalid combined snapshot: %v", s)
	}
	m := s.ChatMessages[0]
	if m.Line != 2 || m.NameEnd != 3 || m.RoomId != 42 || m.Sequence != 7 || len(m.Emotes) != 1 || m.Emotes[0].Start != 4 || m.Emotes[0].End != 7 || m.Emotes[0].Url != "https://example.org/heart" {
		t.Fatalf("lost speaker identity, offset or emote: %v", m)
	}
}

func TestSettingsBackendDefaultsAndIsolation(t *testing.T) {
	var saved Settings
	if err := json.Unmarshal([]byte(`{"enabled":true,"text_alpha":0,"outline":false}`), &saved); err != nil {
		t.Fatal(err)
	}
	if saved.Backend != BackendNative || saved.Elegant != DefaultElegantAppearance() || saved.Elegant.ShowInTaskbar || saved.TextAlpha != 0 || saved.Outline {
		t.Fatalf("legacy settings lost defaults or explicit values: %+v", saved)
	}
	if err := json.Unmarshal([]byte(`{"backend":"qt","qt":{"show_in_taskbar":true,"gradient":false,"animation_enabled":false,"animation_duration_ms":0,"history_alpha":0,"line_spacing":0,"border_alpha":0,"shadow_strength":0}}`), &saved); err != nil {
		t.Fatal(err)
	}
	if saved.Backend != BackendGPUI {
		t.Fatalf("legacy overlay selected %q", saved.Backend)
	}
	appearance := saved.Elegant
	if !appearance.ShowInTaskbar || appearance.Gradient || appearance.AnimationEnabled || appearance.AnimationDurationMS != 0 || appearance.HistoryAlpha != 0 || appearance.LineSpacing != 0 || appearance.BorderAlpha != 0 || appearance.ShadowStrength != 0 {
		t.Fatalf("explicit appearance values replaced with defaults: %+v", appearance)
	}
	for _, backend := range []Backend{BackendNative, BackendGPUI} {
		saved.Backend = backend
		encoded, err := json.Marshal(saved)
		if err != nil {
			t.Fatal(err)
		}
		if bytes.Contains(encoded, []byte(`"qt"`)) || !bytes.Contains(encoded, []byte(`"elegant":`)) {
			t.Fatal("saved settings retained the old schema")
		}
		if err := json.Unmarshal(encoded, &saved); err != nil {
			t.Fatal(err)
		}
		if saved.Backend != backend || saved.Elegant != appearance {
			t.Fatal("switching backend lost its persisted appearance")
		}
		cfg := saved.Config("")
		encoded, err = json.Marshal(cfg)
		if err != nil {
			t.Fatal(err)
		}
		var decoded Config
		if err := json.Unmarshal(encoded, &decoded); err != nil {
			t.Fatal(err)
		}
		if decoded.Elegant != appearance {
			t.Fatal("config round trip lost its persisted appearance")
		}
	}
	for _, custom := range []bool{false, true} {
		previous := DefaultSettings()
		previous.Elegant.HistoryScale, previous.Elegant.LatestScale = .9, 1.05
		previous.Elegant.HistoryAlpha, previous.Elegant.Gradient = .55, true
		previous.Elegant.ShowInTaskbar = true
		previous.Elegant.AnimationDurationMS = 640
		if custom {
			previous.Elegant.HistoryAlpha = .8
		}
		encoded, err := json.Marshal(struct {
			Appearance ElegantAppearance `json:"qt"`
		}{previous.Elegant})
		if err != nil {
			t.Fatal(err)
		}
		if err := json.Unmarshal(encoded, &saved); err != nil {
			t.Fatal(err)
		}
		expected := previous
		if !custom {
			expected.Elegant.HistoryScale, expected.Elegant.LatestScale = 1, 1
			expected.Elegant.HistoryAlpha, expected.Elegant.Gradient = .95, false
		}
		if !reflect.DeepEqual(saved, expected) {
			t.Fatalf("appearance migration changed unrelated or custom settings: got %+v, want %+v", saved, expected)
		}
	}
	if err := json.Unmarshal([]byte(`{"qt":{"show_in_taskbar":true},"elegant":{"show_in_taskbar":false}}`), &saved); err != nil || saved.Elegant.ShowInTaskbar {
		t.Fatalf("legacy appearance overwrote the current preference: %v", err)
	}
	if err := json.Unmarshal([]byte(`{"backend":"unknown"}`), &saved); err == nil {
		t.Fatal("accepted unknown backend")
	}
}
