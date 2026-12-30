package app

import (
	"slices"

	"arcana-world/internal/danmaku"
	"arcana-world/internal/presentation"
	"arcana-world/internal/tts"
)

const voiceBatch = 64

// VoiceCursor 在房间切换或播报器重启时建立基线，禁止重播历史。
// 终端任务在副本上读取，代次仍有效时才接收新游标。
type VoiceCursor struct {
	room   int64
	latest uint64
}

func (v VoiceCursor) Ready(room int64) bool { return v.room == room && room > 0 }

func (v *VoiceCursor) Read(h *danmaku.History, room int64) ([]danmaku.Event, error) {
	if !v.Ready(room) {
		latest, err := h.LatestSequence(room)
		if err == nil {
			v.room, v.latest = room, latest
		}
		return nil, err
	}
	entries, err := h.PageAfter(room, 0, v.latest, voiceBatch)
	if err == nil && len(entries) != 0 {
		v.latest = entries[0].Sequence
	}
	return entries, err
}

// 与浮层共用一次查询时，从完整快照切出新事件。入队前推进游标，避免被中止、屏蔽或队列满的消息重播。
func (v *VoiceCursor) fresh(room int64, entries []danmaku.Event) []danmaku.Event {
	if v.room != room {
		v.room, v.latest = room, 0
		if len(entries) != 0 {
			v.latest = entries[0].Sequence
		}
		return nil
	}
	count := 0
	for count < min(len(entries), voiceBatch) && entries[count].Sequence > v.latest {
		count++
	}
	if count != 0 {
		v.latest = entries[0].Sequence
	}
	return entries[:count]
}

// Speak 按接收顺序交付本批消息。模板错误不影响回退文本，但与播放错误分开提示。
func (v VoiceCursor) Speak(manager *tts.Manager, templates *presentation.TemplateSet, entries []danmaku.Event, disabled []string, muted presentation.BlockMatcher, templateError, playbackError func(error)) {
	for _, e := range slices.Backward(entries) {
		if e.RoomID != v.room || e.Deleted || !presentation.Enabled(disabled, e) || muted.Blocks(e) {
			continue
		}
		rendered, err := templates.RenderTTS(e)
		if err != nil {
			templateError(err)
		}
		text := presentation.PlainText(rendered, tts.MaxTextRunes-1)
		if text == "" {
			continue
		}
		switch err := manager.Enqueue(text); err {
		case tts.ErrClosed, tts.ErrStopping:
			return
		case nil, tts.ErrQueueFull:
		default:
			playbackError(err)
		}
	}
}
