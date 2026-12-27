package store

import (
	"os"
	"path/filepath"
	"sync/atomic"

	"github.com/zalando/go-keyring"
)

// StorageKind 标识当前选中的凭据存储类型。
type StorageKind uint8

const (
	StorageUnknown StorageKind = iota
	StorageSystem
	StorageFile
	StorageMemory
)

type memoryBackend map[string]string

func (b memoryBackend) Get(key string) (string, error) {
	value, ok := b[key]
	if !ok {
		return "", keyring.ErrNotFound
	}
	return value, nil
}

func (b memoryBackend) Set(key, value string) error {
	b[key] = value
	return nil
}

func (b memoryBackend) Delete(key string) error {
	if _, ok := b[key]; !ok {
		return keyring.ErrNotFound
	}
	delete(b, key)
	return nil
}

func (memoryBackend) Storage() StorageKind { return StorageMemory }

// automaticBackend 在进程内只选择一次后端；已有凭据文件时继续使用文件，
// 避免重启后因密钥环恢复而无法读取原有凭据。
type automaticBackend struct {
	dir        string
	system     Backend
	selected   Backend
	probe      func() (bool, error)
	fileNotice atomic.Bool
}

func (b *automaticBackend) backend() (Backend, error) {
	if b.selected != nil {
		return b.selected, nil
	}
	path := filepath.Join(b.dir, "credentials", credentialFile)
	_, err := os.Lstat(path)
	if err == nil {
		b.selected = newFileBackend(b.dir)
		b.fileNotice.Store(true)
		logger.Info("credential backend selected", "requested", "auto", "chosen", "file", "reason", "existing credential file", "path", path)
		return b.selected, nil
	}
	if !os.IsNotExist(err) {
		logger.Error("credential file stat failed", "requested", "auto", "path", path, "err", err)
		return nil, err
	}
	missing, err := b.probe()
	if err != nil {
		logger.Error("credential backend selection failed", "requested", "auto", "err", err)
		return nil, err
	}
	if missing {
		b.selected = newFileBackend(b.dir)
		b.fileNotice.Store(true)
		logger.Warn("credential backend fell back to file", "requested", "auto", "chosen", "file", "reason", "system keyring missing")
	} else {
		b.selected = b.system
		logger.Info("credential backend selected", "requested", "auto", "chosen", "system")
	}
	return b.selected, nil
}

func (b *automaticBackend) Get(key string) (string, error) {
	backend, err := b.backend()
	if err != nil {
		return "", err
	}
	return backend.Get(key)
}

func (b *automaticBackend) Set(key, value string) error {
	backend, err := b.backend()
	if err != nil {
		return err
	}
	return backend.Set(key, value)
}

func (b *automaticBackend) Delete(key string) error {
	backend, err := b.backend()
	if err != nil {
		return err
	}
	return backend.Delete(key)
}

func (b *automaticBackend) Storage() StorageKind {
	if b.selected == nil {
		return StorageUnknown
	}
	return b.selected.Storage()
}

// TakeFileStorageNotice 仅在自动选择文件后端后返回一次 true。
// 界面读取通知无需等待可能正在请求授权的凭据操作。
func (s *Store) TakeFileStorageNotice() bool {
	b, ok := s.backend.(*automaticBackend)
	return ok && b.fileNotice.CompareAndSwap(true, false)
}

// CredentialStorage 返回当前选中的凭据存储类型，不触发后端选择。
func (s *Store) CredentialStorage() StorageKind {
	s.mu.Lock()
	defer s.mu.Unlock()
	return s.backend.Storage()
}
