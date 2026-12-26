package coverimage

import (
	"bytes"
	"context"
	"encoding/binary"
	"hash/crc32"
	"image"
	"image/color"
	"image/draw"
	"image/jpeg"
	"image/png"
	"io"
	"math/rand/v2"
	"os"
	"path/filepath"
	"reflect"
	"testing"
	"weak"
)

// 大体积 PNG 必须压缩到上传上限；伪造的巨大 IHDR 必须在像素解码前拒绝。
func TestPrepareCoverBoundary(t *testing.T) {
	var encoded bytes.Buffer
	source := image.NewNRGBA(image.Rect(0, 0, Width, Height))
	random := rand.New(rand.NewPCG(1, 2))
	for i := 0; i < len(source.Pix); i += 4 {
		value := random.Uint64()
		source.Pix[i], source.Pix[i+1], source.Pix[i+2], source.Pix[i+3] = byte(value), byte(value>>8), byte(value>>16), 255
	}
	if err := png.Encode(&encoded, source); err != nil {
		t.Fatal(err)
	}
	raw := encoded.Bytes()
	if len(raw) <= MaxUploadSize {
		t.Fatal("regression fixture must exceed the upload limit before preparation")
	}
	path := filepath.Join(t.TempDir(), "cover.png")
	if err := os.WriteFile(path, raw, 0600); err != nil {
		t.Fatal(err)
	}
	prepared, err := Prepare(t.Context(), path)
	if err != nil {
		t.Fatal(err)
	}
	config, err := jpeg.DecodeConfig(bytes.NewReader(prepared.JPEG))
	if err != nil || config.Width != Width || config.Height != Height || len(prepared.JPEG) > MaxUploadSize {
		t.Fatalf("prepared cover must be a bounded JPEG: config=%+v bytes=%d err=%v", config, len(prepared.JPEG), err)
	}
	if preview, err := jpeg.Decode(bytes.NewReader(prepared.JPEG)); err != nil || !reflect.DeepEqual(prepared.Image, preview) {
		t.Fatalf("terminal preview differs from uploaded JPEG: %v", err)
	}
	oversized := bytes.Clone(raw)
	binary.BigEndian.PutUint32(oversized[16:20], 100_000)
	binary.BigEndian.PutUint32(oversized[20:24], 100_000)
	binary.BigEndian.PutUint32(oversized[29:33], crc32.ChecksumIEEE(oversized[12:29]))
	for _, tc := range []struct {
		name string
		data []byte
	}{
		{"oversized dimensions", oversized},
		{"truncated image", raw[:33]},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if _, err := Decode(t.Context(), bytes.NewReader(tc.data)); err == nil {
				t.Fatal("invalid upload accepted")
			}
		})
	}
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	if _, err := prepared.Reframe(ctx, 2, 0.5, 0.5); err != context.Canceled {
		t.Fatalf("canceled preparation: %v", err)
	}
}

// 换图、取消或回收解码缓存后，草稿必须仍对应用户第一次选定的文件。
func TestReframeAfterSourceRemoved(t *testing.T) {
	img := image.NewNRGBA(image.Rect(0, 0, 2049, 513))
	draw.Draw(img, image.Rect(0, 0, 512, 513), image.NewUniform(color.NRGBA{R: 255, A: 128}), image.Point{}, draw.Src)
	var encoded bytes.Buffer
	if err := png.Encode(&encoded, img); err != nil {
		t.Fatal(err)
	}
	path := filepath.Join(t.TempDir(), "wide.png")
	if err := os.WriteFile(path, encoded.Bytes(), 0600); err != nil {
		t.Fatal(err)
	}
	original, err := PrepareJPEG(t.Context(), path)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.Remove(path); err != nil {
		t.Fatal(err)
	}
	// 模拟缓存被回收，无需依赖 GC 的运行时机。
	original.source.cached = weak.Pointer[image.Image]{}
	left, err := original.Reframe(t.Context(), 2, -1, 0.5)
	if err != nil {
		t.Fatal(err)
	}
	for _, tc := range []struct {
		cover *Prepared
		green int
	}{
		{original, 255}, // 中央的透明区域合成白底。
		{left, 127},     // 左侧是半透明红色。
	} {
		decoded, err := jpeg.Decode(bytes.NewReader(tc.cover.JPEG))
		if err != nil {
			t.Fatal(err)
		}
		for _, y := range []int{0, Height / 2, Height - 1} {
			r, g, b, _ := decoded.At(Width/2, y).RGBA()
			low, high := tc.green-3, tc.green+3
			if r>>8 < 250 || int(g>>8) < low || int(g>>8) > high || int(b>>8) < low || int(b>>8) > high {
				t.Fatalf("unexpected crop at y=%d: rgb=%d,%d,%d", y, r>>8, g>>8, b>>8)
			}
		}
	}
}

func TestDecodeCountsTrailingBytes(t *testing.T) {
	var encoded bytes.Buffer
	if err := jpeg.Encode(&encoded, image.NewGray(image.Rect(0, 0, 1, 1)), nil); err != nil {
		t.Fatal(err)
	}
	for _, size := range []int64{MaxFileSize, MaxFileSize + 1} {
		stream := io.MultiReader(bytes.NewReader(encoded.Bytes()), io.LimitReader(zeroReader{}, size-int64(encoded.Len())))
		_, err := Decode(t.Context(), stream)
		if (err == nil) != (size <= MaxFileSize) {
			t.Fatalf("stream size %d: %v", size, err)
		}
	}
}

type zeroReader struct{}

func (zeroReader) Read(p []byte) (int, error) {
	clear(p)
	return len(p), nil
}
