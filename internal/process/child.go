// Package process 统一管理辅助程序的管道、握手时限、取消和回收。
package process

import (
	"context"
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"sync"
	"time"

	"arcana-world/internal/journal"
)

var log = journal.Logger("process")

type State uint8

const (
	Handshaking State = iota
	Running
	Stopping
	Stopped
	Failed
)

// Child 独占一次启动。调用方读完最后一帧后关闭 Out；只有监视协程调用 cmd.Wait。
type Child struct {
	In, Out *os.File
	Done    <-chan struct{}
	cmd     *exec.Cmd
	mu      sync.Mutex
	state   State
	tree    tree
	err     error
}

func Start(ctx context.Context, cmd *exec.Cmd) (*Child, error) {
	if err := ctx.Err(); err != nil {
		return nil, err
	}
	if cmd.Process != nil || cmd.Stdin != nil || cmd.Stdout != nil {
		return nil, errors.New("process already started or pipes assigned")
	}
	// 自建管道避免 Wait 提前关闭仍有尾帧的 StdoutPipe。
	reader, in, err := os.Pipe()
	if err != nil {
		return nil, err
	}
	defer reader.Close()
	out, writer, err := os.Pipe()
	if err != nil {
		in.Close()
		return nil, err
	}
	defer writer.Close()
	cmd.Stdin, cmd.Stdout = reader, writer
	if cmd.Stderr == nil {
		cmd.Stderr = os.Stderr
	}
	if cmd.WaitDelay == 0 {
		cmd.WaitDelay = 2 * time.Second
	}
	done := make(chan struct{})
	p := &Child{In: in, Out: out, Done: done, cmd: cmd}
	if err := p.tree.start(cmd); err != nil {
		in.Close()
		out.Close()
		return nil, fmt.Errorf("start %s: %w", filepath.Base(cmd.Path), err)
	}
	name, pid, started := filepath.Base(cmd.Path), cmd.Process.Pid, time.Now()
	log.Info("helper started", "helper", name, "pid", pid)
	cancel := context.AfterFunc(ctx, p.Kill)
	go func() {
		err := cmd.Wait()
		cancel()
		p.mu.Lock()
		p.err = err
		requested := p.state == Stopping
		if err != nil && !requested {
			p.state = Failed
		} else {
			p.state = Stopped
		}
		p.tree.release()
		p.mu.Unlock()
		in.Close()
		log.Info("helper exited", "helper", name, "pid", pid, "code", cmd.ProcessState.ExitCode(), "elapsed", time.Since(started), "requested", requested, "err", err)
		close(done)
	}()
	return p, nil
}

func (p *Child) State() State { p.mu.Lock(); defer p.mu.Unlock(); return p.state }

func (p *Child) Ready() {
	p.mu.Lock()
	if p.state == Handshaking {
		p.state = Running
	}
	p.mu.Unlock()
}

// WithTimeout 由调用者同步执行读写；超时先终止进程，再解除管道阻塞。
func (p *Child) WithTimeout(timeout time.Duration, fn func() error) error {
	expired := make(chan struct{})
	timer := time.AfterFunc(timeout, func() {
		p.Kill()
		p.Out.Close()
		close(expired)
	})
	err := fn()
	if !timer.Stop() {
		<-expired
		return context.DeadlineExceeded
	}
	return err
}

func (p *Child) Wait() error { <-p.Done; return p.err }

func (p *Child) Kill() {
	p.mu.Lock()
	defer p.mu.Unlock()
	if p.state == Stopped || p.state == Failed {
		return
	}
	p.state = Stopping
	p.tree.kill(p.cmd.Process)
}

func (p *Child) Stop(grace time.Duration) error {
	p.mu.Lock()
	if p.state == Handshaking || p.state == Running {
		p.state = Stopping
	}
	p.mu.Unlock()
	// 先设时限，保证另一个协程卡在管道写入时 Close 也有界。
	timer := time.AfterFunc(grace, p.Kill)
	p.In.Close()
	err := p.Wait()
	timer.Stop()
	return err
}

// Retry 在同一轮故障中限制自动拉起次数；手动恢复或稳定运行后由业务方重置。
type Retry struct {
	Limit    int
	Delay    time.Duration
	attempts int
}

func (r *Retry) Reset() { r.attempts = 0 }
func (r *Retry) Next() <-chan time.Time {
	if r.attempts >= r.Limit {
		return nil
	}
	delay := r.Delay << min(r.attempts, 4)
	r.attempts++
	return time.After(delay)
}
