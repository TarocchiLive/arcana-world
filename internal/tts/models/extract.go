package models

import (
	"archive/tar"
	"compress/gzip"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"io"
	"os"
	"path"
	"path/filepath"
	"strings"
)

// 写入时校验实际内容，不与离线包共享可修改的硬链接。
func writeAsset(ctx context.Context, root *os.Root, name string, input io.Reader, expected asset) error {
	output, err := root.OpenFile(filepath.FromSlash(name), os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0600)
	if err != nil {
		return err
	}
	hash := sha256.New()
	n, err := io.Copy(io.MultiWriter(output, hash), io.LimitReader(contextReader{ctx, input}, expected.size+1))
	if err == nil && (n != expected.size || hex.EncodeToString(hash.Sum(nil)) != expected.sha256) {
		err = ErrIntegrity
	}
	if err == nil {
		err = output.Sync()
	}
	closeErr := output.Close()
	if err != nil {
		return err
	}
	return closeErr
}

// 固定归档仅含 assets/ 下的普通文件，按清单创建父目录，不采用归档内的权限或链接。
func extract(ctx context.Context, root *os.Root, file io.Reader, assets map[string]asset) error {
	gz, err := gzip.NewReader(contextReader{ctx, file})
	if err != nil {
		if ctx.Err() != nil {
			return ctx.Err()
		}
		return ErrArchiveInvalid
	}
	defer gz.Close()
	// 包括 tar 头、扩展元数据与块填充在内限制解压总量。
	limit := int64(len(assets)+1) * 4096
	for _, a := range assets {
		limit += a.size
	}
	stream := &io.LimitedReader{R: gz, N: limit + 1}
	archive := tar.NewReader(stream)
	seen := make(map[string]bool, len(assets))
	for {
		entry, err := archive.Next()
		if ctx.Err() != nil {
			return ctx.Err()
		}
		if err == io.EOF {
			break
		}
		if err != nil || entry.Typeflag != tar.TypeReg {
			return ErrArchiveInvalid
		}
		name, prefixed := strings.CutPrefix(entry.Name, "assets/")
		expected, ok := assets[name]
		if !prefixed || !ok || seen[name] || entry.Size != expected.size {
			return ErrArchiveInvalid
		}
		seen[name] = true
		if err := root.MkdirAll(filepath.FromSlash(path.Dir(entry.Name)), 0700); err != nil {
			return err
		}
		if err := writeAsset(ctx, root, entry.Name, archive, expected); err != nil {
			return err
		}
	}
	// 读至 gzip 尾部，校验 CRC，不能只依赖 tar 的结束标记。
	_, err = io.Copy(io.Discard, contextReader{ctx, stream})
	if ctx.Err() != nil {
		return ctx.Err()
	}
	if err != nil || stream.N <= 0 || len(seen) != len(assets) {
		return ErrArchiveInvalid
	}
	return nil
}
