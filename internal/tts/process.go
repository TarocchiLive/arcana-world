package tts

import (
	"context"
	"errors"
	"fmt"
	"io"
	"os"
	"os/exec"
	"sync"
	"time"

	"arcana-world/internal/i18n"
	"arcana-world/internal/ipc"
	"arcana-world/internal/ipc/wire"
	"arcana-world/internal/process"
)

const (
	speechCapability = "speech-v1"
	speechLimit      = MaxAudioBytes + 4096
	eventLimit       = 4096
	helperWaitDelay  = 2 * time.Second
)

func resolveHelper() (string, error) {
	path, err := process.Resolve(process.Speech, "")
	if err == nil {
		return path, nil
	}
	if path == "" {
		return "", helperError(i18n.TTSHelperStopped)
	}
	return "", executableError(path, err)
}
func executableError(path string, err error) error {
	if errors.Is(err, os.ErrNotExist) {
		return fmt.Errorf(i18n.T(i18n.TTSHelperMissing), path)
	}
	return fmt.Errorf(i18n.T(i18n.TTSHelperUnusable), path)
}

type helperError i18n.Key

func (e helperError) Error() string { return i18n.T(i18n.Key(e)) }
func (e helperError) Is(target error) bool {
	return e == helperError(i18n.TTSHelperIncompatible) && target == ipc.ErrIncompatible
}

func speechError(code wire.TtsError) error {
	switch code {
	case wire.TtsError_TTS_ERROR_EMPTY:
		return helperError(i18n.TTSHelperAudioEmpty)
	case wire.TtsError_TTS_ERROR_LIMIT:
		return helperError(i18n.TTSHelperAudioLimit)
	case wire.TtsError_TTS_ERROR_FORMAT:
		return helperError(i18n.TTSHelperAudioFormat)
	case wire.TtsError_TTS_ERROR_DEVICE:
		return helperError(i18n.TTSHelperDevice)
	case wire.TtsError_TTS_ERROR_CANCELLED:
		return context.Canceled
	case wire.TtsError_TTS_ERROR_GPU:
		return helperError(i18n.TTSLocalGPUFailed)
	case wire.TtsError_TTS_ERROR_MODEL:
		return helperError(i18n.TTSModelIntegrity)
	case wire.TtsError_TTS_ERROR_SYNTHESIS:
		return helperError(i18n.TTSLocalFailed)
	case wire.TtsError_TTS_ERROR_INVALID:
		return ErrInvalidText
	default:
		return helperError(i18n.TTSHelperIncompatible)
	}
}

// gate 串行化管道操作。Close 可随时取消请求，且在收到终态或回收子进程后才返回。
type residentClient struct {
	gate    sync.Mutex
	mu      sync.Mutex
	closed  bool
	cancel  context.CancelFunc
	command func() *exec.Cmd
	worker  *process.Child
	seq     uint64
}

func newResidentClient(command func() *exec.Cmd) *residentClient {
	return &residentClient{command: command}
}

func (c *residentClient) start(ctx context.Context) error {
	if p := c.worker; p != nil {
		select {
		case <-p.Done:
			p.Out.Close()
			c.worker = nil
		default:
			return nil
		}
	}
	cmd := c.command()
	// 只接受结构化错误，禁止库日志中的输入文本进入宿主。
	cmd.Stderr = io.Discard
	p, err := process.Start(context.WithoutCancel(ctx), cmd)
	if err != nil {
		return executableError(cmd.Path, err)
	}
	c.worker = p
	var hello wire.Hello
	stop := context.AfterFunc(ctx, p.Kill)
	err = p.WithTimeout(10*time.Second, func() error { return ipc.Read(p.Out, eventLimit, &hello) })
	if !stop() {
		return ctx.Err()
	}
	if errors.Is(err, context.DeadlineExceeded) {
		return err
	}
	if err != nil || ipc.Check(&hello, "tts", speechCapability) != nil {
		return helperError(i18n.TTSHelperIncompatible)
	}
	p.Ready()
	return nil
}

// 仅在握手成功后准备请求，避免语音程序不可用时仍发起付费合成。
func (c *residentClient) request(ctx context.Context, prepare func(context.Context) (*wire.TtsRequest, error), playing func()) (*wire.TtsMeasurement, error) {
	c.gate.Lock()
	defer c.gate.Unlock()
	c.mu.Lock()
	if c.closed {
		c.mu.Unlock()
		return nil, ErrClosed
	}
	ctx, cancel := context.WithCancel(ctx)
	c.cancel = cancel
	c.mu.Unlock()
	defer func() { cancel(); c.mu.Lock(); c.cancel = nil; c.mu.Unlock() }()
	if err := ctx.Err(); err != nil {
		return nil, err
	}
	if err := c.start(ctx); err != nil {
		c.discard()
		return nil, err
	}
	req, err := prepare(ctx)
	if err != nil {
		// 尚未写入管道，在线合成失败不影响连接复用。
		return nil, err
	}
	if err := ctx.Err(); err != nil {
		return nil, err
	}
	c.seq++
	req.Id = c.seq
	p := c.worker
	interrupt := context.AfterFunc(ctx, p.Kill)
	err = p.WithTimeout(10*time.Second, func() error { return ipc.Write(p.In, speechLimit, req) })
	if !interrupt() {
		err = ctx.Err()
	}
	started := false
	if err == nil {
		var result *wire.TtsMeasurement
		var complete bool
		result, started, complete, err = receive(ctx, p, req, playing)
		if complete {
			return result, err
		}
	}
	c.discard()
	if ctx.Err() != nil {
		return nil, ctx.Err()
	}
	if errors.Is(err, context.DeadlineExceeded) || errors.Is(err, ipc.ErrIncompatible) {
		return nil, err
	}
	if !started && req.GetSpeak().GetGpu() {
		return nil, helperError(i18n.TTSLocalGPUFailed)
	}
	return nil, helperError(i18n.TTSHelperStopped)
}

// 握手中断、写入半帧或缺少终态时，回收进程后再允许下一条请求。
func (c *residentClient) discard() {
	if p := c.worker; p != nil {
		c.worker = nil
		p.Kill()
		_ = p.Wait()
		_ = p.Out.Close()
	}
}

// 发出取消后仍读到对应的终态；若设备或推理卡住，强制终止，绝不留下半帧。
func receive(parent context.Context, p *process.Child, req *wire.TtsRequest, playing func()) (measurement *wire.TtsMeasurement, started, complete bool, err error) {
	ctx, cancel := context.WithCancel(parent)
	defer cancel()
	timer := time.AfterFunc(120*time.Second, cancel)
	defer timer.Stop()
	finished := make(chan struct{})
	interrupted := make(chan struct{})
	stop := context.AfterFunc(ctx, func() {
		defer close(interrupted)
		_ = p.WithTimeout(750*time.Millisecond, func() error {
			if err := ipc.Write(p.In, eventLimit, &wire.TtsRequest{Id: req.Id, Command: &wire.TtsRequest_Cancel{Cancel: true}}); err != nil {
				p.Kill()
				return err
			}
			<-finished
			return nil
		})
	})
	defer func() {
		close(finished)
		if !stop() {
			<-interrupted
		}
		if parent.Err() != nil {
			err = parent.Err()
		} else if ctx.Err() != nil {
			err = context.DeadlineExceeded
		}
	}()
	for {
		var e wire.TtsEvent
		if err = ipc.Read(p.Out, eventLimit, &e); err != nil {
			return
		}
		if e.Id != req.Id {
			err = helperError(i18n.TTSHelperIncompatible)
			return
		}
		switch {
		case e.GetFailed() != wire.TtsError_TTS_ERROR_NONE:
			err = speechError(e.GetFailed())
			complete = !errors.Is(err, ipc.ErrIncompatible)
			return
		case req.GetSpeak().GetMeasureOnly() && e.GetMeasured() != nil:
			measurement = e.GetMeasured()
			complete = true
			return
		case !req.GetSpeak().GetMeasureOnly() && e.GetPlaying() && !started:
			started = true
			timer.Reset(130 * time.Second)
			if playing != nil {
				playing()
			}
		case e.GetCompleted() && started:
			complete = true
			return
		default:
			err = helperError(i18n.TTSHelperIncompatible)
			return
		}
	}
}

func (c *residentClient) Close() error {
	c.mu.Lock()
	c.closed = true
	if c.cancel != nil {
		c.cancel()
	}
	c.mu.Unlock()
	c.gate.Lock()
	defer c.gate.Unlock()
	p := c.worker
	if p == nil {
		return nil
	}
	c.worker = nil
	defer p.Out.Close()
	if err := p.Stop(helperWaitDelay); err != nil {
		return helperError(i18n.TTSHelperStopped)
	}
	return nil
}
