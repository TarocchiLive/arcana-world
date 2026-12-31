package danmaku

import (
	"errors"
	"path/filepath"
	"testing"

	bolt "go.etcd.io/bbolt"
)

// downgradeHistory 生成实际使用过的无版本、以 seq 为键的原始数据格式。
func downgradeHistory(t *testing.T, h *History) {
	t.Helper()
	if err := h.db.Update(func(tx *bolt.Tx) error {
		rooms := tx.Bucket(roomsBucket)
		if err := rooms.ForEach(func(k, _ []byte) error {
			room := rooms.Bucket(k)
			legacy, err := room.CreateBucket(legacyRawBucket)
			if err != nil {
				return err
			}
			if err := room.Bucket(eventsBucket).ForEach(func(seq, _ []byte) error {
				return legacy.Put(seq, rawForEvent(room, seq))
			}); err != nil {
				return err
			}
			for _, name := range [][]byte{rawBucket, messageIDsBucket, messageRefsBucket} {
				if err := room.DeleteBucket(name); err != nil {
					return err
				}
			}
			return nil
		}); err != nil {
			return err
		}
		if err := tx.DeleteBucket(receivedBucket); err != nil {
			return err
		}
		return tx.DeleteBucket(historyMetaBucket)
	}); err != nil {
		t.Fatal(err)
	}
}

func TestHistoryMigrationRollbackAndFutureVersion(t *testing.T) {
	dir := t.TempDir()
	h := openHistory(t, dir)
	appendEvent(t, h, 1, chat("a"), true)
	appendEvent(t, h, 1, chat("b"), true)
	downgradeHistory(t, h)
	if err := h.db.Update(func(tx *bolt.Tx) error {
		return tx.Bucket(roomsBucket).Bucket(key(1)).Bucket(legacyRawBucket).Delete(key(2))
	}); err != nil {
		t.Fatal(err)
	}
	if err := h.Close(); err != nil {
		t.Fatal(err)
	}
	if opened, err := Open(dir); err == nil {
		opened.Close()
		t.Fatal("migration accepted a missing payload")
	}
	db, err := bolt.Open(filepath.Join(dir, "danmaku", "history.db"), 0600, nil)
	if err != nil {
		t.Fatal(err)
	}
	if err := db.Update(func(tx *bolt.Tx) error {
		room := tx.Bucket(roomsBucket).Bucket(key(1))
		if tx.Bucket(historyMetaBucket) != nil || room.Bucket(rawBucket) != nil || string(room.Bucket(legacyRawBucket).Get(key(1))) != chat("a") {
			return errors.New("failed migration was not rolled back")
		}
		meta, err := tx.CreateBucket(historyMetaBucket)
		if err != nil {
			return err
		}
		return meta.Put(historyVersionKey, key(historySchemaVersion+1))
	}); err != nil {
		db.Close()
		t.Fatal(err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	if opened, err := Open(dir); err == nil {
		opened.Close()
		t.Fatal("opened an unsupported future schema")
	}
}
