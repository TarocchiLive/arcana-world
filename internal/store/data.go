package store

import (
	"errors"
	"fmt"
	"os"
	"path"
	"strings"

	"arcana-world/internal/config"
	"arcana-world/internal/i18n"
	"arcana-world/internal/journal"
	"arcana-world/internal/tts"

	"github.com/zalando/go-keyring"
)

// ResetSettings 重置应用、浮层和语音偏好，保留凭据、OBS 连接设置、
// 启动界面偏好、账号选择、屏蔽词和历史记录。
func (s *Store) ResetSettings() (config.Config, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	c := clone(s.config)
	d := DefaultConfig()
	c.Proxy = d.Proxy
	c.Protocol = d.Protocol
	c.TUITheme = d.TUITheme
	c.GUITheme = d.GUITheme
	c.TUIMotionDisabled = d.TUIMotionDisabled
	c.TUICompactHeader = d.TUICompactHeader
	c.TUINotificationsWarningsOnly = d.TUINotificationsWarningsOnly
	c.UpdateCheckDisabled = d.UpdateCheckDisabled
	c.ExitOBSStopDisabled = d.ExitOBSStopDisabled
	c.ExitLiveStopDisabled = d.ExitLiveStopDisabled
	c.DanmakuLimit = d.DanmakuLimit
	c.DanmakuShowOther = d.DanmakuShowOther
	c.WebSocketEnabled = d.WebSocketEnabled
	c.WebSocketAddr = d.WebSocketAddr
	c.Overlay = d.Overlay
	c.OverlayDisabledEvents = d.OverlayDisabledEvents
	c.TTS = d.TTS
	if err := s.persist(c); err != nil {
		logger.Error("settings reset failed", "err", err)
		return config.Config{}, err
	}
	logger.Info("settings reset to defaults")
	s.config = c
	return s.overrides.Apply(c), nil
}

// FinishShutdown 在所有使用存储的组件退出后关闭日志。请求清除时，
// 只有前序清理和日志关闭均成功才删除数据，最后再释放目录锁。
func (s *Store) FinishShutdown(disk *journal.Log, shutdownErr error, clearData bool) error {
	if !clearData {
		return errors.Join(shutdownErr, disk.Close())
	}
	return disk.CloseWithFinalizer(func(logErr error) error {
		if err := errors.Join(shutdownErr, logErr); err != nil {
			return fmt.Errorf(i18n.T(i18n.TUISettingsClearDataShutdownFailed), err)
		}
		return s.clearData()
	})
}

// 调用方持有目录锁。一旦尝试清理就拒绝旧会话的写入；先删除凭据，
// 再删除文件，最后才删除重试需要的账号索引。
func (s *Store) clearData() error {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.closed = true
	// 在删除第一份凭据前发现已有的路径冲突。实际删除时仍须复查。
	if err := checkPaths.run(s.dir); err != nil {
		return fmt.Errorf(i18n.T(i18n.StoreClearNotStarted), err)
	}
	if err := s.clearCredentials(); err != nil {
		return err
	}
	if err := removePaths.run(s.dir); err != nil {
		logger.Error("clear data failed", "stage", "files", "dir", s.dir, "err", err)
		return fmt.Errorf(i18n.T(i18n.StoreClearDataFailed), err)
	}
	logger.Info("data cleared", "dir", s.dir, "accounts", len(s.config.Accounts), "backend", storageName(s.backend.Storage()))
	s.config = DefaultConfig()
	return nil
}

func (s *Store) clearCredentials() error {
	backend := s.backend
	if auto, ok := backend.(*automaticBackend); ok {
		selected, err := auto.backend()
		if err != nil {
			return fmt.Errorf(i18n.T(i18n.StoreClearNotStarted), secretError(i18n.T(i18n.StoreClearCredentials), err))
		}
		backend = selected
	}
	// 文件凭据由清单整份移除。先按正常读取规则检查，保留损坏的原件供恢复。
	if file, ok := backend.(*fileBackend); ok {
		if _, err := file.read(); err != nil && !errors.Is(err, keyring.ErrNotFound) {
			return fmt.Errorf(i18n.T(i18n.StoreClearNotStarted), secretError(i18n.T(i18n.StoreClearCredentials), err))
		}
		return nil
	}
	var failures []error
	deleteAccount := func(uid string) {
		if err := backend.Delete("account:" + uid); err != nil && !errors.Is(err, keyring.ErrNotFound) {
			s.credentialFailed("clear_delete_account", uid, err)
			failures = append(failures, secretError(i18n.T(i18n.StoreDeleteAccountCredentials), err))
		}
	}
	unlistedActiveUID := s.config.ActiveUID
	for _, a := range s.config.Accounts {
		deleteAccount(a.UID)
		if a.UID == unlistedActiveUID {
			unlistedActiveUID = ""
		}
	}
	// 损坏的账号索引仍可能通过 ActiveUID 标识一份凭据。
	if unlistedActiveUID != "" {
		deleteAccount(unlistedActiveUID)
	}
	if err := backend.Delete("obs-password"); err != nil && !errors.Is(err, keyring.ErrNotFound) {
		s.credentialFailed("clear_delete_obs_password", "", err)
		failures = append(failures, secretError(i18n.T(i18n.StoreDeleteObsPassword), err))
	}
	if err := backend.Delete("websocket-token"); err != nil && !errors.Is(err, keyring.ErrNotFound) {
		s.credentialFailed("clear_delete_websocket_token", "", err)
		failures = append(failures, secretError(i18n.T(i18n.StoreDeleteWebSocketToken), err))
	}
	for _, provider := range tts.Providers() {
		for _, field := range provider.Fields {
			if !field.Secret {
				continue
			}
			if err := backend.Delete(ttsSecretKey(provider.ID, field.ID)); err != nil && !errors.Is(err, keyring.ErrNotFound) {
				s.credentialFailed("clear_delete_tts_secret", "", err)
				failures = append(failures, secretError(i18n.T(i18n.TTSSecretDelete), err))
			}
		}
	}
	if err := errors.Join(failures...); err != nil {
		logger.Error("clear data aborted", "stage", "credentials", "failures", len(failures), "backend", storageName(backend.Storage()))
		return fmt.Errorf(i18n.T(i18n.StoreClearDataFailed), err)
	}
	return nil
}

type cleanupPass uint8

const (
	checkPaths cleanupPass = iota
	removePaths
)

// 两次遍历共用清单，预检只检查固定路径，不枚举临时文件。
func (pass cleanupPass) run(base string) error {
	info, err := os.Lstat(base)
	if errors.Is(err, os.ErrNotExist) {
		return nil
	}
	if err != nil {
		return err
	}
	if !info.IsDir() || info.Mode()&os.ModeSymlink != 0 {
		return errors.New(i18n.T(i18n.StoreConfigDirectoryRequired))
	}
	root, err := os.OpenRoot(base)
	if err != nil {
		return err
	}
	defer root.Close()
	opened, err := root.Stat(".")
	if err != nil {
		return err
	}
	if !os.SameFile(info, opened) {
		return errors.New(i18n.T(i18n.StoreConfigDirectoryRequired))
	}
	// Root 将所有路径解析限制在此目录内，包括并发替换符号链接的情况。
	// 删除末级符号链接只会删除链接本身，不会删除其目标。
	for _, child := range []struct {
		name   string
		files  []string
		prefix string
	}{
		{"credentials", []string{credentialFile}, ".secrets-"},
		{"danmaku", []string{"history.db"}, ""},
		// journal.lock 不含用户数据，必须保留同一锁文件，避免等待者锁住旧文件。
		{"logs", []string{"arcana-world.log"}, ".journal-"},
		{"templates", []string{"overlay.zh-CN.yaml", "overlay.en.yaml", "tts.zh-CN.yaml", "tts.en.yaml"}, ""},
	} {
		info, err := root.Lstat(child.name)
		if errors.Is(err, os.ErrNotExist) {
			continue
		}
		if err != nil {
			return err
		}
		if info.Mode()&os.ModeSymlink != 0 {
			if pass == removePaths {
				if err := root.Remove(child.name); err != nil {
					return err
				}
			}
			continue
		}
		if !info.IsDir() {
			return fmt.Errorf(i18n.T(i18n.StoreClearDirectoryRequired), child.name)
		}
		dir, err := root.OpenRoot(child.name)
		if err != nil {
			return err
		}
		err = pass.files(dir, child.name, child.files, child.prefix)
		closeErr := dir.Close()
		if err := errors.Join(err, closeErr); err != nil {
			return err
		}
	}
	if err := pass.file(root, "", deviceFile); err != nil {
		return err
	}
	// 在其他删除操作全部成功前保留 config.json，以保留重试所需的索引。
	if err := pass.files(root, "", nil, ".config-"); err != nil {
		return err
	}
	return pass.file(root, "", "config.json")
}

func (pass cleanupPass) files(root *os.Root, subdir string, files []string, prefix string) error {
	for _, name := range files {
		if err := pass.file(root, subdir, name); err != nil {
			return err
		}
	}
	if pass == checkPaths || prefix == "" {
		return nil
	}
	dir, err := root.Open(".")
	if err != nil {
		return err
	}
	entries, readErr := dir.ReadDir(-1)
	if err := errors.Join(readErr, dir.Close()); err != nil {
		return err
	}
	for _, entry := range entries {
		if strings.HasPrefix(entry.Name(), prefix) && !entry.IsDir() {
			if err := pass.file(root, subdir, entry.Name()); err != nil {
				return err
			}
		}
	}
	return nil
}

func (pass cleanupPass) file(root *os.Root, subdir, name string) error {
	info, err := root.Lstat(name)
	if errors.Is(err, os.ErrNotExist) {
		return nil
	}
	if err != nil {
		logger.Error("owned file stat failed", "dir", root.Name(), "file", name, "err", err)
		return err
	}
	if info.IsDir() {
		logger.Error("owned file is a directory", "dir", root.Name(), "file", name)
		return fmt.Errorf(i18n.T(i18n.StoreClearFileRequired), path.Join(subdir, name))
	}
	if pass == checkPaths {
		return nil
	}
	if err := root.Remove(name); err != nil {
		logger.Error("owned file remove failed", "dir", root.Name(), "file", name, "err", err)
		return err
	}
	logger.Info("owned file removed", "dir", root.Name(), "file", name)
	return nil
}
