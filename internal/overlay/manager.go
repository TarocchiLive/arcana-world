package overlay

import (
	"context"
	"errors"
	"fmt"
	"io"
	"math"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"
	"time"

	"arcana-world/internal/i18n"
	"arcana-world/internal/ipc"
	"arcana-world/internal/ipc/wire"
	"arcana-world/internal/journal"
	"arcana-world/internal/overlay/style"
	"arcana-world/internal/process"
)

const (
	defaultStartupTimeout  = 10 * time.Second
	defaultShutdownTimeout = 2 * time.Second
	defaultUpdateInterval  = time.Second / 60
	writeTimeout           = 2 * time.Second
)

var logger = journal.Logger("overlay")

// 提示与诊断分离，同时保留取消和超时的错误判定语义。
type operationError struct {
	key   i18n.Key
	cause error
}

func (e *operationError) Error() string {
	if errors.Is(e.cause, os.ErrNotExist) || errors.Is(e.cause, exec.ErrNotFound) {
		return i18n.T(i18n.OverlayMissing)
	}
	return i18n.T(e.key)
}
func (e *operationError) Unwrap() error { return e.cause }

// Options 控制独立浮层子进程及其有界通信生命周期。
type Options struct {
	Executable      string
	Config          Config
	StartupTimeout  time.Duration
	ShutdownTimeout time.Duration
	UpdateInterval  time.Duration
	Moved           func(id uint64, x, y float64)
	LoadAsset       func(context.Context, string) []byte
}

// Manager 保存最新完整快照；设置成功不表示窗口已经绘制。
type Manager struct {
	mu     sync.Mutex
	cfg    Config
	err    error
	closed bool
	done   chan struct{}
	dirty  chan struct{}
	cancel context.CancelFunc
}

func helperName(backend style.Backend) string {
	if backend == style.BackendGPUI {
		return process.Elegant
	}
	return process.Overlay
}

// BundledExecutablePath 按真实安装目录定位辅助程序，但不检查辅助程序是否存在。
func BundledExecutablePath(executable string, backend style.Backend) (string, error) {
	backend, err := backend.Normalize()
	if err != nil {
		return "", err
	}
	return process.Installed(executable, helperName(backend))
}

// ExplicitExecutablePath 保留命令行对 PATH 命令名、相对路径和符号链接的支持。
func ExplicitExecutablePath(name string) (string, error) {
	path, err := exec.LookPath(name)
	if err != nil {
		return "", err
	}
	path, err = process.Resolve("", path)
	if err != nil {
		return "", err
	}
	return filepath.EvalSymlinks(path)
}

func resolveHelper(backend style.Backend, explicit string) (string, error) {
	var path string
	var err error
	if explicit != "" {
		path, err = ExplicitExecutablePath(explicit)
	} else {
		path, err = process.Resolve(helperName(backend), "")
	}
	if err != nil {
		logger.Error("overlay helper resolve failed", "backend", backend, "executable", explicit, "path", path, "err", err)
		return "", fmt.Errorf("overlay: resolving %s helper: %w", backend, err)
	}
	return path, nil
}

// Start 只在辅助程序的身份、协议和能力均匹配且窗口首次绘制后返回。
func Start(ctx context.Context, options Options) (*Manager, error) {
	manager, err := start(ctx, options)
	if err != nil {
		key := i18n.OverlayStartupFailed
		if errors.Is(err, ipc.ErrIncompatible) {
			key = i18n.OverlayIncompatible
		}
		return nil, &operationError{key: key, cause: err}
	}
	return manager, nil
}

func start(ctx context.Context, options Options) (*Manager, error) {
	if err := ctx.Err(); err != nil {
		return nil, err
	}
	cfg, err := options.Config.Normalize()
	if err != nil {
		logger.Error("overlay config invalid", "op", "start", "err", err)
		return nil, err
	}
	if options.StartupTimeout == 0 {
		options.StartupTimeout = defaultStartupTimeout
	}
	if options.ShutdownTimeout == 0 {
		options.ShutdownTimeout = defaultShutdownTimeout
	}
	if options.UpdateInterval == 0 {
		options.UpdateInterval = defaultUpdateInterval
	}
	if options.StartupTimeout < 0 || options.ShutdownTimeout < 0 || options.UpdateInterval < 0 {
		return nil, errors.New("overlay: timeouts and update interval must be positive")
	}
	path, err := resolveHelper(cfg.Backend, options.Executable)
	if err != nil {
		return nil, err
	}
	cmd := exec.Command(path, "--managed")
	diagnostics := &process.Diagnostics{}
	cmd.Stderr, cmd.WaitDelay = diagnostics, options.ShutdownTimeout
	started := time.Now()
	// 取消时先关闭输入让渲染器自行清理；只有超过关闭期限才强杀。
	child, err := process.Start(context.WithoutCancel(ctx), cmd)
	if err != nil {
		logger.Error("overlay helper spawn failed", "backend", cfg.Backend, "executable", path, "err", err)
		return nil, err
	}
	stop := context.AfterFunc(ctx, func() {
		_ = child.Stop(options.ShutdownTimeout)
		_ = child.Out.Close()
	})
	err = child.WithTimeout(options.StartupTimeout, func() error { return handshake(child, cfg) })
	stopped := !stop()
	if ctx.Err() != nil {
		err = ctx.Err()
	}
	if err != nil {
		if !stopped {
			_ = child.Stop(options.ShutdownTimeout)
		}
		exitErr := child.Wait()
		_ = child.Out.Close()
		detail := diagnostics.String()
		logger.Error("overlay helper startup failed", "backend", cfg.Backend, "executable", path, "pid", cmd.Process.Pid, "elapsed", time.Since(started), "err", err, "exit", exitErr, "stderr", detail)
		if errors.Is(err, io.EOF) && strings.Contains(detail, "flag provided but not defined: -managed") {
			return nil, ipc.ErrIncompatible
		}
		return nil, err
	}
	child.Ready()
	logger.Info("overlay helper ready", "backend", cfg.Backend, "pid", cmd.Process.Pid, "elapsed", time.Since(started))
	managed, cancel := context.WithCancel(ctx)
	m := &Manager{cfg: cfg, done: make(chan struct{}), dirty: make(chan struct{}, 1), cancel: cancel}
	options.Config = cfg
	go m.manage(managed, child, options, diagnostics, cmd.Process.Pid)
	return m, nil
}

func handshake(child *process.Child, cfg Config) error {
	var frame wire.OverlayFrame
	if err := ipc.Read(child.Out, ipc.OverlayLimit, &frame); err != nil {
		return fmt.Errorf("overlay: reading hello: %w", err)
	}
	required := []string{snapshotCapability}
	if cfg.Backend == style.BackendGPUI {
		required = append(required, dropCapability)
	}
	if err := ipc.Check(frame.GetHello(), component(cfg.Backend), required...); err != nil {
		return err
	}
	if err := writeConfig(new(ipc.Encoder), child.In, cfg); err != nil {
		return fmt.Errorf("overlay: sending initial configuration: %w", err)
	}
	if err := ipc.Read(child.Out, ipc.OverlayLimit, &frame); err != nil {
		return fmt.Errorf("overlay: waiting for renderer readiness: %w", err)
	}
	if !frame.GetReady() {
		return fmt.Errorf("overlay: expected ready, got %T: %s", frame.Body, frame.GetError())
	}
	return nil
}

func (m *Manager) manage(ctx context.Context, child *process.Child, options Options, diagnostics *process.Diagnostics, pid int) {
	readDone, writeDone := make(chan struct{}), make(chan struct{})
	var readErr, writeErr error
	backend, moved := options.Config.Backend, options.Moved
	interval, grace := options.UpdateInterval, options.ShutdownTimeout
	var assets assetRequests
	if backend == style.BackendGPUI {
		assets.init(ctx, options.LoadAsset)
		assets.current.Store(options.Config.ChatMessages)
	}
	go func() {
		readErr = m.readEvents(child.Out, backend, moved, &assets)
		close(readDone)
	}()
	go func(last Config) {
		writeErr = m.writeUpdates(ctx, child, interval, last, &assets)
		close(writeDone)
	}(options.Config)
	var writeFailed bool
	select {
	case <-ctx.Done():
	case <-child.Done:
	case <-readDone:
	case <-writeDone:
		writeFailed = writeErr != nil
	}
	m.mu.Lock()
	m.closed = true
	m.mu.Unlock()
	requested := ctx.Err() != nil
	m.cancel()
	exitErr := child.Stop(grace)
	// 进程退出并不表示管道已经读空，不能丢失紧随 ready 的 stopped/error 尾帧。
	// 若第三方辅助程序把输出继承给了后代，也要限制排空的等待时间。
	timer := time.AfterFunc(grace, func() { _ = child.Out.Close() })
	<-readDone
	timer.Stop()
	_ = child.Out.Close()
	<-writeDone
	assets.work.Wait()
	var failure error
	if !requested {
		switch {
		case writeFailed || errors.Is(writeErr, context.DeadlineExceeded):
			failure = fmt.Errorf("overlay: updating renderer: %w", writeErr)
		case readErr != nil:
			failure = readErr
		case exitErr != nil:
			failure = fmt.Errorf("overlay: child exited unexpectedly: %w", exitErr)
		}
	}
	if failure != nil {
		logger.Error("overlay manager stopped", "pid", pid, "err", failure, "exit", exitErr, "stderr", diagnostics.String())
		failure = &operationError{key: i18n.OverlayRuntimeFailed, cause: failure}
	} else if exitErr != nil {
		logger.Warn("overlay helper exited during shutdown", "pid", pid, "err", exitErr, "stderr", diagnostics.String())
	}
	m.mu.Lock()
	m.err = failure
	m.mu.Unlock()
	close(m.done)
}

func (m *Manager) readEvents(r io.Reader, backend style.Backend, moved func(uint64, float64, float64), assets *assetRequests) error {
	var frame wire.OverlayFrame
	for {
		if err := ipc.Read(r, ipc.OverlayLimit, &frame); err != nil {
			return fmt.Errorf("overlay: reading renderer event: %w", err)
		}
		switch body := frame.Body.(type) {
		case *wire.OverlayFrame_RequestAsset:
			if backend != style.BackendGPUI || !assets.request(body.RequestAsset) {
				return errors.New("overlay: invalid asset request")
			}
		case *wire.OverlayFrame_Drop:
			d := body.Drop
			if backend != style.BackendGPUI || d.GetId() == 0 || math.IsNaN(d.X) || math.IsNaN(d.Y) || math.IsInf(d.X, 0) || math.IsInf(d.Y, 0) {
				return errors.New("overlay: invalid drop")
			}
			if moved != nil && d.Id == m.Snapshot().UnlockID {
				moved(d.Id, d.X, d.Y)
			}
		case *wire.OverlayFrame_Error:
			return fmt.Errorf("overlay: renderer error: %s", body.Error)
		case *wire.OverlayFrame_Stopped:
			if !body.Stopped {
				return errors.New("overlay: invalid stopped event")
			}
			return nil
		default:
			return fmt.Errorf("overlay: unexpected renderer event %T", body)
		}
	}
}

func (m *Manager) writeUpdates(ctx context.Context, child *process.Child, interval time.Duration, last Config, assets *assetRequests) error {
	var enc ipc.Encoder
	nextWrite := time.Now().Add(interval)
	var timer *time.Timer
	var due <-chan time.Time
	dirty := m.dirty
	for {
		select {
		case <-ctx.Done():
			if timer != nil {
				timer.Stop()
			}
			return nil
		case asset := <-assets.ready:
			// 素材与快照共用单写端；素材不覆盖快照，也不重新开始动画。
			frame := &wire.OverlayFrame{Body: &wire.OverlayFrame_Asset{Asset: asset}}
			if err := child.WithTimeout(writeTimeout, func() error { return enc.Write(child.In, ipc.OverlayLimit, frame) }); err != nil {
				return err
			}
			continue
		case <-dirty:
			// 限频期间仍需发送素材。仅暂停读取变更通知，到期时取最新快照。
			if delay := time.Until(nextWrite); delay > 0 {
				if timer == nil {
					timer = time.NewTimer(delay)
				} else {
					timer.Reset(delay)
				}
				due, dirty = timer.C, nil
				continue
			}
		case <-due:
			due, dirty = nil, m.dirty
		}
		cfg := m.Snapshot()
		if cfg.equal(last) {
			continue
		}
		if cfg.Backend == style.BackendGPUI {
			assets.current.Store(cfg.ChatMessages)
		}
		if err := child.WithTimeout(writeTimeout, func() error { return writeConfig(&enc, child.In, cfg) }); err != nil {
			return err
		}
		last = cfg
		nextWrite = time.Now().Add(interval)
	}
}

func (m *Manager) Done() <-chan struct{} { return m.done }
func (m *Manager) Err() error            { m.mu.Lock(); defer m.mu.Unlock(); return m.err }
func (m *Manager) Close() error {
	m.mu.Lock()
	m.closed = true
	m.mu.Unlock()
	m.cancel()
	<-m.done
	return m.Err()
}
