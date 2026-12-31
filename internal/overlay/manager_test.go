package overlay

import (
	"context"
	"errors"
	"fmt"
	"os"
	"strings"
	"testing"
	"time"

	"arcana-world/internal/ipc"
	"arcana-world/internal/ipc/wire"
	"arcana-world/internal/overlay/style"
)

// 让子进程完成握手后停止读取，模拟卡死的浮窗。
func TestMain(m *testing.M) {
	if len(os.Args) == 2 && os.Args[1] == "--managed" && os.Getenv("ARCANA_OVERLAY_TEST_MODE") == "stalled" {
		fmt.Fprintln(os.Stderr, stalledHost())
		os.Exit(1)
	}
	os.Exit(m.Run())
}

func stalledHost() error {
	write := func(frame *wire.OverlayFrame) error { return ipc.Write(os.Stdout, ipc.OverlayLimit, frame) }
	hello := ipc.Hello("overlay-gpui", snapshotCapability, dropCapability)
	if err := write(&wire.OverlayFrame{Body: &wire.OverlayFrame_Hello{Hello: hello}}); err != nil {
		return err
	}
	var frame wire.OverlayFrame
	if err := ipc.Read(os.Stdin, ipc.OverlayLimit, &frame); err != nil {
		return err
	}
	if err := write(&wire.OverlayFrame{Body: &wire.OverlayFrame_Ready{Ready: true}}); err != nil {
		return err
	}
	time.Sleep(10 * time.Second)
	return errors.New("stalled renderer was not terminated")
}

func TestManagerReapsChildThatStopsReading(t *testing.T) {
	t.Setenv("ARCANA_OVERLAY_TEST_MODE", "stalled")
	t.Setenv("GORACE", "atexit_sleep_ms=0")
	executable, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	options := Options{Executable: executable, Config: DefaultConfig(), StartupTimeout: 5 * time.Second, ShutdownTimeout: 500 * time.Millisecond}
	options.Config.Backend = style.BackendGPUI
	m, err := Start(t.Context(), options)
	if err != nil {
		t.Fatal(err)
	}
	defer m.Close()
	cfg := m.Snapshot()
	cfg.Text, cfg.TextRoles, cfg.ChatMessages = strings.Repeat("x", MaxTextBytes), "", nil
	if err := m.SetConfig(cfg); err != nil {
		t.Fatal(err)
	}
	select {
	case <-m.Done():
		if !errors.Is(m.Err(), context.DeadlineExceeded) {
			t.Fatalf("blocked write did not time out: %v", m.Err())
		}
	case <-time.After(5 * time.Second):
		t.Fatal("blocked writer prevented reaping the stalled child")
	}
}
