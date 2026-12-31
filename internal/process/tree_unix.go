//go:build unix

package process

import (
	"os"
	"os/exec"
	"syscall"
)

type tree struct{ group int }

func (t *tree) start(cmd *exec.Cmd) error {
	if cmd.SysProcAttr == nil {
		cmd.SysProcAttr = &syscall.SysProcAttr{}
	}
	cmd.SysProcAttr.Setpgid = true
	cmd.SysProcAttr.Pgid = 0
	if err := cmd.Start(); err != nil {
		return err
	}
	t.group = cmd.Process.Pid
	return nil
}

func (tree) kill(p *os.Process) {
	// 独立进程组使强制终止也能覆盖继承管道的后代。
	if err := syscall.Kill(-p.Pid, syscall.SIGKILL); err != nil {
		_ = p.Kill()
	}
}

func (t tree) release() {
	// 主辅助程序已退出，清理仍占用输出管道的同组后代。
	_ = syscall.Kill(-t.group, syscall.SIGKILL)
}
