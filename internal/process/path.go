package process

import (
	"os"
	"path/filepath"
	"runtime"

	"arcana-world/internal/helperpath"
)

const (
	GUI     = "arcana-world-gui"
	Overlay = "arcana-world-overlay"
	Elegant = "arcana-world-overlay-gpui"
	Speech  = "arcana-world-tts"
)

// Installed 只解析主程序的符号链接；保留辅助程序所属应用包路径。
func Installed(executable, name string) (string, error) {
	if runtime.GOOS == "darwin" {
		switch name {
		case GUI:
			name = filepath.Join("Arcana World.app", "Contents", "MacOS", name)
		case Elegant:
			name = filepath.Join("Arcana World Elegant Overlay.app", "Contents", "MacOS", name)
		}
	}
	return helperpath.Installed(executable, name)
}

// Resolve 检查随包或显式指定的路径。失败时保留路径供诊断。
func Resolve(name, explicit string) (string, error) {
	var path string
	var err error
	if explicit != "" {
		path, err = filepath.Abs(explicit)
	} else {
		var executable string
		executable, err = os.Executable()
		if err == nil {
			path, err = Installed(executable, name)
		}
	}
	if err != nil {
		return path, err
	}
	info, err := os.Stat(path)
	if err == nil && (!info.Mode().IsRegular() || runtime.GOOS != "windows" && info.Mode().Perm()&0111 == 0) {
		err = &os.PathError{Op: "execute", Path: path, Err: os.ErrPermission}
	}
	return path, err
}
