package tts

import (
	"context"
	"errors"
	"fmt"
	"io"
	"os"
	"os/exec"
	"strings"
	"sync"
	"time"

	"arcana-world/internal/i18n"
	"arcana-world/internal/ipc"
	"arcana-world/internal/process"
	"arcana-world/internal/tts/meloproto"
)

const (
	maxHelperDiagnosticBytes = 8 << 10
	helperWaitDelay          = 2 * time.Second
	helperHelloTimeout       = 10 * time.Second
)

func resolveHelper(explicit string) (string, error) {
	path, err := process.Resolve(process.Speech, explicit)
	if err == nil {
		return path, nil
	}
	logger.Error("speech helper resolution failed", "executable", path, "err", err)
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

// 只在展示时翻译；版本错误仍可由上层通过 errors.Is 识别。
type helperError i18n.Key

func (e helperError) Error() string { return i18n.T(i18n.Key(e)) }
func (e helperError) Is(target error) bool {
	return e == helperError(i18n.TTSHelperIncompatible) && target == ipc.ErrIncompatible
}

// helperDiagnosticCategories 把辅助进程 stderr 最后一行中允许进入返回错误的固定类别映射为界面文本。
// 错误和日志都不转发原文，原生库可能输出文本片段或代理凭据。
var helperDiagnosticCategories = []struct {
	prefix string
	key    i18n.Key
}{
	{"audio: empty input", i18n.TTSHelperAudioEmpty},
	{"audio: input produced no PCM", i18n.TTSHelperAudioEmpty},
	{"audio: input exceeds limit", i18n.TTSHelperAudioLimit},
	{"audio: decoded PCM exceeds 120 seconds", i18n.TTSHelperAudioLimit},
	{"audio: unsupported format", i18n.TTSHelperAudioFormat},
	{"audio: invalid MP3 stream", i18n.TTSHelperAudioFormat},
	{"audio: invalid WAV stream", i18n.TTSHelperAudioFormat},
	{"audio: unsupported WAV", i18n.TTSHelperAudioFormat},
	{"audio: invalid FLAC", i18n.TTSHelperAudioFormat},
	{"audio: unsupported FLAC", i18n.TTSHelperAudioFormat},
	{"audio: invalid Ogg Vorbis", i18n.TTSHelperAudioFormat},
	{"audio: unsupported sample rate or channel count", i18n.TTSHelperAudioFormat},
	{"audio: decode PCM", i18n.TTSHelperAudioFormat},
	{"audio: reading input failed", i18n.TTSHelperAudioFormat},
	{"audio: initialize device", i18n.TTSHelperDevice},
	{"audio: resume device", i18n.TTSHelperDevice},
	{"audio: device", i18n.TTSHelperDevice},
	{"audio: player", i18n.TTSHelperDevice},
}

// lastDiagnosticLine 返回 stderr 中最后一个非空行；辅助进程会先输出逐次重试的
// 细节行，最终的失败类别总是最后一行。
func lastDiagnosticLine(diagnostic string) string {
	diagnostic = strings.TrimSpace(diagnostic)
	if i := strings.LastIndexByte(diagnostic, '\n'); i >= 0 {
		diagnostic = strings.TrimSpace(diagnostic[i+1:])
	}
	return diagnostic
}

// helperFailureError 把辅助进程的失败转换为返回给用户的错误。
// 不转发任意 stderr 内容：后端可能在其中包含文本或代理凭据。
func helperFailureError(diagnostic string) error {
	last := lastDiagnosticLine(diagnostic)
	for _, category := range helperDiagnosticCategories {
		if strings.HasPrefix(last, category.prefix) {
			return helperError(category.key)
		}
	}
	return helperError(i18n.TTSHelperStopped)
}

// residentClient 串行访问常驻进程；关闭取消当前请求，并等待管道与进程全部回收。
type residentClient struct {
	gate   chan struct{}
	mu     sync.Mutex
	closed bool
	cancel context.CancelFunc

	capability string
	command    func() *exec.Cmd
	worker     *process.Child
	diagnostic process.Diagnostics
}

func newResidentClient(capability string, command func() *exec.Cmd) *residentClient {
	return &residentClient{gate: make(chan struct{}, 1), capability: capability, command: command,
		diagnostic: process.Diagnostics{Limit: maxHelperDiagnosticBytes}}
}

func (c *residentClient) request(ctx context.Context, input []byte, limit int, valid func([]byte) bool) ([]byte, error) {
	ctx, cancel := context.WithCancel(ctx)
	defer cancel()
	select {
	case c.gate <- struct{}{}:
	case <-ctx.Done():
		return nil, ctx.Err()
	}
	defer func() { <-c.gate }()
	c.mu.Lock()
	if c.closed {
		c.mu.Unlock()
		return nil, ErrClosed
	}
	c.cancel = cancel
	c.mu.Unlock()
	defer func() { c.mu.Lock(); c.cancel = nil; c.mu.Unlock() }()
	if err := ctx.Err(); err != nil {
		return nil, err
	}
	if c.worker != nil {
		select {
		case <-c.worker.Done:
			_ = c.worker.Out.Close()
			c.worker = nil
		default:
		}
	}
	starting := c.worker == nil
	if starting {
		cmd := c.command()
		c.diagnostic.Reset()
		cmd.Stderr = &c.diagnostic
		// 常驻进程跨请求复用；本次请求结束时的 cancel 不能连带关闭空闲进程。
		child, err := process.Start(context.WithoutCancel(ctx), cmd)
		if err != nil {
			logger.Error("speech helper start failed", "executable", cmd.Path, "err", err)
			return nil, executableError(cmd.Path, err)
		}
		c.worker = child
	}
	p := c.worker
	// 中断阻塞的读写，不让下次请求读到上次的回复或半帧。
	stop := context.AfterFunc(ctx, func() {
		p.Kill()
		_ = p.Out.Close()
	})
	stage := "hello"
	var err error
	if starting {
		err = p.WithTimeout(helperHelloTimeout, func() error {
			if err := meloproto.CheckHello(p.Out, c.capability); err != nil {
				return err
			}
			stage = "ready"
			if c.capability == meloproto.Playback {
				// 播放器在首个请求时才打开设备，应当立即就绪。
				return expectControl(p.Out, c.capability)
			}
			return nil
		})
		if err == nil && c.capability == meloproto.Synthesis {
			// 大模型加载耗时计入用户配置的合成时限，不受短握手时限约束。
			err = expectControl(p.Out, c.capability)
		}
		if err == nil {
			p.Ready()
		}
	}
	var data []byte
	if err == nil && ctx.Err() == nil {
		stage = "request"
		err = meloproto.Write(p.In, input)
		if err == nil {
			data, err = meloproto.Read(p.Out, limit, nil)
		}
		if err == nil && valid != nil && !valid(data) {
			err = errors.New("invalid speech helper response")
		}
	}
	if err == nil && stop() && ctx.Err() == nil {
		return data, nil
	}
	c.worker = nil
	defer p.Out.Close()
	defer stop()
	// 进程可能刚送出错误帧或关闭 stdout，先等它写完最后的诊断和退出码。
	// 回收期间若被取消，仍由上面的回调立即打断等待。
	if ctx.Err() != nil {
		p.Kill()
	}
	waitErr := p.Stop(helperWaitDelay)
	if ctxErr := ctx.Err(); ctxErr != nil {
		return nil, ctxErr
	}
	var exit *exec.ExitError
	switch {
	case errors.Is(err, context.DeadlineExceeded):
		return nil, err
	case errors.Is(err, ipc.ErrIncompatible), stage == "hello" && errors.As(waitErr, &exit) && exit.ExitCode() == 2:
		// 不认识 --managed 的旧版程序在握手前以参数错误退出。
		err = helperError(i18n.TTSHelperIncompatible)
	default:
		err = helperFailureError(c.diagnostic.String())
	}
	logger.Error("speech helper failed", "capability", c.capability, "stage", stage, "err", err)
	return nil, err
}

func expectControl(r io.Reader, want string) error {
	data, err := meloproto.Read(r, len(want), nil)
	if err != nil {
		return err
	}
	if string(data) == meloproto.Failed {
		return errors.New("speech helper reported failure")
	}
	if string(data) != want {
		return ipc.ErrIncompatible
	}
	return nil
}

func (c *residentClient) Close() error {
	c.mu.Lock()
	c.closed = true
	if c.cancel != nil {
		c.cancel()
	}
	c.mu.Unlock()
	c.gate <- struct{}{}
	defer func() { <-c.gate }()
	p := c.worker
	if p == nil {
		return nil
	}
	c.worker = nil
	defer p.Out.Close()
	// 空闲关闭送 EOF，给原生模型和播放设备保留析构机会。短尾帧在 Wait 后仍可读。
	if err := p.Stop(helperWaitDelay); err != nil {
		return helperFailureError(c.diagnostic.String())
	}
	if err := p.WithTimeout(helperWaitDelay, func() error { return expectControl(p.Out, meloproto.Stopped) }); err != nil {
		return helperFailureError(c.diagnostic.String())
	}
	return nil
}
