package overlay

import (
	"context"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"

	"arcana-world/internal/ipc"
	"arcana-world/internal/ipc/wire"
)

// 子进程运行真实管道宿主；只替换图形循环，避免单元测试依赖桌面。
func TestMain(m *testing.M) {
	if len(os.Args) == 2 && os.Args[1] == "--managed" && os.Getenv("ARCANA_OVERLAY_TEST_MODE") != "" {
		if err := testHost(); err != nil {
			fmt.Fprintln(os.Stderr, err)
			os.Exit(1)
		}
		os.Exit(0)
	}
	os.Exit(m.Run())
}
func testHost() error {
	mode := os.Getenv("ARCANA_OVERLAY_TEST_MODE")
	if mode == "drag" || mode == "stalled" {
		return testElegantHost(mode)
	}
	return Serve(context.Background(), os.Stdin, os.Stdout, func(ctx context.Context, _ Config, updates <-chan Config, ready func()) error {
		if path := os.Getenv("ARCANA_OVERLAY_TEST_MARKER"); path != "" {
			if err := os.WriteFile(path, []byte("entered"), 0600); err != nil {
				return err
			}
			defer os.WriteFile(path, []byte("exited"), 0600)
		}
		if mode == "stall-ready" {
			<-ctx.Done()
			return nil
		}
		ready()
		for {
			select {
			case <-ctx.Done():
				return nil
			case cfg, ok := <-updates:
				if cfg.Text == "disconnect" {
					os.Exit(0)
				}
				if !ok || cfg.Text == "stop" {
					return nil
				}
			}
		}
	})
}
func helperOptions(t *testing.T, mode string) Options {
	t.Helper()
	t.Setenv("ARCANA_OVERLAY_TEST_MODE", mode)
	t.Setenv("GORACE", "atexit_sleep_ms=0")
	executable, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	return Options{Executable: executable, Config: DefaultConfig(), StartupTimeout: 5 * time.Second, ShutdownTimeout: 500 * time.Millisecond}
}
func TestManagerNormalNativeStopAndConcurrentClose(t *testing.T) {
	options := helperOptions(t, "stop")
	manager, err := Start(context.Background(), options)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = manager.Close() })
	if err = manager.SetText("stop"); err != nil {
		t.Fatal(err)
	}
	select {
	case <-manager.Done():
	case <-time.After(5 * time.Second):
		t.Fatal("normal native exit did not stop manager")
	}
	if err = manager.Err(); err != nil {
		t.Fatalf("normal native exit reported as failure: %v", err)
	}
	var workers sync.WaitGroup
	for range 8 {
		workers.Add(1)
		go func() {
			defer workers.Done()
			if err := manager.Close(); err != nil {
				t.Error(err)
			}
		}()
	}
	workers.Wait()
	if err = manager.SetText("after close"); err == nil {
		t.Fatal("accepted update after close")
	}
}
func TestManagerCancellationBeforeNativeReady(t *testing.T) {
	options := helperOptions(t, "stall-ready")
	marker := filepath.Join(t.TempDir(), "host-entered")
	t.Setenv("ARCANA_OVERLAY_TEST_MARKER", marker)
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	finished := make(chan error, 1)
	go func() {
		manager, err := Start(ctx, options)
		if manager != nil {
			_ = manager.Close()
		}
		finished <- err
	}()
	deadline := time.Now().Add(5 * time.Second)
	for {
		if _, err := os.Stat(marker); err == nil {
			break
		}
		if time.Now().After(deadline) {
			t.Fatal("host did not enter native initialization")
		}
		time.Sleep(10 * time.Millisecond)
	}
	cancel()
	select {
	case err := <-finished:
		if !errors.Is(err, context.Canceled) {
			t.Fatalf("cancellation became transport error: %v", err)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("startup cancellation did not reap child")
	}
	if data, err := os.ReadFile(marker); err != nil || string(data) != "exited" {
		t.Fatalf("startup returned before the native loop exited: %q %v", data, err)
	}
}

func TestManagerRejectsWrongBackendBeforeRendering(t *testing.T) {
	options := helperOptions(t, "stop")
	options.Config.Backend = BackendGPUI
	marker := filepath.Join(t.TempDir(), "host-entered")
	t.Setenv("ARCANA_OVERLAY_TEST_MARKER", marker)
	manager, err := Start(context.Background(), options)
	if manager != nil {
		_ = manager.Close()
		t.Fatal("started an incompatible host")
	}
	if !errors.Is(err, ipc.ErrIncompatible) {
		t.Fatalf("wrong backend was not identified as incompatible: %v", err)
	}
	if _, statErr := os.Stat(marker); !errors.Is(statErr, os.ErrNotExist) {
		t.Fatalf("wrong backend entered rendering: %v", statErr)
	}
}

func TestManagerDetectsMissingStoppedEvent(t *testing.T) {
	m, err := Start(t.Context(), helperOptions(t, "stop"))
	if err != nil {
		t.Fatal(err)
	}
	defer m.Close()
	if err := m.SetText("disconnect"); err != nil {
		t.Fatal(err)
	}
	select {
	case <-m.Done():
		if !errors.Is(m.Err(), io.EOF) {
			t.Fatalf("silent process exit was not a protocol disconnect: %v", m.Err())
		}
	case <-time.After(5 * time.Second):
		t.Fatal("disconnected process was not reaped")
	}
}

func TestManagerTimesOutWaitingForReady(t *testing.T) {
	options := helperOptions(t, "stall-ready")
	options.StartupTimeout = 250 * time.Millisecond
	m, err := Start(t.Context(), options)
	if m != nil {
		_ = m.Close()
		t.Fatal("started a stalled renderer")
	}
	if !errors.Is(err, context.DeadlineExceeded) {
		t.Fatalf("expected startup timeout, got %v", err)
	}
}

func testElegantHost(mode string) error {
	write := func(frame *wire.OverlayFrame) error { return ipc.Write(os.Stdout, ipc.OverlayLimit, frame) }
	hello := ipc.Hello("overlay-gpui", "snapshot-v1", "drop-v1")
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
	if mode == "stalled" {
		// 窗口事件循环不再读取更新，也不会主动关闭管道。
		time.Sleep(10 * time.Second)
		return errors.New("stalled renderer was not terminated")
	}
	for frame.GetConfig().GetText() != "updated" {
		if err := ipc.Read(os.Stdin, ipc.OverlayLimit, &frame); err != nil {
			return err
		}
	}
	for _, id := range []uint64{1, frame.GetConfig().GetUnlockId()} {
		drop := &wire.OverlayDrop{Id: id, X: -10, Y: 20.5}
		if err := write(&wire.OverlayFrame{Body: &wire.OverlayFrame_Drop{Drop: drop}}); err != nil {
			return err
		}
	}
	return write(&wire.OverlayFrame{Body: &wire.OverlayFrame_Stopped{Stopped: true}})
}

func TestManagerReapsChildThatStopsReading(t *testing.T) {
	options := helperOptions(t, "stalled")
	options.Config.Backend = BackendGPUI
	m, err := Start(t.Context(), options)
	if err != nil {
		t.Fatal(err)
	}
	defer m.Close()
	if err := m.SetText(strings.Repeat("x", MaxTextBytes)); err != nil {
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

func TestManagerRetainsUnlockAndIgnoresStaleDrop(t *testing.T) {
	options := helperOptions(t, "drag")
	options.Config.Backend = BackendGPUI
	var moved []uint64
	options.Moved = func(id uint64, x, y float64) {
		if x != -10 || y != 20.5 {
			t.Errorf("wrong drop offsets %f, %f", x, y)
		}
		moved = append(moved, id)
	}
	m, err := Start(t.Context(), options)
	if err != nil {
		t.Fatal(err)
	}
	defer m.Close()
	if err := m.Unlock(2); err != nil {
		t.Fatal(err)
	}
	cfg := options.Config
	cfg.Text = "updated"
	if err := m.SetConfig(cfg); err != nil {
		t.Fatal(err)
	}
	select {
	case <-m.Done():
		if m.Err() != nil || len(moved) != 1 || moved[0] != 2 {
			t.Fatalf("unexpected drop acknowledgements %v, err %v", moved, m.Err())
		}
	case <-time.After(5 * time.Second):
		t.Fatal("drop acknowledgement did not arrive")
	}
}

func TestManagerBackendIsImmutable(t *testing.T) {
	options := helperOptions(t, "stop")
	manager, err := Start(context.Background(), options)
	if err != nil {
		t.Fatal(err)
	}
	defer manager.Close()
	next := manager.Snapshot()
	next.Backend = BackendGPUI
	if err := manager.SetConfig(next); err == nil {
		t.Fatal("accepted a backend change on a running host")
	}
	if manager.Snapshot().Backend != BackendNative {
		t.Fatal("rejected change modified the current backend")
	}
}
