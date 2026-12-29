package tts

import (
	"context"
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"net"
	"os"
	"os/exec"
	"runtime"
	"strings"
	"syscall"
	"testing"
	"time"

	"arcana-world/internal/i18n"
	"arcana-world/internal/ipc"
	"arcana-world/internal/tts/meloproto"
	"google.golang.org/protobuf/proto"
)

const helperMode = "ARCANA_TTS_TEST_HELPER"

func TestMain(m *testing.M) {
	switch mode := os.Getenv(helperMode); mode {
	case "old":
		os.Exit(2)
	case "version", "component", "capability":
		h := ipc.Hello(meloproto.Component, meloproto.Playback)
		switch mode {
		case "version":
			h.Version++
		case "component":
			h.Component = "other"
		case "capability":
			h.Capabilities = []string{meloproto.Synthesis}
		}
		payload, err := proto.Marshal(h)
		if err != nil || ipc.WriteFrame(os.Stdout, binary.LittleEndian, 1024, payload) != nil {
			os.Exit(1)
		}
		// 错误的助手即使随后给出正确就绪标识，也不能收到业务数据。
		if meloproto.Write(os.Stdout, []byte(meloproto.Playback)) != nil {
			os.Exit(1)
		}
		// 若宿主错误地发出了请求，则返回成功，测试必须能识别该违规行为。
		if _, err := meloproto.Read(os.Stdin, 64, nil); err == nil {
			_ = meloproto.Write(os.Stdout, []byte(meloproto.Played))
		}
		os.Exit(0)
	case "resident", "diagnostics", "after-hello":
		if err := meloproto.WriteHello(os.Stdout, meloproto.Playback); err != nil {
			os.Exit(1)
		}
		if mode == "after-hello" {
			os.Exit(2)
		}
		if err := meloproto.Write(os.Stdout, []byte(meloproto.Playback)); err != nil {
			os.Exit(2)
		}
		for {
			input, err := meloproto.Read(os.Stdin, 64, nil)
			if errors.Is(err, io.EOF) {
				if meloproto.Write(os.Stdout, []byte(meloproto.Stopped)) != nil {
					os.Exit(1)
				}
				os.Exit(0)
			}
			if err != nil {
				os.Exit(2)
			}
			if mode == "diagnostics" {
				fmt.Fprintln(os.Stderr, strings.Repeat("x", maxHelperDiagnosticBytes+1))
				fmt.Fprintf(os.Stderr, "audio: device: private info %s\n", input)
				_ = meloproto.Write(os.Stdout, []byte(meloproto.Failed))
				os.Exit(1)
			}
			if string(input) == "wait" {
				conn, err := net.Dial("tcp", os.Getenv("ARCANA_TTS_TEST_READY"))
				if err != nil {
					os.Exit(2)
				}
				_, _ = io.Copy(io.Discard, conn)
				_ = conn.Close()
				os.Exit(0)
			}
			if err := meloproto.Write(os.Stdout, []byte(fmt.Sprint(os.Getpid()))); err != nil {
				os.Exit(2)
			}
		}
	}
	os.Exit(m.Run())
}

func testExecutable(t *testing.T) string {
	t.Helper()
	executable, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	return executable
}
func fixtureEnv(mode string) []string {
	return append(withoutTestEnv(os.Environ()), helperMode+"="+mode, "GORACE=atexit_sleep_ms=0")
}
func withoutTestEnv(env []string) []string {
	result := make([]string, 0, len(env))
	for _, entry := range env {
		if !strings.HasPrefix(entry, helperMode+"=") {
			result = append(result, entry)
		}
	}
	return result
}

func TestHelperStartupErrors(t *testing.T) {
	executable := testExecutable(t)
	for _, tc := range []struct {
		mode string
		want i18n.Key
	}{
		{"old", i18n.TTSHelperIncompatible},
		{"version", i18n.TTSHelperIncompatible},
		{"component", i18n.TTSHelperIncompatible},
		{"capability", i18n.TTSHelperIncompatible},
		{"after-hello", i18n.TTSHelperStopped},
		{"diagnostics", i18n.TTSHelperDevice},
	} {
		t.Run(tc.mode, func(t *testing.T) {
			client := newResidentClient(meloproto.Playback, func() *exec.Cmd {
				cmd := exec.Command(executable)
				cmd.Env = fixtureEnv(tc.mode)
				return cmd
			})
			defer client.Close()
			ctx, cancel := context.WithTimeout(t.Context(), 5*time.Second)
			defer cancel()
			_, err := client.request(ctx, []byte("private message"), len(meloproto.Played), func(data []byte) bool { return string(data) == meloproto.Played })
			if err == nil || err.Error() != i18n.T(tc.want) || errors.Is(err, ipc.ErrIncompatible) != (tc.want == i18n.TTSHelperIncompatible) {
				t.Fatalf("got %v, want %s", err, i18n.T(tc.want))
			}
		})
	}
}

func TestHelperCancellationReapsChild(t *testing.T) {
	executable := testExecutable(t)
	for _, deadline := range []bool{false, true} {
		t.Run(fmt.Sprint("deadline=", deadline), func(t *testing.T) {
			listener, err := net.Listen("tcp", "127.0.0.1:0")
			if err != nil {
				t.Fatal(err)
			}
			defer listener.Close()
			client := newResidentClient(meloproto.Playback, func() *exec.Cmd {
				cmd := exec.Command(executable)
				cmd.Env = append(fixtureEnv("resident"), "ARCANA_TTS_TEST_READY="+listener.Addr().String())
				return cmd
			})
			t.Cleanup(func() { _ = client.Close() })
			request := func(ctx context.Context, text string) ([]byte, error) {
				return client.request(ctx, []byte(text), 64, nil)
			}
			first, err := request(context.Background(), "pid")
			if err != nil {
				t.Fatal(err)
			}
			worker := client.worker
			select {
			case <-worker.Done:
				t.Fatal("idle worker exited")
			case <-time.After(20 * time.Millisecond):
			}
			second, err := request(context.Background(), "pid")
			if err != nil || string(first) != string(second) {
				t.Fatalf("worker not reused: %q %q %v", first, second, err)
			}
			ctx, cancel := context.WithCancel(context.Background())
			want := context.Canceled
			if deadline {
				cancel()
				ctx, cancel = context.WithTimeout(context.Background(), 2*time.Second)
				want = context.DeadlineExceeded
			}
			defer cancel()
			result := make(chan error, 1)
			go func() {
				_, err := request(ctx, "wait")
				result <- err
			}()
			listener.(*net.TCPListener).SetDeadline(time.Now().Add(5 * time.Second))
			conn, err := listener.Accept()
			if err != nil {
				t.Fatal(err)
			}
			defer conn.Close()
			if !deadline {
				cancel()
			}
			select {
			case err := <-result:
				if !errors.Is(err, want) {
					t.Fatalf("got %v, want %v", err, want)
				}
			case <-time.After(5 * time.Second):
				t.Fatal("child not reaped")
			}
			conn.SetReadDeadline(time.Now().Add(time.Second))
			var b [1]byte
			// 终止进程可能重置 TCP 连接，而不是发送 FIN。
			// Winsock 的 WSAECONNRESET 与 Go 的通用 ECONNRESET 错误码不同。
			const wsaeconnreset = syscall.Errno(10054)
			n, err := conn.Read(b[:])
			reset := errors.Is(err, syscall.ECONNRESET) ||
				runtime.GOOS == "windows" && errors.Is(err, wsaeconnreset)
			if n != 0 || !errors.Is(err, io.EOF) && !reset {
				t.Fatalf("child connection still open: n=%d err=%v", n, err)
			}
			select {
			case <-worker.Done:
			default:
				t.Fatal("cancelled worker not reaped")
			}
			if _, err := request(context.Background(), "pid"); err != nil {
				t.Fatalf("restart after cancellation: %v", err)
			}
			worker = client.worker
			if err := client.Close(); err != nil {
				t.Fatal(err)
			}
			select {
			case <-worker.Done:
			default:
				t.Fatal("idle worker not reaped by Close")
			}
			if _, err := request(context.Background(), "pid"); !errors.Is(err, ErrClosed) {
				t.Fatalf("request after Close: %v", err)
			}
		})
	}
}
