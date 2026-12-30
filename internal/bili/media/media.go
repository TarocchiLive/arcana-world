// Package media 处理公开直播图片来源，不携带账号信息。
package media

import (
	"context"
	"encoding/json"
	"io"
	"net/http"
	"net/url"
	"strconv"
	"strings"
	"sync"
	"time"
)

// PublicURL 只允许公开静态 CDN 路径，不转发凭据、查询或用户地址。
func PublicURL(raw string) string {
	if raw == "" || len(raw) > 2048 {
		return ""
	}
	u, err := url.Parse(raw)
	if err != nil || u.User != nil || u.Host != u.Hostname() || u.RawQuery != "" || u.ForceQuery || u.Fragment != "" || !strings.HasPrefix(u.Path, "/bfs/") {
		return ""
	}
	if !(u.Scheme == "http" || u.Scheme == "https" || u.Scheme == "" && strings.HasPrefix(raw, "//")) {
		return ""
	}
	host := strings.ToLower(u.Host)
	if host != "hdslb.com" && !strings.HasSuffix(host, ".hdslb.com") && host != "biliimg.com" && !strings.HasSuffix(host, ".biliimg.com") {
		return ""
	}
	u.Scheme, u.Host = "https", host
	return u.String()
}

// 优先使用推送自带的图片，否则等物品可见时再查公开目录。
func GiftIcon(icon, id string) string {
	if icon != "" {
		return icon
	}
	if n, err := strconv.ParseUint(id, 10, 64); err == nil && n != 0 {
		return "gift:" + id
	}
	return ""
}

// 直播间大航海榜的 .guard-icon.guard-level-{1,2,3} 使用身份徽章。
// 礼物目录的 guard_resources.img 是头像框，不是徽章。
func MembershipIcon(tier string) string {
	const base = "https://i1.hdslb.com/bfs/static/blive/blfe-live-room/static/img/icon.guard-thumb-"
	switch tier {
	case "总督", "Governor":
		return base + "01.df17872..png"
	case "提督", "Admiral":
		return base + "02.1572e59..png"
	case "舰长", "Captain":
		return base + "03.4247eb0..png"
	}
	return ""
}

const catalogURL = "https://api.live.bilibili.com/xlive/web-room/v1/giftPanel/giftConfig?platform=pc"

// Loader 的目录按进程复用。并发缺失只刷新一次；失败时保留旧目录并暂缓重试。
type Loader struct {
	client  http.Client
	mu      sync.Mutex
	icons   map[string]string
	refresh time.Time
}

func New(transport http.RoundTripper) *Loader {
	return &Loader{client: http.Client{Transport: transport, Timeout: 8 * time.Second,
		CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse },
	}}
}

func (l *Loader) get(ctx context.Context, address string, limit int64) []byte {
	if address == "" {
		return nil
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, address, nil)
	if err != nil {
		return nil
	}
	resp, err := l.client.Do(req)
	if err != nil {
		return nil
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK || resp.ContentLength > limit {
		return nil
	}
	data, err := io.ReadAll(io.LimitReader(resp.Body, limit+1))
	if err != nil || int64(len(data)) > limit {
		return nil
	}
	return data
}

func (l *Loader) icon(ctx context.Context, key string) string {
	l.mu.Lock()
	defer l.mu.Unlock()
	if time.Now().Before(l.refresh) {
		return l.icons[key]
	}
	var result struct {
		Code int `json:"code"`
		Data struct {
			Gifts []struct {
				ID    uint64 `json:"id"`
				Image string `json:"img_basic"`
			} `json:"list"`
		} `json:"data"`
	}
	data := l.get(ctx, catalogURL, 8<<20)
	if json.Unmarshal(data, &result) != nil || result.Code != 0 || len(result.Data.Gifts) == 0 {
		l.refresh = time.Now().Add(time.Minute)
		return l.icons[key]
	}
	l.icons = make(map[string]string, len(result.Data.Gifts))
	for _, g := range result.Data.Gifts {
		l.icons["gift:"+strconv.FormatUint(g.ID, 10)] = g.Image
	}
	l.refresh = time.Now().Add(time.Hour)
	return l.icons[key]
}

func (l *Loader) Load(ctx context.Context, source string) []byte {
	if strings.HasPrefix(source, "gift:") {
		source = l.icon(ctx, source)
	}
	return l.get(ctx, PublicURL(source), 2<<20)
}
