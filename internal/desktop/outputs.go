//go:build nativegui && cgo

package desktop

import (
	"context"
	"errors"
	"fmt"
	"slices"
	"strings"

	"arcana-world/internal/app"
	"arcana-world/internal/helperpath"
	"arcana-world/internal/i18n"
	"arcana-world/internal/ipc/wire"
	"arcana-world/internal/overlay"
	"arcana-world/internal/presentation"
	"arcana-world/internal/tts"
	"arcana-world/internal/tts/models"
)

type outputState struct {
	voiceEnabled bool // 仅本次会话，和终端一致。
	progress     func(uint64, models.Progress)
}

func (b *backend) outputsSnapshot() *wire.Outputs {
	cfg := b.store.Config()
	o := &wire.Outputs{
		Overlay: encodeOverlay(cfg.Overlay), DefaultOverlay: encodeOverlay(overlay.DefaultSettings()),
		Voice:         &wire.Voice{Enabled: b.voiceEnabled, Provider: cfg.TTS.Provider, Volume: int32(cfg.TTS.Volume)},
		OverlayLocked: b.options.Overlay != nil, VoiceLocked: b.options.TTS != nil,
	}
	if b.options.Overlay != nil {
		o.Overlay.Enabled = *b.options.Overlay
	}
	if b.options.TTS != nil {
		o.Voice.Enabled = *b.options.TTS
	}
	events := presentation.Specs()
	o.EventIds = make([]string, len(events))
	o.EventLabels = make([]string, len(events))
	for i, event := range events {
		o.EventIds[i] = event.ID
		o.EventLabels[i] = i18n.T(event.Label)
		if slices.Contains(cfg.OverlayDisabledEvents, event.ID) {
			o.OverlayDisabled = append(o.OverlayDisabled, event.ID)
		}
		if slices.Contains(cfg.TTS.DisabledEvents, event.ID) {
			o.VoiceDisabled = append(o.VoiceDisabled, event.ID)
		}
	}
	providers := tts.Providers()
	o.Voice.Providers = make([]*wire.Provider, len(providers))
	for i, provider := range providers {
		p := encodeProvider(cfg.TTS, provider)
		o.Voice.Providers[i] = p
		if !p.Model || provider.ID != cfg.TTS.Provider {
			continue
		}
		spec, _ := models.SpecFor(p.Id)
		p.ArchiveSize = spec.ArchiveSize
		appDir, dirErr := helperpath.ApplicationDir()
		if dirErr != nil {
			continue
		}
		status := models.Inspect(appDir, p.Id)
		p.Installed = status.Installed
		state := i18n.TTSModelMissing
		if status.Installed {
			state = i18n.TTSModelInstalled
		}
		p.ModelStatus = fmt.Sprintf(i18n.T(i18n.TTSModelStatus), i18n.T(state), status.Dir, status.Archive)
	}
	return o
}

func encodeProvider(settings tts.Settings, provider tts.Provider) *wire.Provider {
	p := &wire.Provider{Id: provider.ID, Label: i18n.T(provider.Name), Model: provider.Model}
	// 下拉菜单只需要名称。切换成功后再随回执发送当前供应商的参数和音色。
	if settings.Provider != provider.ID {
		return p
	}
	values := settings.Values()
	p.Fields = make([]*wire.Parameter, len(provider.Fields))
	for i, field := range provider.Fields {
		param := &wire.Parameter{Id: field.ID, Label: i18n.T(field.Label), Secret: field.Secret}
		p.Fields[i] = param
		// 只投影注册表中的公开字段，旧配置即使夹带密钥也绝不回显。
		if field.Secret {
			continue
		}
		param.Value = values[field.ID]
		if len(field.Options) != 0 {
			param.Options = make([]string, len(field.Options))
			param.Labels = make([]string, len(field.Options))
			for j, option := range field.Options {
				param.Options[j] = option.ID
				param.Labels[j] = i18n.T(option.Label)
			}
		}
	}
	return p
}

func voiceDraft(current tts.Settings, v *wire.Voice) (tts.Settings, error) {
	changes := make(map[string]map[string]string, len(v.Providers))
	for _, provider := range v.Providers {
		if provider == nil || changes[provider.Id] != nil {
			return tts.Settings{}, errors.New(i18n.T(i18n.NativeInvalidProvider))
		}
		fields := make(map[string]string, len(provider.Fields))
		for _, field := range provider.Fields {
			if field == nil || field.Secret && field.Value != "" {
				return tts.Settings{}, errors.New(i18n.T(i18n.NativeInvalidVoice))
			}
			if field.Secret {
				continue
			}
			if _, duplicate := fields[field.Id]; duplicate {
				return tts.Settings{}, errors.New(i18n.T(i18n.NativeInvalidVoice))
			}
			fields[field.Id] = field.Value
		}
		changes[provider.Id] = fields
	}
	return app.VoiceSettings(current, v.Provider, int(v.Volume), changes)
}

func (b *backend) outputCommand(ctx context.Context, req *wire.Request, out *wire.Reply) error {
	if err := ctx.Err(); err != nil {
		return err
	}
	switch req.Action {
	case wire.Action_SAVE_OUTPUTS:
		o := req.Outputs
		if o.GetOverlay() == nil || o.Voice == nil {
			return errors.New(i18n.T(i18n.NativeMissingOutputs))
		}
		cfg := b.store.Config()
		appearance, err := decodeOverlay(o.Overlay, cfg.Overlay)
		if err != nil {
			return err
		}
		if b.options.Overlay != nil {
			appearance.Enabled = cfg.Overlay.Enabled
		}
		cfg.Overlay = appearance
		if cfg.TTS, err = voiceDraft(cfg.TTS, o.Voice); err != nil {
			return err
		}
		if err := app.SaveOutputs(b.store, cfg, o.OverlayDisabled, o.VoiceDisabled); err != nil {
			return err
		}
		if b.options.TTS == nil {
			b.voiceEnabled = o.Voice.Enabled
		}
		out.Outputs = b.outputsSnapshot()
		out.Notice = i18n.T(i18n.NativeOutputsSaved)
	case wire.Action_CHOOSE_DISPLAYS:
		settings := b.store.Config().Overlay
		if draft := req.Outputs.GetOverlay(); draft != nil {
			setDisplaySelection(&settings, draft)
		}
		displays, err := app.OutputDisplays(ctx, b.options.OverlayExecutable, settings)
		if err != nil {
			return err
		}
		out.Displays = make([]*wire.Display, len(displays))
		for i, d := range displays {
			out.Displays[i] = &wire.Display{Id: d.ID, Label: presentation.PlainText(d.Name, 256), Selected: d.Selected}
		}
	case wire.Action_PREVIEW_VOICE:
		if b.options.TTS != nil && !*b.options.TTS {
			return errors.New(i18n.T(i18n.NativeVoiceDisabled))
		}
		cfg := b.store.Config()
		if draft := req.Outputs.GetVoice(); draft != nil {
			var err error
			if cfg.TTS, err = voiceDraft(cfg.TTS, draft); err != nil {
				return err
			}
		}
		return app.PreviewVoice(ctx, b.store, cfg.TTS, cfg.Proxy)
	case wire.Action_STOP_VOICE:
		// 正在试听时窗口发送取消；其他时间中断当前播报，继续接收新事件。
		if err := b.feed.ClearVoiceQueue(); err != nil {
			return err
		}
		out.Notice = fmt.Sprintf(i18n.T(i18n.TUILogOperationSucceeded), i18n.T(i18n.OutputTTSStop))
	case wire.Action_INSTALL_VOICE_MODEL, wire.Action_VERIFY_VOICE_MODEL:
		appDir, err := helperpath.ApplicationDir()
		if err != nil {
			return err
		}
		err = app.VoiceModel(ctx, appDir, b.store.Config().Proxy, req.Provider, req.Action == wire.Action_INSTALL_VOICE_MODEL, func(p models.Progress) {
			if b.progress != nil {
				b.progress(req.Id, p)
			}
		})
		out.Outputs = b.outputsSnapshot()
		if err == nil {
			out.Notice = i18n.T(i18n.TTSModelVerifyDone)
			if req.Action == wire.Action_INSTALL_VOICE_MODEL {
				out.Notice = i18n.T(i18n.TTSModelDone)
			}
		}
		return err
	case wire.Action_SAVE_VOICE_KEY:
		provider, ok := tts.ProviderByID(req.Provider)
		if !ok {
			return errors.New(i18n.T(i18n.NativeUnsupportedVoice))
		}
		for _, field := range provider.Fields {
			if field.Secret {
				if strings.TrimSpace(req.Secret) == "" && req.Secret != "" {
					return errors.New(i18n.T(i18n.NativeEmptyKey))
				}
				if err := b.store.SetTTSSecret(provider.ID, field.ID, req.Secret); err != nil {
					return err
				}
				out.Notice = i18n.T(i18n.NativeKeySaved)
				if req.Secret == "" {
					out.Notice = i18n.T(i18n.NativeKeyDeleted)
				}
				return nil
			}
		}
		return errors.New(i18n.T(i18n.NativeNoKey))
	default:
		return errors.New(i18n.T(i18n.NativeUnknownOutput))
	}
	return nil
}
