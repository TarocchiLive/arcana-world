package app

import (
	"encoding/json"
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"arcana-world/internal/danmaku"
	"arcana-world/internal/overlay"
	"arcana-world/internal/presentation"
)

func TestPanelChatPreservesCustomTextAndSpeakerPrivacy(t *testing.T) {
	dir := t.TempDir()
	templatesDir := filepath.Join(dir, "templates")
	if err := os.Mkdir(templatesDir, 0700); err != nil {
		t.Fatal(err)
	}
	const source = `chat: '{{if eq .User "星河"}}动态｜{{with .User}}{{.}}{{end}} {{.Text}}{{else}}{{.Text}}{{end}}'` + "\n"
	if err := os.WriteFile(filepath.Join(templatesDir, "overlay.zh-CN.yaml"), []byte(source), 0600); err != nil {
		t.Fatal(err)
	}
	templates, problems := presentation.LoadTemplates(dir, false)
	if len(problems) != 0 {
		t.Fatal(problems)
	}
	var entries []danmaku.Event
	for _, raw := range []string{
		`{"cmd":"LIVE_OPEN_PLATFORM_DM","data":{"msg":"匿名 在正文中","uname":"匿名","uface":"https://example.test/private.jpg","fans_medal_name":"私人牌","fans_medal_level":99,"fans_medal_wearing_status":true,"is_mystery":true}}`,
		`{"cmd":"LIVE_OPEN_PLATFORM_DM","data":{"msg":"桃子 在正文中","uname":"桃子","fans_medal_name":"未佩戴","fans_medal_level":10,"fans_medal_wearing_status":false}}`,
		`{"cmd":"LIVE_OPEN_PLATFORM_DM_MIRROR","data":{"msg":"星河也在正文中","uname":"星河","uface":"https://example.test/face.jpg","fans_medal_name":"远方","fans_medal_level":12,"fans_medal_wearing_status":true}}`,
	} {
		for entry := range danmaku.Project(1, []byte(raw)) {
			entries = append(entries, entry)
		}
	}
	// TUI 可按接收时间混排不同房间的同序号事件。
	entries[0].RoomID, entries[0].Sequence = 2, 7
	entries[1].Sequence = 7
	base := overlay.DefaultConfig()
	base.Backend, base.Text, base.TextRoles = overlay.BackendGPUI, "状态", "n"
	cfg := (&panelChat{base: base, limit: 10}).render(templates, entries, func(err error) {
		if err != nil {
			t.Fatal(err)
		}
	})
	raw, err := json.Marshal(struct {
		overlay.Config
		Unlocked bool `json:"unlocked"`
	}{cfg, true})
	if err != nil {
		t.Fatal(err)
	}
	var wire struct {
		Text         string                `json:"text"`
		Roles        string                `json:"text_roles"`
		ChatMessages []overlay.ChatMessage `json:"chat_messages"`
		Unlocked     bool                  `json:"unlocked"`
	}
	if err := json.Unmarshal(raw, &wire); err != nil {
		t.Fatal(err)
	}
	if wire.Text != "状态\n\n动态｜星河 星河也在正文中\n桃子 在正文中\n匿名 在正文中" || wire.Roles != "nnnnn" || !wire.Unlocked {
		t.Fatalf("wrong helper snapshot: %s", raw)
	}
	want := [...]overlay.ChatMessage{
		{Line: 2, Username: "星河", AvatarURL: "https://example.test/face.jpg", MedalName: "远方", MedalLevel: 12, NameStart: len("动态｜"), NameEnd: len("动态｜星河")},
		{Line: 3, Username: "桃子", RoomID: 1, Sequence: 7},
		{Line: 4, Username: "匿名", RoomID: 2, Sequence: 7},
	}
	if len(wire.ChatMessages) != len(want) {
		t.Fatalf("wrong message count: %s", raw)
	}
	for i, expected := range want {
		if !reflect.DeepEqual(wire.ChatMessages[i], expected) {
			t.Errorf("row %d: got %+v, want %+v", i, wire.ChatMessages[i], expected)
		}
	}
}
