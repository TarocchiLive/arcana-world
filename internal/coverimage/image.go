// SPDX-License-Identifier: GPL-3.0-only
package coverimage

import (
	"bytes"
	"context"
	"errors"
	"image"
	"image/jpeg"
	"math"
	"sync"

	"golang.org/x/image/draw"
	"golang.org/x/image/math/f64"

	"arcana-world/internal/i18n"
)

const (
	Width         = 720
	Height        = 540
	MaxUploadSize = 256 << 10
)

type Prepared struct {
	JPEG                      []byte
	Image                     image.Image // 仅终端预览需要解码后的 JPEG。
	SourceWidth, SourceHeight int
	Cropped                   bool
	source                    source
	zoom                      int
	centerX, centerY          float64
}

// Prepare 为终端同时准备上传数据和与其一致的像素预览。
func Prepare(ctx context.Context, path string) (*Prepared, error) {
	return prepare(ctx, path, true)
}

// PrepareJPEG 供直接展示 JPEG 的客户端使用，后续取景也不再额外解码预览。
func PrepareJPEG(ctx context.Context, path string) (*Prepared, error) {
	return prepare(ctx, path, false)
}

func prepare(ctx context.Context, path string, preview bool) (*Prepared, error) {
	raw, err := readFile(ctx, path)
	if err != nil {
		return nil, err
	}
	if err := checkHeader(ctx, imageReader{ctx, bytes.NewReader(raw)}); err != nil {
		return nil, err
	}
	p := &Prepared{source: source{raw: raw}}
	src, err := p.source.load(ctx)
	if err != nil {
		return nil, err
	}
	p.SourceWidth, p.SourceHeight = src.Bounds().Dx(), src.Bounds().Dy()
	p.zoom, p.centerX, p.centerY = 1, 0.5, 0.5
	return p.render(ctx, src, preview)
}

// Framing 返回相对自动适配的倍率，以及取景中心在原图中的比例坐标。
func (p *Prepared) Framing() (zoom int, centerX, centerY float64) {
	return p.zoom, p.centerX, p.centerY
}

// Reframe 从原图重新取景，失败或取消不影响上一次已确认的结果。
func (p *Prepared) Reframe(ctx context.Context, zoom int, centerX, centerY float64) (*Prepared, error) {
	if err := ctx.Err(); err != nil {
		return nil, err
	}
	if p == nil || p.zoom == 0 || zoom < 1 || zoom > 8 ||
		math.IsNaN(centerX) || math.IsNaN(centerY) || math.IsInf(centerX, 0) || math.IsInf(centerY, 0) {
		return nil, errors.New(i18n.T(i18n.CoverImageFramingInvalid))
	}
	w, h := float64(p.SourceWidth), float64(p.SourceHeight)
	scale := math.Max(Width/w, Height/h) * float64(zoom)
	halfWidth, halfHeight := min(0.5, Width/scale/w/2), min(0.5, Height/scale/h/2)
	centerX = max(halfWidth, min(1-halfWidth, centerX))
	centerY = max(halfHeight, min(1-halfHeight, centerY))
	if zoom == p.zoom && centerX == p.centerX && centerY == p.centerY {
		return p, nil
	}
	next := *p
	next.zoom, next.centerX, next.centerY = zoom, centerX, centerY
	src, err := next.source.load(ctx)
	if err != nil {
		return nil, err
	}
	return next.render(ctx, src, p.Image != nil)
}

// 连续拖动时复用 720×540 画布。它不属于任何草稿，也不跨帧借出像素；
// 空闲缓冲可由 GC 回收，不能把可变的原图或 JPEG 放进池中。
var cropBuffers = sync.Pool{New: func() any {
	return image.NewRGBA(image.Rect(0, 0, Width, Height))
}}

// render 只写入尚未交付的草稿，不覆盖上一帧的数据。
func (p *Prepared) render(ctx context.Context, src image.Image, preview bool) (*Prepared, error) {
	bounds := src.Bounds()
	w, h := float64(bounds.Dx()), float64(bounds.Dy())
	scale := math.Max(Width/w, Height/h) * float64(p.zoom)
	// 浮点取景避免奇数尺寸、非零起点或极小源图因裁剪取整改变比例。
	x, y := float64(bounds.Min.X)+p.centerX*w, float64(bounds.Min.Y)+p.centerY*h
	transform := f64.Aff3{scale, 0, Width/2 - scale*x, 0, scale, Height/2 - scale*y}
	output := cropBuffers.Get().(*image.RGBA)
	defer func() {
		clear(output.Pix)
		cropBuffers.Put(output)
	}()
	// 极长窄图放大后，整幅图的目标坐标可能溢出绘图库的 int32。
	// 只传入覆盖画幅和 Catmull-Rom 插值邻域的源区域。
	margin := draw.CatmullRom.Support*max(1, 1/scale) + 1
	dx, dy := Width/scale/2+margin, Height/scale/2+margin
	region := image.Rect(int(x-dx), int(y-dy), int(x+dx)+1, int(y+dy)+1).Intersect(bounds)
	// 分带处理，使大图缩小时也能在两带间响应取消。
	const bandHeight = 60
	for top := 0; top < Height; top += bandHeight {
		if err := ctx.Err(); err != nil {
			return nil, err
		}
		band := output.SubImage(image.Rect(0, top, Width, top+bandHeight)).(*image.RGBA)
		draw.CatmullRom.Transform(band, transform, src, region, draw.Src, nil)
	}
	encoded, err := encodeJPEG(ctx, output, len(p.JPEG))
	if err != nil {
		return nil, err
	}
	p.JPEG = encoded
	p.Cropped = p.zoom > 1 || int64(p.SourceWidth)*Height != int64(p.SourceHeight)*Width
	if preview {
		p.Image, err = jpeg.Decode(bytes.NewReader(encoded))
		if ctx.Err() != nil {
			return nil, ctx.Err()
		}
		if err != nil {
			return nil, errors.New(i18n.T(i18n.CoverImageDecodeFailed))
		}
	}
	return p, nil
}

func encodeJPEG(ctx context.Context, img *image.RGBA, previousSize int) ([]byte, error) {
	// RGBA 已预乘透明度，直接合成白底，不再分配第二幅画布。
	for i := 0; i < len(img.Pix); i += 4 {
		pixel := img.Pix[i : i+4]
		if white := 255 - pixel[3]; white != 0 {
			pixel[0] += white
			pixel[1] += white
			pixel[2] += white
			pixel[3] = 255
		}
	}
	// 始终从未压缩的画幅逐级降低质量，复用同一缓冲区。
	var encoded bytes.Buffer
	encoded.Grow(previousSize)
	for quality := 95; quality >= 50; quality -= 5 {
		if err := ctx.Err(); err != nil {
			return nil, err
		}
		encoded.Reset()
		if err := jpeg.Encode(&encoded, img, &jpeg.Options{Quality: quality}); err != nil {
			return nil, errors.New(i18n.T(i18n.CoverImageEncodeFailed))
		}
		if err := ctx.Err(); err != nil {
			return nil, err
		}
		if encoded.Len() <= MaxUploadSize {
			return encoded.Bytes(), nil
		}
	}
	return nil, errors.New(i18n.T(i18n.CoverImageUploadTooLarge))
}
