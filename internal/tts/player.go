package tts

import (
	"context"
	"errors"
	"fmt"
	"os/exec"
	"strconv"
	"time"

	"arcana-world/internal/tts/meloproto"
)

type PlayerOptions struct {
	Executable string
	Timeout    time.Duration
	Volume     int // 0 表示静音播放；调用方必须提供所需音量。
}

// ProcessPlayer 通过常驻辅助进程逐个播放 MP3、WAV、FLAC 或 Ogg Vorbis。
type ProcessPlayer struct {
	timeout time.Duration
	client  *residentClient
}

func NewPlayer(options PlayerOptions) (*ProcessPlayer, error) {
	if options.Volume < 0 || options.Volume > 100 {
		return nil, errors.New("tts: playback volume must be between 0 and 100")
	}
	if options.Timeout < 0 {
		return nil, errors.New("tts: negative playback timeout")
	}
	if options.Timeout == 0 {
		options.Timeout = 130 * time.Second
	}
	executable, err := resolveHelper(options.Executable)
	if err != nil {
		return nil, err
	}
	logger.Info("player ready", "executable", executable, "volume", options.Volume, "timeout", options.Timeout)
	client := newResidentClient(meloproto.Playback, func() *exec.Cmd {
		return exec.Command(executable, "--managed", "--volume", strconv.Itoa(options.Volume), "play-worker")
	})
	return &ProcessPlayer{timeout: options.Timeout, client: client}, nil
}

func (p *ProcessPlayer) Play(ctx context.Context, audio []byte) error {
	if ctx == nil {
		return errors.New("nil playback context")
	}
	if err := ctx.Err(); err != nil {
		return err
	}
	if len(audio) == 0 || len(audio) > MaxAudioBytes {
		return fmt.Errorf("audio must contain between 1 byte and %d MiB", MaxAudioBytes>>20)
	}
	ctx, cancel := context.WithTimeout(ctx, p.timeout)
	defer cancel()
	// 只有收到播放完成确认才返回，空闲期间辅助进程不播放静音。
	_, err := p.client.request(ctx, audio, len(meloproto.Played), func(data []byte) bool { return string(data) == meloproto.Played })
	return err
}

func (p *ProcessPlayer) Close() error { return p.client.Close() }
