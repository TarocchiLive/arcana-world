// Package meloproto 定义本地辅助进程的有界二进制协议，不依赖原生运行库。
package meloproto

import (
	"encoding/binary"
	"io"
	"strings"
	"unicode/utf8"

	"arcana-world/internal/ipc"
	"arcana-world/internal/ipc/wire"
	"google.golang.org/protobuf/proto"
)

const (
	MaxText    = 2048
	MaxSeconds = 120
	MaxFrame   = 16 << 20 // 单帧载荷上限，读写两侧共用。
	Component  = "tts"
	Synthesis  = "local-tts-v1"
	Playback   = "audio-play-v1"
	Played     = "played"
	Stopped    = "stopped"
	Failed     = "error"
	helloLimit = 4 << 10
)

// SampleLimit 只接受随应用发布的三种模型采样率。
func SampleLimit(sampleRate int) int {
	switch sampleRate {
	case 44100, 24000, 22050:
		return sampleRate * MaxSeconds
	default:
		return 0
	}
}

// ValidWAV 验证 worker 的固定 PCM16 布局及所选模型的时长上限。
func ValidWAV(data []byte, sampleRate int) bool {
	limit := SampleLimit(sampleRate)
	if limit == 0 || len(data) < 46 || len(data) > 44+2*limit || (len(data)-44)%2 != 0 {
		return false
	}
	return string(data[:4]) == "RIFF" && binary.LittleEndian.Uint32(data[4:]) == uint32(len(data)-8) &&
		string(data[8:16]) == "WAVEfmt " && binary.LittleEndian.Uint32(data[16:]) == 16 &&
		binary.LittleEndian.Uint16(data[20:]) == 1 && binary.LittleEndian.Uint16(data[22:]) == 1 &&
		binary.LittleEndian.Uint32(data[24:]) == uint32(sampleRate) &&
		binary.LittleEndian.Uint32(data[28:]) == uint32(sampleRate*2) &&
		binary.LittleEndian.Uint16(data[32:]) == 2 && binary.LittleEndian.Uint16(data[34:]) == 16 &&
		string(data[36:40]) == "data" && binary.LittleEndian.Uint32(data[40:]) == uint32(len(data)-44)
}

func ValidText(text string) bool {
	return len(text) > 0 && len(text) <= MaxText && utf8.ValidString(text) && !strings.ContainsRune(text, 0) && strings.TrimSpace(text) != ""
}

// 托管模式先协商公共协议版本和所选工作模式，再等模型或播放器就绪。
// 包括 Hello 在内的所有帧均使用语音 v1 小端长度，音频不经过 Protobuf。
func WriteHello(w io.Writer, capability string) error {
	data, err := proto.Marshal(ipc.Hello(Component, capability))
	if err != nil {
		return err
	}
	return ipc.WriteFrame(w, binary.LittleEndian, helloLimit, data)
}

func CheckHello(r io.Reader, capability string) error {
	data, err := Read(r, helloLimit, nil)
	if err != nil {
		return err
	}
	var hello wire.Hello
	if proto.Unmarshal(data, &hello) != nil || ipc.Check(&hello, Component, capability) != nil {
		// 不将未知程序发来的任意字节、组件名带入日志和界面。
		return ipc.ErrIncompatible
	}
	return nil
}

func Read(r io.Reader, limit int, buf []byte) ([]byte, error) {
	return ipc.ReadFrame(r, binary.LittleEndian, limit, buf)
}

func Write(w io.Writer, data []byte) error {
	return ipc.WriteFrame(w, binary.LittleEndian, MaxFrame, data)
}
