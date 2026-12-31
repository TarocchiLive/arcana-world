package store

import (
	"errors"
	"os"
	"path/filepath"
	"testing"

	"arcana-world/internal/domain"
	"arcana-world/internal/journal"
	"github.com/zalando/go-keyring"
	bolt "go.etcd.io/bbolt"
)

type clearingBackend struct {
	memoryBackend
	dir string
}

func (b clearingBackend) Delete(key string) error {
	if key == "account:42" {
		// 另一实例不能在清除途中成功保存随后就会被删掉的偏好。
		if err := SaveDefaultUI(b.dir, "gui"); !errors.Is(err, bolt.ErrTimeout) {
			return errors.New("directory lock was not held during deletion")
		}
	}
	return b.memoryBackend.Delete(key)
}

func TestClearDataRemovesOwnedFilesAndRejectsStaleWrites(t *testing.T) {
	dir := t.TempDir()
	backend := clearingBackend{memoryBackend: memoryBackend{}, dir: dir}
	s, err := OpenWithBackend(dir, backend)
	if err != nil {
		t.Fatal(err)
	}
	a := domain.Account{UID: "42", Cookies: map[string]string{"SESSDATA": "secret"}}
	if err := s.Save(a); err != nil {
		t.Fatal(err)
	}
	if err := s.SetOBSSecret("obs secret"); err != nil {
		t.Fatal(err)
	}
	for _, provider := range []string{"qwen", "doubao"} {
		if err := s.SetTTSSecret(provider, "api_key", provider+"-secret"); err != nil {
			t.Fatal(err)
		}
	}
	other, err := OpenWithBackend(t.TempDir(), memoryBackend{})
	if err != nil {
		t.Fatal(err)
	}
	if err := other.Save(a); err != nil {
		t.Fatal(err)
	}
	disk, err := journal.Open(dir)
	if err != nil {
		t.Fatal(err)
	}
	defer disk.Close()
	lockPath := filepath.Join(dir, "logs", "journal.lock")
	lock, err := os.Stat(lockPath)
	if err != nil {
		t.Fatal(err)
	}
	owned := []string{"config.json", "logs/arcana-world.log", ".config-abandoned", "danmaku/history.db", "logs/.journal-abandoned",
		"templates/overlay.zh-CN.yaml", "templates/overlay.en.yaml", "templates/tts.zh-CN.yaml", "templates/tts.en.yaml"}
	// 应用模型及旧数据目录中的模型均不属于用户数据清理范围。
	unrelated := []string{"personal.txt", "logs/personal.log", "danmaku/personal.db", ".config-directory/keep", "templates/personal.yaml", "models/personal/model.onnx", "models/tts/personal/model.onnx",
		"models/tts/melo-zh-en/model.onnx", "models/tts/melo-zh-en.zip", "models/tts/melo-zh-en.zip.part",
		"models/tts/.melo-zh-en.previous/model.onnx", "models/tts/.install-abandoned/model.onnx"}
	for _, name := range append(append([]string{}, owned[2:]...), unrelated...) {
		path := filepath.Join(s.Dir(), name)
		if err := os.MkdirAll(filepath.Dir(path), 0700); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("keep"), 0600); err != nil {
			t.Fatal(err)
		}
	}
	owned = append(owned, deviceFile)
	stale := s.Config()
	if err := s.FinishShutdown(disk, nil, true); err != nil {
		t.Fatal(err)
	}
	if current, err := os.Stat(lockPath); err != nil || !os.SameFile(current, lock) {
		t.Fatal("cleanup replaced the lock file while other instances could be waiting")
	}
	for _, name := range owned {
		if _, err := os.Lstat(filepath.Join(s.Dir(), name)); !errors.Is(err, os.ErrNotExist) {
			t.Fatalf("owned file %s remains: %v", name, err)
		}
	}
	for _, name := range unrelated {
		if data, err := os.ReadFile(filepath.Join(s.Dir(), name)); err != nil || string(data) != "keep" {
			t.Fatalf("unrelated file %s changed: %v", name, err)
		}
	}
	for _, user := range []string{"account:42", "obs-password", "tts:qwen:api_key", "tts:doubao:api_key"} {
		if _, err := backend.Get(user); !errors.Is(err, keyring.ErrNotFound) {
			t.Fatalf("credential %s remains", user)
		}
	}
	if _, err := other.Load(a.UID); err != nil {
		t.Fatalf("other profile credential removed: %v", err)
	}
	for name, write := range map[string]func() error{
		"config":  func() error { return s.SaveConfig(stale) },
		"account": func() error { return s.Save(a) },
		"delete":  func() error { return s.Delete(a.UID) },
		"OBS":     func() error { return s.SetOBSSecret("stale") },
		"TTS":     func() error { return s.SetTTSSecret("qwen", "api_key", "stale") },
		"reset":   func() error { _, err := s.ResetSettings(); return err },
		"persist": func() error { return s.persist(stale) },
	} {
		if err := write(); err == nil {
			t.Fatalf("stale %s write accepted", name)
		}
	}
	if _, err := os.Stat(filepath.Join(s.Dir(), "config.json")); !errors.Is(err, os.ErrNotExist) {
		t.Fatal("stale operation recreated config")
	}
	if err := SaveDefaultUI(dir, "gui"); err != nil {
		t.Fatalf("directory remained locked after cleanup: %v", err)
	}
	if err := s.FinishShutdown(disk, nil, true); err != nil {
		t.Fatalf("repeat close failed: %v", err)
	}
	reopened, err := OpenWithBackend(s.Dir(), backend)
	if err != nil {
		t.Fatal(err)
	}
	if reopened.DefaultUI() != "gui" {
		t.Fatal("repeat close removed the new instance's preference")
	}
	if reopened.DeviceID() == s.DeviceID() {
		t.Fatal("cleared device identity was reused")
	}
}
