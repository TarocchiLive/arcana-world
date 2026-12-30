package tts

import (
	"context"
	"errors"
	"fmt"
	"io"
	"net"
	"os"
	"os/exec"
	"runtime"
	"syscall"
	"testing"
	"time"

	"arcana-world/internal/ipc"
	"arcana-world/internal/ipc/wire"
)

func TestMain(m *testing.M) {
	if ready := os.Getenv("ARCANA_TTS_TEST_READY"); ready != "" {
		if err := ipc.Write(os.Stdout, eventLimit, ipc.Hello("tts", speechCapability)); err != nil {
			os.Exit(1)
		}
		for {
			var input wire.TtsRequest
			err := ipc.Read(os.Stdin, speechLimit, &input)
			if errors.Is(err, io.EOF) {
				os.Exit(0)
			}
			if err != nil {
				os.Exit(2)
			}
			if input.GetSpeak().GetText() == "wait" {
				conn, err := net.Dial("tcp", ready)
				if err != nil {
					os.Exit(2)
				}
				_, _ = io.Copy(io.Discard, conn)
				_ = conn.Close()
				os.Exit(0)
			}
			result := &wire.TtsMeasurement{Samples: uint32(os.Getpid())}
			if err := ipc.Write(os.Stdout, eventLimit, &wire.TtsEvent{Id: input.Id, Result: &wire.TtsEvent_Measured{Measured: result}}); err != nil {
				os.Exit(2)
			}
		}
	}
	os.Exit(m.Run())
}

func TestHelperCancellationReapsChild(t *testing.T) {
	executable, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	for _, deadline := range []bool{false, true} {
		t.Run(fmt.Sprint("deadline=", deadline), func(t *testing.T) {
			listener, err := net.Listen("tcp", "127.0.0.1:0")
			if err != nil {
				t.Fatal(err)
			}
			defer listener.Close()
			client := newResidentClient(func() *exec.Cmd {
				cmd := exec.Command(executable)
				cmd.Env = append(os.Environ(), "GORACE=atexit_sleep_ms=0", "ARCANA_TTS_TEST_READY="+listener.Addr().String())
				return cmd
			})
			t.Cleanup(func() { _ = client.Close() })
			request := func(ctx context.Context, text string) (uint32, error) {
				result, err := client.request(ctx, func(context.Context) (*wire.TtsRequest, error) {
					return &wire.TtsRequest{Command: &wire.TtsRequest_Speak{Speak: &wire.TtsSpeech{Text: text, MeasureOnly: true}}}, nil
				}, nil)
				return result.GetSamples(), err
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
			if err != nil || first == 0 || first != second {
				t.Fatalf("worker not reused: %d %d %v", first, second, err)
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
