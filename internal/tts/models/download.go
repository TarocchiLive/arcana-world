package models

import (
	"context"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"os"
	"strings"
	"time"
)

const downloadStallTimeout = 60 * time.Second

func downloadClient(proxy string) (*http.Client, error) {
	transport := http.DefaultTransport.(*http.Transport).Clone()
	transport.ResponseHeaderTimeout = 20 * time.Second
	transport.TLSHandshakeTimeout = 10 * time.Second
	switch proxy {
	case "":
	case "direct":
		transport.Proxy = nil
	default:
		u, err := url.Parse(proxy)
		if err != nil || u.Hostname() == "" || (u.Scheme != "http" && u.Scheme != "https" && u.Scheme != "socks5" && u.Scheme != "socks5h") {
			return nil, ErrDownload
		}
		transport.Proxy = http.ProxyURL(u)
	}
	return &http.Client{Transport: transport, CheckRedirect: func(req *http.Request, via []*http.Request) error {
		if len(via) >= 5 || req.URL.Scheme != "https" || req.URL.User != nil {
			return ErrDownload
		}
		return nil
	}}, nil
}

// openRegular 在开始写入前核对文件身份，避免截断链接指向的现有资源。
func openRegular(r *os.Root, name string) (*os.File, error) {
	if err := regular(r, name); err != nil {
		return nil, err
	}
	f, err := r.OpenFile(name, os.O_CREATE|os.O_RDWR, 0600)
	if err != nil {
		return nil, err
	}
	actual, err := f.Stat()
	if err != nil {
		f.Close()
		return nil, err
	}
	info, err := r.Lstat(name)
	if err != nil || !info.Mode().IsRegular() || !os.SameFile(info, actual) {
		f.Close()
		return nil, ErrUnsafePath
	}
	return f, nil
}

// 权重和资源包与 crates/tts/graphs.lock.json 中的计算图使用同一仓库提交。
var mirrors = [...]string{
	"https://www.modelscope.cn/models/lingluo121/arcana-world-tts-burn/resolve/643a884d9e6be76fa08597d75d9229eb2f6fe5ae/",
	"https://huggingface.co/LingLambda/arcana-world-tts-burn/resolve/593b7796ae9ed0aa49565921165c3416eba58bb8/",
}

// 两个文件各自续传，进度则累加已完成文件的字节数。
type transfer struct {
	asset
	base, total int64
	progress    func(Progress)
}

func (t transfer) report(stage string, n int64) {
	if t.progress != nil {
		t.progress(Progress{Stage: stage, Downloaded: t.base + n, Total: t.total})
	}
}

func (t transfer) download(ctx context.Context, r *os.Root, proxy, provider, name string) error {
	client, err := downloadClient(proxy)
	if err != nil {
		return err
	}
	defer client.CloseIdleConnections()
	part := name + ".part"
	file, err := openRegular(r, part)
	if err != nil {
		return err
	}
	defer file.Close()
	if err = t.receive(ctx, client, file, provider+"/"+name); err != nil {
		return err
	}
	if err = file.Sync(); err != nil {
		return err
	}
	if err = file.Close(); err != nil {
		return err
	}
	if _, err = r.Lstat(name); err == nil {
		return ErrBusy
	} else if !errors.Is(err, os.ErrNotExist) {
		return err
	}
	return r.Rename(part, name)
}

func (t transfer) receive(ctx context.Context, client *http.Client, file *os.File, path string) error {
	info, err := file.Stat()
	if err != nil {
		return err
	}
	offset := info.Size()
	if offset > t.size {
		if err := file.Truncate(0); err != nil {
			return err
		}
		offset = 0
	}
	// 断线后在下一源续传；若拼接结果损坏，不能据此判定新源也有问题。
	var last error
	for _, mirror := range mirrors {
		for {
			if err := ctx.Err(); err != nil {
				return err
			}
			resumed := offset > 0
			if offset < t.size {
				t.report("downloading", offset)
				last = t.fetch(ctx, client, file, mirror+path, offset)
				if ctx.Err() != nil {
					return ctx.Err()
				}
				if last != nil {
					if last != ErrDownload && last != ErrIntegrity {
						return last
					}
					info, err = file.Stat()
					if err != nil {
						return err
					}
					offset = info.Size()
					break
				}
			}
			t.report("verifying", t.size)
			hash, err := digest(ctx, io.NewSectionReader(file, 0, t.size))
			if err != nil {
				return err
			}
			if hash == t.sha256 {
				return nil
			}
			if err = file.Truncate(0); err != nil {
				return err
			}
			offset, last = 0, ErrIntegrity
			if !resumed {
				break
			}
		}
	}
	return last
}

func (t transfer) fetch(ctx context.Context, client *http.Client, file *os.File, url string, offset int64) error {
	// 以长时间无数据代替整体超时，大文件在慢速网络下也能持续下载。
	requestCtx, cancel := context.WithCancel(ctx)
	defer cancel()
	stall := time.AfterFunc(downloadStallTimeout, cancel)
	defer stall.Stop()
	req, err := http.NewRequestWithContext(requestCtx, http.MethodGet, url, nil)
	if err != nil {
		return ErrDownload
	}
	req.Header.Set("Accept-Encoding", "identity")
	if offset > 0 {
		req.Header.Set("Range", fmt.Sprintf("bytes=%d-", offset))
	}
	response, err := client.Do(req)
	if err != nil {
		return ErrDownload
	}
	defer response.Body.Close()
	if encoding := response.Header.Get("Content-Encoding"); encoding != "" && !strings.EqualFold(encoding, "identity") {
		return ErrDownload
	}
	switch response.StatusCode {
	case http.StatusOK:
		// 服务器忽略 Range 时从零开始，绝不能把完整响应追加到部分文件。
		offset = 0
	case http.StatusPartialContent:
		expected := fmt.Sprintf("bytes %d-%d/%d", offset, t.size-1, t.size)
		if response.Header.Get("Content-Range") != expected {
			return ErrDownload
		}
	default:
		return ErrDownload
	}
	if response.ContentLength >= 0 && response.ContentLength != t.size-offset {
		return ErrDownload
	}
	if offset == 0 {
		if err = file.Truncate(0); err != nil {
			return err
		}
	}
	if _, err = file.Seek(offset, io.SeekStart); err != nil {
		return err
	}
	t.report("downloading", offset)
	buffer := make([]byte, 64<<10)
	last := time.Now()
	for {
		if err = requestCtx.Err(); err != nil {
			return ErrDownload
		}
		n, readErr := response.Body.Read(buffer)
		if int64(n) > t.size-offset {
			return ErrIntegrity
		}
		if n > 0 {
			written, writeErr := file.Write(buffer[:n])
			offset += int64(written)
			if writeErr != nil {
				return writeErr
			}
			if written != n {
				return io.ErrShortWrite
			}
			stall.Reset(downloadStallTimeout)
			if time.Since(last) >= 100*time.Millisecond {
				t.report("downloading", offset)
				last = time.Now()
			}
		}
		if readErr != nil {
			t.report("downloading", offset)
			if readErr == io.EOF && offset == t.size {
				return nil
			}
			return ErrDownload
		}
	}
}
