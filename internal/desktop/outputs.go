//go:build nativegui && cgo

package desktop

import (
	"context"
	"errors"
	"fmt"
	"slices"
	"strings"
	"time"

	"arcana-world/internal/app"
	"arcana-world/internal/helperpath"
	"arcana-world/internal/i18n"
	"arcana-world/internal/ipc/wire"
	"arcana-world/internal/journal"
	"arcana-world/internal/overlay"
	"arcana-world/internal/presentation"
	"arcana-world/internal/tts"
	"arcana-world/internal/tts/models"
)

type outputState struct {
	voiceEnabled   bool // 仅本次会话，和终端一致。
	voiceHeld      bool // 试听、安装或校验期间停止实时播报。
	overlayPreview bool // 请求的浮层预览；实际状态以 feed.Status 为准。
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
		p.ModelStatus = status.String()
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

func (b *backend) prepareVoice(ctx context.Context, r *wire.Request, out *wire.Reply) error {
	if err := ctx.Err(); err != nil {
		return err
	}
	if b.voiceHeld {
		return errors.New(i18n.T(i18n.NativeVoiceJobRunning))
	}
	job, err := b.voiceJob(r)
	if err != nil {
		return err
	}
	if err := b.feed.StopVoice(); err != nil {
		// 旧进程清理失败也已移除播报器，按已保存的设置恢复实时输出。
		return errors.Join(err, b.syncFeed())
	}
	b.voiceHeld, b.prepared = true, job
	out.State.Job = job.snapshot()
	return nil
}

func (b *backend) voiceJob(r *wire.Request) (*backgroundJob, error) {
	cfg := b.store.Config()
	job := &backgroundJob{id: r.Id, budget: 45 * time.Minute}
	var task *app.VoiceJob
	var err error
	switch c := r.Command.(type) {
	case *wire.Request_PreviewVoice:
		if b.options.TTS != nil && !*b.options.TTS {
			return nil, errors.New(i18n.T(i18n.NativeVoiceDisabled))
		}
		job.kind, job.provider, job.budget = wire.JobKind_PREVIEW_VOICE, cfg.TTS.Provider, 3*time.Minute
		task, err = app.NewPreviewJob(b.store, cfg.TTS, cfg.Proxy)
	case *wire.Request_InstallVoiceModel:
		job.kind, job.provider = wire.JobKind_INSTALL_MODEL, c.InstallVoiceModel
		job.progress = app.VoiceModelProgress(models.Progress{})
		task, err = newModelJob(cfg.Proxy, job.provider, true)
	case *wire.Request_VerifyVoiceModel:
		job.kind, job.provider = wire.JobKind_VERIFY_MODEL, c.VerifyVoiceModel
		job.progress = app.VoiceModelProgress(models.Progress{Stage: "verifying"})
		task, err = newModelJob(cfg.Proxy, job.provider, false)
	}
	if err != nil {
		return nil, err
	}
	job.run = task.Run
	return job, nil
}

func newModelJob(proxy, provider string, install bool) (*app.VoiceJob, error) {
	appDir, err := helperpath.ApplicationDir()
	if err != nil {
		return nil, err
	}
	return app.NewModelJob(appDir, proxy, provider, install)
}

// 语音任务结束后恢复播报。只重配输出，不触碰账号、监听器和弹幕流。
func (b *backend) finishVoice(job *backgroundJob) *wire.Push {
	b.voiceHeld = false
	b.overlayPreview = b.feed.Status().Preview
	done := job.completed()
	var notice string
	if job.err == nil {
		switch job.kind {
		case wire.JobKind_INSTALL_MODEL:
			notice = i18n.T(i18n.TTSModelDone)
		case wire.JobKind_VERIFY_MODEL:
			notice = i18n.T(i18n.TTSModelVerifyDone)
		}
	}
	if err := b.syncOutput(b.store.Config()); err != nil {
		notice = strings.TrimSpace(notice + " " + err.Error())
	}
	if job.kind != wire.JobKind_PREVIEW_VOICE {
		done.Outputs = b.outputsSnapshot()
	}
	return &wire.Push{Notice: presentation.PlainText(journal.Redact(notice), 512), Body: &wire.Push_Job{Job: done}}
}

func (b *backend) outputCommand(ctx context.Context, req *wire.Request, out *wire.Reply) error {
	if err := ctx.Err(); err != nil {
		return err
	}
	switch c := req.Command.(type) {
	case *wire.Request_SaveOutputs:
		o := c.SaveOutputs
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
		out.State.Outputs = b.outputsSnapshot()
		out.Notice = i18n.T(i18n.NativeOutputsSaved)
	case *wire.Request_ChooseDisplays:
		settings := b.store.Config().Overlay
		setDisplaySelection(&settings, c.ChooseDisplays)
		displays, err := app.OutputDisplays(ctx, b.options.OverlayExecutable, settings)
		if err != nil {
			return err
		}
		entries := make([]*wire.Display, len(displays))
		for i, d := range displays {
			entries[i] = &wire.Display{Id: d.ID, Label: presentation.PlainText(d.Name, 256), Selected: d.Selected}
		}
		out.Result = &wire.Reply_Displays{Displays: &wire.Displays{Entries: entries}}
	case *wire.Request_StopVoice:
		// 只中断当前播报，继续接收新事件；试听由窗口取消对应任务。
		if err := b.feed.ClearVoiceQueue(); err != nil {
			return err
		}
		out.Notice = fmt.Sprintf(i18n.T(i18n.TUILogOperationSucceeded), i18n.T(i18n.OutputTTSStop))
	case *wire.Request_SaveVoiceKey:
		key := c.SaveVoiceKey
		provider, ok := tts.ProviderByID(key.Provider)
		if !ok {
			return errors.New(i18n.T(i18n.NativeUnsupportedVoice))
		}
		for _, field := range provider.Fields {
			if field.Secret {
				if strings.TrimSpace(key.Secret) == "" && key.Secret != "" {
					return errors.New(i18n.T(i18n.NativeEmptyKey))
				}
				if err := b.store.SetTTSSecret(provider.ID, field.ID, key.Secret); err != nil {
					return err
				}
				out.Notice = i18n.T(i18n.NativeKeySaved)
				if key.Secret == "" {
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
