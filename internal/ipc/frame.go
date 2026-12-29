// Package ipc 提供辅助进程的分帧与版本协商。音频旧协议显式指定小端序。
package ipc

import (
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"slices"

	"arcana-world/internal/ipc/wire"
	"google.golang.org/protobuf/proto"
)

const OverlayLimit = 8 << 20

var ErrIncompatible = errors.New("incompatible helper protocol")
var ErrTooLarge = errors.New("frame exceeds protocol limit")

func Hello(component string, capabilities ...string) *wire.Hello {
	return &wire.Hello{Version: uint32(wire.Protocol_CURRENT), Component: component, Capabilities: capabilities}
}

func Check(h *wire.Hello, component string, required ...string) error {
	if h.GetVersion() != uint32(wire.Protocol_CURRENT) || h.GetComponent() != component {
		return fmt.Errorf("%w: expected %s v%d, got %q v%d", ErrIncompatible, component, wire.Protocol_CURRENT.Number(), h.GetComponent(), h.GetVersion())
	}
	for _, capability := range required {
		if !slices.Contains(h.Capabilities, capability) {
			return fmt.Errorf("%w: %s lacks %s", ErrIncompatible, component, capability)
		}
	}
	return nil
}

func checkLength(n uint64, max int) error {
	if n == 0 || max <= 0 || n > uint64(max) || n > 1<<32-1 {
		return fmt.Errorf("invalid frame length %d (limit %d)", n, max)
	}
	return nil
}

// ReadFrame 只有在帧边界关闭才返回 EOF；头部之后即使没有正文也是截断。
func ReadFrame(r io.Reader, order binary.ByteOrder, max int, buf []byte) ([]byte, error) {
	var header [4]byte
	if _, err := io.ReadFull(r, header[:]); err != nil {
		return nil, err
	}
	n := order.Uint32(header[:])
	if err := checkLength(uint64(n), max); err != nil {
		return nil, err
	}
	if cap(buf) < int(n) {
		buf = make([]byte, n)
	} else {
		buf = buf[:n]
	}
	if _, err := io.ReadFull(r, buf); err != nil {
		if err == io.EOF {
			err = io.ErrUnexpectedEOF
		}
		return nil, err
	}
	return buf, nil
}

func write(w io.Writer, data []byte) error {
	n, err := w.Write(data)
	if err == nil && n != len(data) {
		return io.ErrShortWrite
	}
	return err
}

func WriteFrame(w io.Writer, order binary.ByteOrder, max int, data []byte) error {
	if err := checkLength(uint64(len(data)), max); err != nil {
		return err
	}
	var header [4]byte
	order.PutUint32(header[:], uint32(len(data)))
	if err := write(w, header[:]); err != nil {
		return err
	}
	return write(w, data)
}

func Read(r io.Reader, max int, msg proto.Message) error {
	data, err := ReadFrame(r, binary.BigEndian, max, nil)
	if err != nil {
		return err
	}
	return proto.Unmarshal(data, msg)
}

func Write(w io.Writer, max int, msg proto.Message) error {
	return new(Encoder).Write(w, max, msg)
}

// Encoder 由单个写协程持有，复用普通帧，不让大封面常驻内存。
type Encoder struct{ buf []byte }

func (e *Encoder) Write(w io.Writer, max int, msg proto.Message) error {
	n := proto.Size(msg)
	if n > max {
		return ErrTooLarge
	}
	if err := checkLength(uint64(n), max); err != nil {
		return err
	}
	buf := e.buf
	if cap(buf) < n+4 {
		buf = make([]byte, 4, n+4)
		if n <= 256<<10 {
			e.buf = buf
		}
	}
	frame, err := proto.MarshalOptions{UseCachedSize: true}.MarshalAppend(buf[:4], msg)
	if err != nil {
		return err
	}
	binary.BigEndian.PutUint32(frame, uint32(len(frame)-4))
	return write(w, frame)
}
