package overlay

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os/exec"
	"strings"
	"time"
	"unicode/utf8"

	"arcana-world/internal/i18n"
	"arcana-world/internal/process"
)

// Display 是原生后端返回的稳定标识和用户可见名称。Selected 反映查询时的配置。
type Display struct {
	ID       string `json:"id"`
	Name     string `json:"name"`
	Selected bool   `json:"selected"`
}

// ListDisplays 通过独立 helper 枚举原生输出，不把 GUI 库链接进 TUI。
// Options.Config 仅使用显示器选择字段；零值表示旧版默认输出。
func ListDisplays(ctx context.Context, options Options) (result []Display, resultErr error) {
	defer func() {
		if resultErr != nil {
			resultErr = &operationError{key: i18n.OverlayDisplaysFailed, cause: resultErr}
		}
	}()
	if err := ctx.Err(); err != nil {
		return nil, err
	}
	if options.StartupTimeout == 0 {
		options.StartupTimeout = defaultStartupTimeout
	}
	if options.StartupTimeout < 0 {
		logger.Error("overlay options invalid", "op", "list_displays", "startup_timeout", options.StartupTimeout)
		return nil, errors.New("overlay: startup timeout must be positive")
	}
	cfg := DefaultConfig()
	cfg.Backend = options.Config.Backend
	cfg.DisplayID, cfg.Output, cfg.Displays = options.Config.DisplayID, options.Config.Output, options.Config.Displays
	cfg, err := cfg.Normalize()
	if err != nil {
		logger.Error("overlay config invalid", "op", "list_displays", "err", err)
		return nil, err
	}
	path, err := resolveHelper(cfg.Backend, options.Executable)
	if err != nil {
		return nil, err
	}
	ctx, cancel := context.WithTimeout(ctx, options.StartupTimeout)
	defer cancel()
	cmd := exec.Command(path, "--list-displays", "--display-config-stdin")
	diagnostics := &process.Diagnostics{}
	cmd.Stderr = diagnostics
	started := time.Now()
	stdout, err := enumerateDisplays(ctx, cmd, cfg)
	if err != nil {
		attrs := []any{"backend", cfg.Backend, "executable", path, "elapsed", time.Since(started), "err", err}
		if cmd.ProcessState != nil {
			attrs = append(attrs, "exit_code", cmd.ProcessState.ExitCode(), "status", cmd.ProcessState.String())
		}
		if text := diagnostics.String(); text != "" {
			attrs = append(attrs, "stderr", text)
		}
		if ctx.Err() != nil {
			attrs = append(attrs, "ctx_err", ctx.Err())
			logger.Error("overlay display enumeration aborted", attrs...)
			return nil, ctx.Err()
		}
		logger.Error("overlay display enumeration failed", attrs...)
		return nil, err
	}
	var displays []Display
	if err := json.Unmarshal(stdout, &displays); err != nil {
		logger.Error("overlay display enumeration invalid", "reason", "malformed json", "backend", cfg.Backend, "bytes", len(stdout), "stderr", diagnostics.String(), "err", err)
		return nil, fmt.Errorf("overlay: invalid display enumeration: %w", err)
	}
	if len(displays) > 128 {
		logger.Error("overlay display enumeration invalid", "reason", "too many outputs", "backend", cfg.Backend, "count", len(displays))
		return nil, errors.New("overlay: display enumeration exceeds 128 outputs")
	}
	seen := make(map[string]struct{}, len(displays))
	for _, display := range displays {
		if display.ID == "" || len(display.ID) > 512 || strings.ContainsRune(display.ID, '\x00') || !utf8.ValidString(display.ID) || display.Name == "" || len(display.Name) > 4096 || strings.ContainsRune(display.Name, '\x00') || !utf8.ValidString(display.Name) {
			logger.Error("overlay display enumeration invalid", "reason", "invalid id or name", "backend", cfg.Backend, "id_len", len(display.ID), "name_len", len(display.Name))
			return nil, errors.New("overlay: invalid display ID or name")
		}
		if _, duplicate := seen[display.ID]; duplicate {
			logger.Error("overlay display enumeration invalid", "reason", "duplicate id", "backend", cfg.Backend, "id", display.ID)
			return nil, errors.New("overlay: duplicate display ID")
		}
		seen[display.ID] = struct{}{}
	}
	logger.Debug("overlay displays listed", "backend", cfg.Backend, "count", len(displays), "elapsed", time.Since(started))
	return displays, nil
}

// 枚举沿用独立 CLI 的 JSON 格式，输入 EOF 是选择配置的结束标记。
func enumerateDisplays(ctx context.Context, cmd *exec.Cmd, cfg Config) ([]byte, error) {
	child, err := process.Start(ctx, cmd)
	if err != nil {
		return nil, err
	}
	defer child.Out.Close()
	stop := context.AfterFunc(ctx, func() { _ = child.Out.Close() })
	defer stop()
	err = json.NewEncoder(child.In).Encode(cfg)
	_ = child.In.Close()
	var output []byte
	if err == nil {
		const limit = 256 << 10
		output, err = io.ReadAll(io.LimitReader(child.Out, limit+1))
		if len(output) > limit {
			err = errors.New("overlay: display enumeration exceeds 256 KiB")
		}
	}
	if err != nil {
		child.Kill()
	}
	return output, errors.Join(err, child.Wait())
}
