// SPDX-License-Identifier: GPL-3.0-only
package coverimage

import (
	"bytes"
	"context"
	"errors"
	"image"
	_ "image/gif"
	_ "image/png"
	"io"
	"os"
	"weak"

	"arcana-world/internal/i18n"
)

const (
	MaxFileSize = 20 << 20
	maxPixels   = 25_000_000
)

// 只在解码器请求更多数据时检查取消，不给每个像素增加开销。
type imageReader struct {
	ctx context.Context
	r   io.Reader
}

func (r imageReader) Read(p []byte) (int, error) {
	if err := r.ctx.Err(); err != nil {
		return 0, err
	}
	return r.r.Read(p)
}

func checkHeader(ctx context.Context, r io.Reader) error {
	config, format, err := image.DecodeConfig(r)
	if ctx.Err() != nil {
		return ctx.Err()
	}
	if err != nil || (format != "png" && format != "jpeg" && format != "gif") || config.Width <= 0 || config.Height <= 0 || int64(config.Width) > maxPixels/int64(config.Height) {
		return errors.New(i18n.T(i18n.CoverImageImageFormatInvalid))
	}
	return nil
}

// GIF 只取首帧。首帧的实际大小和起点不一定与逻辑画布相同。
func decodePixels(ctx context.Context, r io.Reader) (image.Image, error) {
	img, _, err := image.Decode(r)
	if ctx.Err() != nil {
		return nil, ctx.Err()
	}
	if err != nil || img.Bounds().Empty() {
		return nil, errors.New(i18n.T(i18n.CoverImageDecodeFailed))
	}
	return img, nil
}

// Decode 从网络流读取封面。仅回放尺寸检查已读取的前缀，不再缓存整份响应。
// 解码器可能在文件结束前返回，剩余帧和尾随字节也必须计入文件大小。
func Decode(ctx context.Context, r io.Reader) (image.Image, error) {
	input := &io.LimitedReader{R: r, N: MaxFileSize + 1}
	stream := imageReader{ctx, input}
	var prefix bytes.Buffer
	if err := checkHeader(ctx, io.TeeReader(stream, &prefix)); err != nil {
		return nil, err
	}
	img, err := decodePixels(ctx, imageReader{ctx, io.MultiReader(&prefix, input)})
	if err != nil {
		return nil, err
	}
	if _, err := io.Copy(io.Discard, stream); err != nil {
		if ctx.Err() != nil {
			return nil, ctx.Err()
		}
		return nil, errors.New(i18n.T(i18n.CoverImageFileReadFailed))
	}
	if input.N == 0 {
		return nil, errors.New(i18n.T(i18n.CoverImageFileSizeInvalid))
	}
	return img, nil
}

// 取景只使用首次选定的文件快照，绝不在拖动中重新打开路径。
func readFile(ctx context.Context, path string) ([]byte, error) {
	if err := ctx.Err(); err != nil {
		return nil, err
	}
	// 先 Stat 避免打开 FIFO 阻塞；打开后再校验描述符，防止路径被替换。
	info, err := os.Stat(path)
	if err != nil || !info.Mode().IsRegular() || info.Size() > MaxFileSize {
		return nil, errors.New(i18n.T(i18n.CoverImageRegularFileRequired))
	}
	file, err := os.Open(path)
	if err != nil {
		return nil, errors.New(i18n.T(i18n.CoverImageFileOpenFailed))
	}
	defer file.Close()
	opened, err := file.Stat()
	if err != nil || !opened.Mode().IsRegular() || !os.SameFile(info, opened) || opened.Size() != info.Size() {
		return nil, errors.New(i18n.T(i18n.CoverImageFileChanged))
	}
	if opened.Size() == 0 {
		return nil, errors.New(i18n.T(i18n.CoverImageFileSizeInvalid))
	}
	raw := make([]byte, opened.Size())
	if _, err := io.ReadFull(imageReader{ctx, file}, raw); err != nil {
		if ctx.Err() != nil {
			return nil, ctx.Err()
		}
		return nil, errors.New(i18n.T(i18n.CoverImageFileReadFailed))
	}
	var extra [1]byte
	if _, err := file.Read(extra[:]); err != io.EOF {
		return nil, errors.New(i18n.T(i18n.CoverImageFileChanged))
	}
	return raw, nil
}

// 小图直接保留像素。大图只强引用更小的压缩快照；连续取景可复用解码
// 结果，GC 回收后按需从同一份已校验数据恢复，不降低放大时的分辨率。
type source struct {
	pixels image.Image
	raw    []byte
	cached weak.Pointer[image.Image]
}

func (s *source) load(ctx context.Context) (image.Image, error) {
	if s.pixels != nil {
		return s.pixels, nil
	}
	if cached := s.cached.Value(); cached != nil {
		return *cached, nil
	}
	img, err := decodePixels(ctx, imageReader{ctx, bytes.NewReader(s.raw)})
	if err != nil {
		return nil, err
	}
	if pixelBytes(img) > max(4<<20, len(s.raw)) {
		s.cached = weak.Make(&img)
	} else {
		s.pixels, s.raw = img, nil
	}
	return img, nil
}

// 用实际解码格式估算像素占用，不能把 16 位 PNG、调色板 GIF、JPEG 等同处理。
func pixelBytes(img image.Image) int {
	switch img := img.(type) {
	case *image.YCbCr:
		return len(img.Y) + len(img.Cb) + len(img.Cr)
	case *image.Gray:
		return len(img.Pix)
	case *image.Gray16:
		return len(img.Pix)
	case *image.Paletted:
		return len(img.Pix)
	case *image.RGBA64:
		return len(img.Pix)
	case *image.NRGBA64:
		return len(img.Pix)
	default:
		return img.Bounds().Dx() * img.Bounds().Dy() * 4
	}
}
