package app

import (
	"context"
	"errors"
	"fmt"
	"maps"
	"slices"

	"arcana-world/internal/bili"
	"arcana-world/internal/bili/media"
	"arcana-world/internal/config"
	"arcana-world/internal/helperpath"
	"arcana-world/internal/i18n"
	"arcana-world/internal/overlay"
	"arcana-world/internal/overlay/style"
	"arcana-world/internal/presentation"
	"arcana-world/internal/store"
	"arcana-world/internal/tts"
	"arcana-world/internal/tts/models"
	"arcana-world/internal/tts/provider"
)

// VoiceSettings 在配置副本上合并已编辑的公开参数。密钥只能经凭据存储读写；
// 切换供应商时，其他供应商的参数仍保留，且同样必须通过校验。
func VoiceSettings(settings provider.Settings, selected string, volume int, changes map[string]map[string]string) (provider.Settings, error) {
	if _, ok := provider.ByID(selected); !ok {
		return provider.Settings{}, errors.New(i18n.T(i18n.NativeChooseVoice))
	}
	settings.Volume = volume
	// 只替换草稿中的供应商参数；试听或校验失败不能改变调用方的配置。
	if len(changes) != 0 {
		settings.Providers = maps.Clone(settings.Providers)
		if settings.Providers == nil {
			settings.Providers = make(map[string]map[string]string, len(changes))
		}
	}
	for id, fields := range changes {
		p, ok := provider.ByID(id)
		if !ok {
			return provider.Settings{}, errors.New(i18n.T(i18n.NativeUnsupportedVoice))
		}
		settings.Provider = id
		values := maps.Clone(settings.Providers[id])
		if values == nil {
			values = make(map[string]string, len(fields))
		}
		for key, value := range fields {
			if !slices.ContainsFunc(p.Fields, func(field provider.Field) bool { return key == field.ID && !field.Secret }) {
				return provider.Settings{}, errors.New(i18n.T(i18n.NativePublicFields))
			}
			values[key] = value
		}
		for _, field := range p.Fields {
			if field.Secret {
				delete(values, field.ID)
			}
		}
		settings.Providers[id] = values
		values = settings.Values()
		if err := p.Validate(values); err != nil {
			return provider.Settings{}, fmt.Errorf("%s：%w", i18n.T(p.Name), err)
		}
		settings.Providers[id] = values
	}
	settings.Provider = selected
	return settings.Normalize()
}

// SaveOutputs 一次提交两个通道与事件开关，保留旧版或其他版本写入的未知事件偏好。
func SaveOutputs(s *store.Store, cfg config.Config, overlayDisabled, voiceDisabled []string) error {
	var err error
	if cfg.Overlay, err = cfg.Overlay.Normalize(); err != nil {
		return err
	}
	specs := presentation.Specs()
	merge := func(previous, disabled []string) ([]string, error) {
		known := func(id string) bool {
			return slices.ContainsFunc(specs, func(spec presentation.EventSpec) bool { return spec.ID == id })
		}
		for i, id := range disabled {
			if !known(id) || slices.Contains(disabled[:i], id) {
				return nil, errors.New(i18n.T(i18n.NativeInvalidEvent))
			}
		}
		// SaveConfig 会复制结果；追加未知选项不得覆盖请求中的共享切片。
		result := disabled[:len(disabled):len(disabled)]
		for _, id := range previous {
			if !known(id) {
				result = append(result, id)
			}
		}
		return result, nil
	}
	if cfg.OverlayDisabledEvents, err = merge(cfg.OverlayDisabledEvents, overlayDisabled); err != nil {
		return err
	}
	if cfg.TTS.DisabledEvents, err = merge(cfg.TTS.DisabledEvents, voiceDisabled); err != nil {
		return err
	}
	return s.SaveConfig(cfg)
}

// StartOverlay 为每个精美浮层建立独立的匿名素材加载器，复用应用的代理设置。
func StartOverlay(ctx context.Context, options overlay.Options, proxy string) (*overlay.Manager, error) {
	if backend, err := options.Config.Backend.Normalize(); err == nil && backend == style.BackendGPUI {
		client, err := bili.New(proxy, "")
		if err != nil {
			return nil, err
		}
		options.LoadAsset = media.New(client.HTTP.Transport).Load
		manager, err := overlay.Start(ctx, options)
		if err == nil {
			go func() { <-manager.Done(); client.HTTP.CloseIdleConnections() }()
		}
		return manager, err
	}
	return overlay.Start(ctx, options)
}

// OutputDisplays 除了当前连接的设备，还要允许用户取消选择断开的设备。
func OutputDisplays(ctx context.Context, executable string, settings style.Settings) ([]overlay.Display, error) {
	displays, err := overlay.ListDisplays(ctx, overlay.Options{Executable: executable, Config: overlay.NewConfig(settings, "")})
	if err != nil {
		return nil, err
	}
	for _, id := range settings.Displays {
		if !slices.ContainsFunc(displays, func(d overlay.Display) bool { return d.ID == id }) {
			displays = append(displays, overlay.Display{ID: id, Name: fmt.Sprintf(i18n.T(i18n.OutputDisplayDisconnected), id), Selected: true})
		}
	}
	return displays, nil
}

// NewVoice 按需读取所选供应商的凭据，不把凭据写回调用方持有的配置。
func NewVoice(s *store.Store, settings provider.Settings, proxy string) (*tts.Voice, error) {
	p, ok := provider.ByID(settings.Provider)
	if !ok {
		return nil, errors.New(i18n.T(i18n.NativeUnsupportedVoice))
	}
	var secrets map[string]string
	for _, field := range p.Fields {
		if !field.Secret {
			continue
		}
		if secrets == nil {
			var err error
			secrets, err = s.TTSSecrets(p.ID)
			if err != nil {
				return nil, err
			}
			settings.Providers = map[string]map[string]string{p.ID: settings.Values()}
		}
		settings.Providers[p.ID][field.ID] = secrets[field.ID]
	}
	var appDir string
	if p.Model {
		var err error
		appDir, err = helperpath.ApplicationDir()
		if err != nil {
			return nil, err
		}
	}
	return tts.NewVoice(settings, appDir, proxy)
}

// VoiceJob 是与播报互斥的一次性任务：试听、安装或校验模型。
// 运行前必须先停止实时播报。未运行的任务不占用辅助进程，可直接丢弃。
type VoiceJob struct {
	run func(context.Context, func(models.Progress)) error
}

// NewPreviewJob 在创建时读取密钥，运行时等待一次真实播放完成；
// 取消会同时中止合成、播放并回收辅助进程。
func NewPreviewJob(s *store.Store, settings provider.Settings, proxy string) (*VoiceJob, error) {
	voice, err := NewVoice(s, settings, proxy)
	if err != nil {
		return nil, err
	}
	return &VoiceJob{run: func(ctx context.Context, _ func(models.Progress)) error {
		return errors.Join(voice.Speak(ctx, VoicePreviewText(settings.Provider)), voice.Close())
	}}, nil
}

func NewModelJob(appDir, proxy, provider string, install bool) (*VoiceJob, error) {
	if _, ok := models.SpecFor(provider); !ok {
		return nil, errors.New(i18n.T(i18n.NativeLocalVoice))
	}
	if install {
		return &VoiceJob{run: func(ctx context.Context, progress func(models.Progress)) error {
			return models.Install(ctx, appDir, proxy, provider, progress)
		}}, nil
	}
	return &VoiceJob{run: func(ctx context.Context, _ func(models.Progress)) error {
		return models.Verify(ctx, models.DefaultDir(appDir, provider), provider)
	}}, nil
}

func (j *VoiceJob) Run(ctx context.Context, progress func(models.Progress)) error {
	return j.run(ctx, progress)
}

func VoicePreviewText(provider string) string {
	if provider == "piper" || i18n.Language() == "en" {
		return "Hello, this is a speech preview. Welcome to the live stream."
	}
	return "你好，这是语音播报试听。欢迎来到直播间。"
}

// VoiceModelProgress 给终端和桌面使用相同的阶段名称与进度单位。
func VoiceModelProgress(p models.Progress) string {
	switch p.Stage {
	case "downloading":
		const mb = 1 << 20
		stage := i18n.T(i18n.TTSModelDownloading)
		downloaded := float64(p.Downloaded) / mb
		if p.Total > 0 {
			return fmt.Sprintf(i18n.T(i18n.TTSModelWorking), stage, downloaded, float64(p.Total)/mb, min(100, p.Downloaded*100/p.Total))
		}
		return fmt.Sprintf(i18n.T(i18n.TTSModelWorkingUnknown), stage, downloaded)
	case "verifying":
		return i18n.T(i18n.TTSModelVerifying)
	case "extracting":
		return i18n.T(i18n.TTSModelExtracting)
	case "ready":
		return i18n.T(i18n.TTSModelReady)
	default:
		return i18n.T(i18n.TTSModelBusy)
	}
}
