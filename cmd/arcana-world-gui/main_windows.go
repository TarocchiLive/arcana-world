// arcana-world-gui 供 Windows 用户双击打开图形界面，不显示控制台。
package main

import (
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"syscall"
	"time"

	"arcana-world/internal/i18n"

	"golang.org/x/sys/windows"
)

func main() {
	_ = i18n.SetLanguage("auto")
	os.Exit(run(os.Args[1:]))
}

func run(args []string) int {
	executable, err := os.Executable()
	if err != nil {
		showError(err.Error())
		return 1
	}
	var output tail
	// 最后设置 --gui，避免透传的 --gui=false 改为打开终端界面。
	command := exec.Command(filepath.Join(filepath.Dir(executable), "arcana-world.exe"), append(args, "--gui")...)
	command.Stderr = &output
	// 主程序是控制台程序，只阻止控制台弹出，不能隐藏随后创建的窗口。
	command.SysProcAttr = &syscall.SysProcAttr{CreationFlags: windows.CREATE_NO_WINDOW}
	// 辅助程序可能继承错误输出，主程序退出后不无限等待管道关闭。
	command.WaitDelay = time.Second
	if err := command.Start(); err != nil {
		showError(fmt.Sprintf(i18n.T(i18n.CLIGUILauncherFailed), err))
		return 1
	}
	_ = command.Wait()
	code := command.ProcessState.ExitCode()
	// 没有错误信息的非零退出来自注销或任务管理器，无需再弹窗。
	if message := strings.TrimSpace(strings.ToValidUTF8(string(output), "")); code != 0 && message != "" {
		showError(message)
	}
	return code
}

// tail 只保留末尾的错误输出，长时间运行时不累积辅助程序的日志。
type tail []byte

func (t *tail) Write(data []byte) (int, error) {
	const limit = 2048
	*t = append(*t, data[max(0, len(data)-limit):]...)
	if extra := len(*t) - limit; extra > 0 {
		*t = append((*t)[:0], (*t)[extra:]...)
	}
	return len(data), nil
}

func showError(message string) {
	text, err := windows.UTF16PtrFromString(message)
	if err != nil {
		return
	}
	title, _ := windows.UTF16PtrFromString("Arcana World")
	_, _ = windows.MessageBox(0, text, title, windows.MB_OK|windows.MB_ICONERROR|windows.MB_SETFOREGROUND)
}
