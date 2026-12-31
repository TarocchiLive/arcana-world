package tts

import (
	"context"
	"errors"
	"os/exec"
	"path/filepath"
	"strconv"
	"sync/atomic"
	"time"

	"arcana-world/internal/ipc/wire"
	"arcana-world/internal/tts/models"
	"arcana-world/internal/tts/provider"
)

// Voice 独占一个语音进程。只有在线供应商在宿主生成音频；密钥和代理不进入管道。
type Voice struct {
	client        *residentClient
	cloud         cloudSynthesizer
	volume        uint32
	provider, dir string
	speed         float32
	speaker       uint32
	gpu           bool
	verified      atomic.Bool
}

// newCloud 创建在线供应商的合成器；参数已由 provider 补齐默认值并校验。
func newCloud(id string, values map[string]string, proxy string) (cloudSynthesizer, error) {
	switch id {
	case "edge":
		return newEdge(values["voice"], proxy)
	case "qwen":
		return newQwen(values, proxy)
	case "doubao":
		return newDoubao(values, proxy)
	default:
		return nil, errors.New("tts: unknown online provider")
	}
}

func NewVoice(settings provider.Settings, appDir, proxy string) (*Voice, error) {
	s, err := settings.Normalize()
	if err != nil {
		return nil, err
	}
	executable, err := resolveHelper()
	if err != nil {
		return nil, err
	}
	v := &Voice{volume: uint32(s.Volume), provider: s.Provider}
	values := s.Providers[s.Provider]
	if _, local := models.SpecFor(s.Provider); local {
		v.dir, err = filepath.Abs(models.DefaultDir(appDir, s.Provider))
		speed, _ := strconv.ParseFloat(values["speed"], 32)
		speaker, _ := strconv.Atoi(values["voice"])
		v.gpu = values["backend"] == "webgpu"
		v.speed, v.speaker = float32(speed), uint32(speaker)
	} else {
		v.cloud, err = newCloud(s.Provider, values, proxy)
	}
	if err != nil {
		return nil, err
	}
	threads, _ := strconv.Atoi(values["threads"])
	v.client = newResidentClient(func() *exec.Cmd {
		cmd := exec.Command(executable, "--managed")
		if threads > 0 {
			cmd.Env = append(cmd.Environ(), "RAYON_NUM_THREADS="+strconv.Itoa(threads))
		}
		return cmd
	})
	return v, nil
}

func (v *Voice) Speak(ctx context.Context, text string) error {
	_, err := v.run(ctx, text, v.volume, false, nil)
	return err
}

func (v *Voice) run(ctx context.Context, text string, volume uint32, measure bool, playing func()) (*wire.TtsMeasurement, error) {
	text, err := validateText(text)
	if err != nil {
		return nil, err
	}
	if v.cloud == nil && !v.verified.Load() {
		verify, cancel := context.WithTimeout(ctx, 120*time.Second)
		err := models.Verify(verify, v.dir, v.provider)
		cancel()
		if err != nil {
			return nil, err
		}
		v.verified.Store(true)
	}
	return v.client.request(ctx, func(ctx context.Context) (*wire.TtsRequest, error) {
		req := &wire.TtsRequest{Volume: volume}
		if v.cloud != nil {
			audio, err := v.cloud.Synthesize(ctx, text)
			if err != nil {
				return nil, err
			}
			req.Command = &wire.TtsRequest_Audio{Audio: audio}
		} else {
			req.Command = &wire.TtsRequest_Speak{Speak: &wire.TtsSpeech{Text: text, Provider: v.provider, ModelDir: v.dir, Gpu: v.gpu, Speaker: v.speaker, Speed: v.speed, MeasureOnly: measure}}
		}
		return req, nil
	}, playing)
}

func (v *Voice) Close() error {
	if v.cloud != nil {
		return errors.Join(v.cloud.Close(), v.client.Close())
	}
	return v.client.Close()
}
