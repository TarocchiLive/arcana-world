package app

import (
	"encoding/json"
	"errors"
	"net"
	"net/netip"
	"strconv"

	"arcana-world/internal/broadcast"
	"arcana-world/internal/danmaku"
	"arcana-world/internal/domain"
	"arcana-world/internal/i18n"
	"arcana-world/internal/presentation"
)

// ValidBroadcastAddress 只接受 IP 或 localhost 加端口：空主机会绑定所有网卡，主机名需要 DNS 查询。
func ValidBroadcastAddress(addr string) bool {
	_, ok := broadcastAddress(addr)
	return ok
}

func broadcastAddress(addr string) (string, bool) {
	host, port, err := net.SplitHostPort(addr)
	if err != nil {
		return "", false
	}
	if n, err := strconv.Atoi(port); err != nil || n < 1 || n > 65535 {
		return "", false
	}
	if host == "localhost" {
		return net.JoinHostPort("127.0.0.1", port), true
	}
	ip, err := netip.ParseAddr(host)
	return addr, err == nil && ip.Zone() == ""
}

func ListenBroadcast(addr, token string) (*broadcast.Server, error) {
	addr, ok := broadcastAddress(addr)
	if !ok {
		return nil, errors.New(i18n.T(i18n.TUISettingsWebSocketAddrInvalid))
	}
	return broadcast.Listen(addr, token)
}

// SetBroadcast 在完成过滤后才允许把实时帧交给广播服务。
func SetBroadcast(listener *danmaku.Listener, server *broadcast.Server, words domain.Blocklist) {
	if server == nil {
		listener.SetBroadcast(nil)
		return
	}
	blocked := presentation.DisplayMatcher(words)
	listener.SetBroadcast(func(room int64, raw json.RawMessage) func() {
		if !server.Connected() {
			return nil
		}
		forward := false
		for e := range danmaku.Project(room, raw) {
			if blocked.Blocks(e) {
				return nil
			}
			forward = forward || broadcastEvent(e)
		}
		if !forward {
			return nil
		}
		return server.Prepare(room, raw)
	})
}

// broadcastEvent 明确对外广播范围，不随界面事件目录的增减改变。
func broadcastEvent(e danmaku.Event) bool {
	switch e.Kind {
	case "chat", "gift", "sc", "guard", "delete",
		"enter", "follow", "like", "share", "special_follow", "mutual_follow",
		"live", "preparing", "room_change", "room_block", "cut_off":
		return true
	case "detail":
		switch e.Text {
		case "USER_TOAST_MSG", "GUIARD_MSG", "LIVE_OPEN_PLATFORM_SEND_GIFT",
			"LIVE_OPEN_PLATFORM_GUARD", "RECALL_DANMU_MSG", "WARNING",
			"ROOM_SILENT_ON", "ROOM_SILENT_OFF", "room_admin_entrance", "ROOM_ADMIN_REVOKE":
			return true
		}
	}
	return false
}
