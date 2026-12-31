package tts

import (
	"context"
	"errors"
	"sync"
	"time"
	"unicode/utf8"

	"arcana-world/internal/i18n"
	"arcana-world/internal/journal"
	"arcana-world/internal/tts/provider"
)

// logger 是 tts 包的调试日志记录器。
var logger = journal.Logger("tts")

type stopResult struct {
	done chan struct{}
	err  error
}

type Manager struct {
	mu          sync.Mutex
	ctx         context.Context
	voice       *Voice
	volume      uint32
	queue       []string
	head, count int
	state       Snapshot
	cancel      context.CancelFunc
	stopping    *stopResult
	closeErr    error
	wake        chan struct{}
	done        chan struct{}
}

func New(ctx context.Context, options Options) (*Manager, error) {
	if ctx == nil || options.Voice == nil || options.QueueCapacity < 0 {
		return nil, errors.New("tts: invalid options")
	}
	if err := ctx.Err(); err != nil {
		return nil, err
	}
	capacity := options.QueueCapacity
	if capacity == 0 {
		capacity = DefaultQueueCapacity
	}
	m := &Manager{
		ctx: ctx, voice: options.Voice, volume: options.Voice.volume,
		queue: make([]string, capacity), state: Snapshot{Phase: PhaseIdle},
		wake: make(chan struct{}, 1), done: make(chan struct{}),
	}
	// AfterFunc 避免额外创建生命周期协程，且绝不在持锁时等待。
	stop := context.AfterFunc(ctx, func() { m.Close() })
	go func() {
		defer stop()
		defer close(m.done)
		m.run()
		// 合成与播放均已退出，随后释放提供方资源，最后关闭 done。
		m.closeErr = errors.Join(m.closeErr, m.voice.Close())
		logger.Info("manager closed", "close_err", m.closeErr)
	}()
	logger.Info("manager started", "queue_capacity", capacity)
	return m, nil
}

// SetVolume 从下一句出队时生效，不中断合成或播放。
func (m *Manager) SetVolume(volume int) error {
	if err := provider.ValidateVolume(volume); err != nil {
		return err
	}
	m.mu.Lock()
	defer m.mu.Unlock()
	if m.state.Phase == PhaseClosed || m.ctx.Err() != nil {
		return ErrClosed
	}
	m.volume = uint32(volume)
	return nil
}

func (m *Manager) notify() {
	select {
	case m.wake <- struct{}{}:
	default:
	}
}
func (m *Manager) Enqueue(text string) error {
	m.mu.Lock()
	defer m.mu.Unlock()
	if m.ctx.Err() != nil {
		m.closeLocked()
	}
	if m.state.Phase == PhaseClosed {
		return ErrClosed
	}
	if m.state.Phase == PhaseStopping {
		return ErrStopping
	}
	text, err := validateText(text)
	if err != nil {
		return err
	}
	if m.count == len(m.queue) {
		m.state.Dropped++
		// 队列满时可能连续丢弃大量消息；只在累计数达到 2 的幂时记录，避免刷屏。
		if d := m.state.Dropped; d&(d-1) == 0 {
			logger.Warn("queue full, dropping text", "reason", "queue_full", "capacity", len(m.queue), "dropped_total", d)
		}
		return ErrQueueFull
	}
	m.queue[(m.head+m.count)%len(m.queue)] = text
	m.count++
	m.notify()
	return nil
}
func (m *Manager) clear() { clear(m.queue); m.head = 0; m.count = 0 }
func (m *Manager) Stop() error {
	m.mu.Lock()
	result := m.interruptLocked()
	closed := m.state.Phase == PhaseClosed
	m.mu.Unlock()
	if closed {
		<-m.done
		return m.closeErr
	}
	if result == nil {
		return nil
	}
	<-result.done
	return result.err
}

// Interrupt 同步丢弃队列，结束阶段由后台推进，避免终端事件循环等待音频设备。
func (m *Manager) Interrupt() {
	m.mu.Lock()
	defer m.mu.Unlock()
	m.interruptLocked()
}

func (m *Manager) interruptLocked() *stopResult {
	if m.ctx.Err() != nil {
		m.closeLocked()
	}
	if m.state.Phase == PhaseClosed || m.state.Phase == PhaseStopping {
		return m.stopping
	}
	if m.count > 0 {
		logger.Info("queue cleared", "reason", "stop", "discarded", m.count)
	}
	m.clear()
	if m.cancel == nil {
		return nil
	}
	logger.Info("stopping current utterance")
	m.state.Phase = PhaseStopping
	result := &stopResult{done: make(chan struct{})}
	m.stopping = result
	m.cancel()
	return result
}
func (m *Manager) Close() error {
	m.mu.Lock()
	m.closeLocked()
	m.mu.Unlock()
	<-m.done
	return m.closeErr
}

func (m *Manager) closeLocked() {
	if m.state.Phase != PhaseClosed {
		logger.Info("manager closing", "pending_discarded", m.count, "dropped_total", m.state.Dropped)
	}
	m.state.Phase = PhaseClosed
	m.clear()
	if m.cancel != nil {
		m.cancel()
	}
	m.notify()
}
func (m *Manager) Snapshot() Snapshot {
	m.mu.Lock()
	defer m.mu.Unlock()
	s := m.state
	s.Pending = m.count
	return s
}
func (m *Manager) Done() <-chan struct{} { return m.done }
func (m *Manager) run() {
	for {
		m.mu.Lock()
		if m.ctx.Err() != nil {
			m.closeLocked()
		}
		if m.state.Phase == PhaseClosed {
			m.mu.Unlock()
			return
		}
		if m.count == 0 {
			m.mu.Unlock()
			<-m.wake
			continue
		}
		text, volume := m.queue[m.head], m.volume
		m.queue[m.head] = ""
		m.head = (m.head + 1) % len(m.queue)
		m.count--
		ctx, cancel := context.WithCancel(m.ctx)
		m.cancel = cancel
		m.state.Phase = PhaseSynthesizing
		m.mu.Unlock()
		chars := utf8.RuneCountInString(text)
		started := time.Now()
		stage := "synthesize"
		_, err := m.voice.run(ctx, text, volume, false, func() {
			stage = "play"
			m.mu.Lock()
			if m.state.Phase == PhaseSynthesizing {
				m.state.Phase = PhasePlaying
			}
			m.mu.Unlock()
		})
		m.mu.Lock()
		if m.ctx.Err() != nil {
			m.closeLocked()
		}
		if err != nil && !cancellationOnly(err, ctx.Err()) {
			if errors.Is(err, context.DeadlineExceeded) {
				// 单次合成或播放超时；原始的 "context deadline exceeded" 对用户没有意义。
				err = errors.New(i18n.T(i18n.TTSTimeout))
			}
			m.state.LastError = err
			if m.stopping != nil {
				m.stopping.err = err
			}
			if m.state.Phase == PhaseClosed {
				m.closeErr = err
			}
			// 辅助进程错误只保留固定诊断类别，这里记录播报层面的结果。
			logger.Error("utterance failed", "stage", stage, "chars", chars, "elapsed", time.Since(started), "err", err)
		} else if err != nil {
			logger.Debug("utterance cancelled", "stage", stage, "chars", chars, "elapsed", time.Since(started))
		} else {
			logger.Debug("utterance played", "chars", chars, "elapsed", time.Since(started))
		}
		cancel()
		m.cancel = nil
		if m.stopping != nil {
			close(m.stopping.done)
			m.stopping = nil
		}
		if m.state.Phase != PhaseClosed {
			m.state.Phase = PhaseIdle
		}
		m.mu.Unlock()
	}
}

// 即使同时发生取消，合并后的清理失败也必须保留。
func cancellationOnly(err, cancellation error) bool {
	if cancellation == nil {
		return false
	}
	switch wrapped := err.(type) {
	case interface{ Unwrap() []error }:
		for _, child := range wrapped.Unwrap() {
			if !cancellationOnly(child, cancellation) {
				return false
			}
		}
		return errors.Is(err, cancellation)
	case interface{ Unwrap() error }:
		return cancellationOnly(wrapped.Unwrap(), cancellation)
	default:
		return errors.Is(err, cancellation)
	}
}
