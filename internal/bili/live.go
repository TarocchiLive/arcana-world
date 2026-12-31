// SPDX-License-Identifier: GPL-3.0-only
package bili

import (
	"arcana-world/internal/i18n"
	"arcana-world/internal/journal"

	"context"
	"errors"
	"fmt"
	"net/http"
	"net/url"
	"strconv"
	"strings"
	"time"

	"arcana-world/internal/domain"
)

const preLiveInfo = "/xlive/app-blink/v1/preLive/UpdatePreLiveInfo"

// committedError 保留远端已提交、后续处理失败的区别，且不丢失原始错误链。
type committedError struct{ error }

func (e *committedError) Unwrap() error { return e.error }

// Committed 仅在平台已确认提交、调用却报告后续错误时返回 true。
func Committed(err error) bool {
	var applied *committedError
	return errors.As(err, &applied)
}

// uncertainError 标记写入请求已发出、但没有收到平台结果的错误。
type uncertainError struct{ error }

func (e *uncertainError) Unwrap() error { return e.error }

// Uncertain 表示请求可能已在平台生效，只有重新查询才能确认。
func Uncertain(err error) bool {
	var pending *uncertainError
	return errors.As(err, &pending)
}

func (c *Client) Room(ctx context.Context) (domain.Room, error) {
	var room domain.Room
	if err := c.call(ctx, http.MethodGet, c.LiveBase, "/xlive/app-blink/v1/index/GetRoomPreLiveStatus", signed(nil, "access_key"), nil, false, false, nil); err != nil {
		return room, err
	}
	var pre struct {
		Title string `json:"title"`
		Cover struct {
			URL    string `json:"url"`
			Status *int   `json:"auditStatus"`
			Reason string `json:"auditReason"`
		} `json:"cover"`
	}
	p := signed(values("area", "true", "cover", "true", "coverVertical", "true", "liveDirectionType", "0", "mobi_app", "pc_link", "schedule", "true", "title", "true"))
	if err := c.call(ctx, http.MethodGet, c.LiveBase, "/xlive/app-blink/v1/preLive/PreLive", p, nil, false, false, &pre); err != nil {
		return room, err
	}
	var info struct {
		ID     integer `json:"room_id"`
		Parent string  `json:"parent_name"`
		Area   string  `json:"area_v2_name"`
		AreaID integer `json:"area_v2_id"`
		Live   *int    `json:"live_status"`
	}
	uid := c.account.Cookies["DedeUserID"]
	if uid == "" {
		return room, errors.New(i18n.T(i18n.BiliSignInRequired))
	}
	if err := c.call(ctx, http.MethodGet, c.LiveBase, "/xlive/app-blink/v1/room/GetInfo", signed(values("uId", uid)), nil, false, false, &info); err != nil {
		return room, err
	}
	if info.ID <= 0 || info.Live == nil || pre.Cover.Status == nil {
		logger.Error("room info response incomplete", "has_room_id", info.ID > 0, "has_live_status", info.Live != nil, "has_cover_status", pre.Cover.Status != nil)
		return room, errors.New(i18n.T(i18n.BiliRoomResponseIncomplete))
	}
	var announcement struct {
		Announces map[string]struct {
			Content string `json:"content"`
		} `json:"announces"`
	}
	if err := c.call(ctx, http.MethodGet, c.LiveBase, "/xlive/app-blink/v1/room/AnnounceInfo", signed(nil), nil, false, false, &announcement); err != nil {
		return room, err
	}
	status := i18n.T(i18n.BiliCoverReviewUnknown)
	switch *pre.Cover.Status {
	case -1:
		status = i18n.T(i18n.BiliCoverRejected)
	case 0:
		status = i18n.T(i18n.BiliCoverUnderReview)
	case 1:
		status = i18n.T(i18n.BiliCoverApproved)
	}
	room = domain.Room{ID: int64(info.ID), Title: pre.Title, AreaID: int64(info.AreaID), AreaName: info.Area, ParentName: info.Parent, Live: *info.Live == 1, CoverURL: pre.Cover.URL, CoverStatus: status, Announcement: announcement.Announces["1"].Content}
	c.roomID = room.ID
	return room, nil
}
func (c *Client) Areas(ctx context.Context) ([]domain.Area, error) {
	var d struct {
		Parents []struct {
			Name string `json:"name"`
			List []struct {
				ID   integer `json:"id"`
				Name string  `json:"name"`
			} `json:"list"`
		} `json:"area_v1_info"`
	}
	if err := c.call(ctx, http.MethodGet, c.LiveBase, "/xlive/app-blink/v1/preLive/GetAreaListForLive", signed(nil), nil, false, false, &d); err != nil {
		return nil, err
	}
	if d.Parents == nil {
		logger.Error("area list response incomplete")
		return nil, errors.New(i18n.T(i18n.BiliCategoriesIncomplete))
	}
	areas := make([]domain.Area, 0)
	for _, parent := range d.Parents {
		for _, area := range parent.List {
			if area.ID <= 0 || area.Name == "" || parent.Name == "" {
				logger.Error("area list entry invalid", "parent", parent.Name, "area_id", int64(area.ID))
				return nil, errors.New(i18n.T(i18n.BiliCategoryInvalid))
			}
			areas = append(areas, domain.Area{ID: int64(area.ID), Name: area.Name, Parent: parent.Name})
		}
	}
	return areas, nil
}
func (c *Client) Start(ctx context.Context, roomID, areaID int64, protocol string) (domain.Stream, error) {
	if roomID <= 0 || areaID <= 0 {
		return domain.Stream{}, errors.New(i18n.T(i18n.BiliRoomCategoryInvalid))
	}
	if protocol != "rtmp" && protocol != "srt" && protocol != "srt-fallback" && protocol != "rtmpsrt" {
		return domain.Stream{}, errors.New(i18n.T(i18n.BiliStreamProtocolInvalid))
	}
	if err := c.ensureDevice(ctx); err != nil {
		logger.Error("start live failed", "room", roomID, "area", areaID, "stage", "device", "err", err)
		return domain.Stream{}, err
	}
	p, err := c.csrf(values("room_id", decimal(roomID), "area_v2", decimal(areaID), "type", "2"))
	if err != nil {
		return domain.Stream{}, err
	}
	if protocol == "rtmpsrt" {
		p.Set("recommend_protocol", "rtmpsrt")
	}
	p = signed(p)
	e, _, err := c.request(ctx, http.MethodPost, c.LiveBase, "/room/v1/Room/startLive", nil, strings.NewReader(encode(p)), "application/x-www-form-urlencoded", false, false)
	if err != nil {
		logger.Error("start live failed", "room", roomID, "area", areaID, "err", err)
		return domain.Stream{}, &uncertainError{err}
	}
	c.roomID = roomID
	if *e.Code == 60024 || *e.Code == 60043 {
		var d struct {
			QR   string `json:"qr"`
			Risk struct {
				Voucher string `json:"v_voucher"`
			} `json:"risk_extra"`
		}
		if err = decode("/room/v1/Room/startLive", e.Data, &d); err != nil {
			return domain.Stream{}, err
		}
		logger.Warn("start live requires identity verification", "room", roomID, "area", areaID, "code", *e.Code)
		challenge := &domain.FaceChallenge{URL: d.QR, Voucher: d.Risk.Voucher, Message: i18n.T(i18n.BiliIdentityVerificationPrompt)}
		if *e.Code == 60024 && !validLink(challenge.URL) {
			return domain.Stream{}, errors.New(i18n.T(i18n.BiliIdentityLinkInvalid))
		}
		if *e.Code == 60043 && challenge.Voucher == "" {
			return domain.Stream{}, errors.New(i18n.T(i18n.BiliIdentityVoucherMissing))
		}
		return domain.Stream{}, challenge
	}
	if err = e.check(i18n.T(i18n.BiliStartLiveRoom)); err != nil {
		logCheck("/room/v1/Room/startLive", e, err)
		logger.Error("start live failed", "room", roomID, "area", areaID, "code", *e.Code, "err", err)
		return domain.Stream{}, err
	}
	var d struct {
		RTMP struct {
			Addr string `json:"addr"`
			Code string `json:"code"`
		} `json:"rtmp"`
		Protocols       []streamProtocol `json:"protocols"`
		ProtocolsBackup []streamProtocol `json:"protocols_backup"`
	}
	if err = decode("/room/v1/Room/startLive", e.Data, &d); err != nil {
		return domain.Stream{}, &committedError{err}
	}
	// 推流码是机密：登记后任何日志都会将其替换为 [REDACTED]。
	journal.AddSecrets(d.RTMP.Code)
	for _, p := range d.Protocols {
		journal.AddSecrets(p.Code)
	}
	if protocol == "rtmpsrt" {
		for _, records := range [][]streamProtocol{d.Protocols, d.ProtocolsBackup} {
			for _, p := range records {
				journal.AddSecrets(p.Code, p.NewLink)
				if !strings.EqualFold(p.Protocol, "rtmpsrt") && !(strings.EqualFold(p.Protocol, "srt") && strings.HasPrefix(p.Addr, "rtmpsrt://")) {
					continue
				}
				address, key := c.resolveStreamLink(ctx, p)
				if ctx.Err() != nil {
					return domain.Stream{}, &committedError{ctx.Err()}
				}
				if usableRTMPSRTEndpoint(address, key) {
					logger.Info("live started", "room", roomID, "area", areaID, "protocol", "rtmpsrt")
					return domain.Stream{Address: address, Key: key, Protocol: "rtmpsrt"}, nil
				}
			}
		}
		if ctx.Err() != nil {
			return domain.Stream{}, &committedError{ctx.Err()}
		}
		return domain.Stream{}, &committedError{errors.New(i18n.T(i18n.BiliRTMPSRTUrlMissing))}
	}
	if protocol != "rtmp" {
		for _, p := range d.Protocols {
			if strings.EqualFold(p.Protocol, "srt") && usableStreamEndpoint(p.Addr, p.Code, true) {
				logger.Info("live started", "room", roomID, "area", areaID, "protocol", "srt", "requested_protocol", protocol)
				return domain.Stream{Address: p.Addr, Key: p.Code, Protocol: "srt"}, nil
			}
		}
	}
	if protocol == "srt" {
		logger.Error("start live response has no srt stream", "room", roomID, "area", areaID)
		return domain.Stream{}, &committedError{errors.New(i18n.T(i18n.BiliSrtUrlMissing))}
	}
	if !usableStreamEndpoint(d.RTMP.Addr, d.RTMP.Code, false) {
		logger.Error("start live response has no usable rtmp stream", "room", roomID, "area", areaID)
		return domain.Stream{}, &committedError{errors.New(i18n.T(i18n.BiliStreamUrlMissing))}
	}
	result := domain.Stream{Address: d.RTMP.Addr, Key: d.RTMP.Code, Protocol: "rtmp"}
	logger.Info("live started", "room", roomID, "area", areaID, "protocol", "rtmp", "requested_protocol", protocol)
	if protocol == "srt-fallback" {
		result.Warning = i18n.T(i18n.BiliSrtFallback)
	}
	return result, nil
}

// 只选择 OBS 可用的地址；不改写平台返回的协议、路径或密钥。
func usableStreamEndpoint(address, key string, srt bool) bool {
	if strings.TrimSpace(key) == "" || strings.ContainsAny(address, " \t\r\n") {
		return false
	}
	u, err := url.Parse(address)
	if err != nil || u.Hostname() == "" || u.User != nil || u.Fragment != "" {
		return false
	}
	if srt {
		if u.Scheme != "srt" {
			return false
		}
	} else if u.Scheme != "rtmp" && u.Scheme != "rtmps" {
		return false
	}
	if strings.HasSuffix(u.Host, ":") {
		return false
	}
	if port := u.Port(); port != "" {
		n, err := strconv.Atoi(port)
		if err != nil || n < 1 || n > 65535 {
			return false
		}
	}
	return true
}
func (c *Client) Stop(ctx context.Context, roomID int64) error {
	if roomID <= 0 {
		return errors.New(i18n.T(i18n.BiliRoomIdInvalid))
	}
	p, err := c.csrf(signed(values("room_id", decimal(roomID))))
	if err != nil {
		return err
	}
	if err = c.call(ctx, http.MethodPost, c.LiveBase, "/room/v1/Room/stopLive", nil, p, false, false, nil); err != nil {
		logger.Error("stop live failed", "room", roomID, "err", err)
		return err
	}
	logger.Info("live stopped", "room", roomID)
	return nil
}
func (c *Client) SetTitle(ctx context.Context, roomID int64, title string) error {
	if roomID <= 0 || strings.TrimSpace(title) == "" {
		return errors.New(i18n.T(i18n.BiliRoomTitleInvalid))
	}
	p, err := c.csrf(values("mobi_app", "pc_link", "room_id", decimal(roomID), "title", title))
	if err != nil {
		return err
	}
	return c.call(ctx, http.MethodPost, c.LiveBase, preLiveInfo, signed(nil), p, false, false, nil)
}
func (c *Client) SetArea(ctx context.Context, roomID, areaID int64) error {
	if roomID <= 0 || areaID <= 0 {
		return errors.New(i18n.T(i18n.BiliRoomCategoryInvalid))
	}
	p, err := c.csrf(values("area_id", decimal(areaID), "build", build, "platform", "pc_link", "room_id", decimal(roomID)))
	if err != nil {
		return err
	}
	return c.call(ctx, http.MethodPost, c.LiveBase, "/xlive/app-blink/v2/room/AnchorChangeRoomArea", signed(nil), p, false, false, nil)
}
func (c *Client) SetAnnouncement(ctx context.Context, roomID int64, content string) error {
	if roomID <= 0 {
		return errors.New(i18n.T(i18n.BiliRoomIdInvalid))
	}
	// AnnounceCommit 使用已认证的主播身份，而不是 room_id 字段。
	p, err := c.csrf(signed(nil))
	if err != nil {
		return err
	}
	p.Set("content", content)
	p.Set("type", "1")
	return c.call(ctx, http.MethodPost, c.LiveBase, "/xlive/app-blink/v1/room/AnnounceCommit", nil, p, false, false, nil)
}

// SendDanmaku 使用已登录账号发送普通滚动弹幕。
func (c *Client) SendDanmaku(ctx context.Context, roomID int64, text string) error {
	if roomID <= 0 {
		return errors.New(i18n.T(i18n.BiliRoomIdInvalid))
	}
	if strings.TrimSpace(text) == "" {
		return errors.New(i18n.T(i18n.BiliDanmakuEmpty))
	}
	p, err := c.csrf(values(
		"roomid", decimal(roomID), "msg", text,
		"color", "16777215", "fontsize", "25", "mode", "1",
		"rnd", decimal(time.Now().Unix()), "bubble", "0",
	))
	if err != nil {
		return err
	}
	const path = "/msg/send"
	e, _, err := c.request(ctx, http.MethodPost, c.LiveBase, path, nil,
		strings.NewReader(encode(p)), "application/x-www-form-urlencoded", false, true)
	if err != nil {
		return err
	}
	if err := e.check(path); err != nil {
		logCheck(path, e, err)
		return err
	}
	// 此接口可能以状态码零和非空消息表示内容被拒绝。
	// 服务端原始消息可能含敏感输入，不直接展示，也不写入日志。
	if e.Message != "" {
		logger.Warn("danmaku send rejected", "room", roomID)
		return errors.New(i18n.T(i18n.BiliDanmakuRejected))
	}
	return nil
}

// StreamDelay 的范围只适用于开启延时，0 始终表示关闭。
type StreamDelay struct {
	Seconds, Min, Max int
}

func (c *Client) TimeShift(ctx context.Context) (StreamDelay, error) {
	if c.roomID == 0 {
		if _, err := c.Room(ctx); err != nil {
			return StreamDelay{}, err
		}
	}
	p, err := c.csrf(values("room_id", decimal(c.roomID)))
	if err != nil {
		return StreamDelay{}, err
	}
	var d struct {
		Shift *int `json:"time_shift"`
		Min   *int `json:"min_time_shift"`
		Max   *int `json:"max_time_shift"`
	}
	if err = c.call(ctx, http.MethodGet, c.LiveBase, "/xlive/app-blink/v1/upStreamConfig/GetAnchorSelfStreamTimeShift", signed(p), nil, false, false, &d); err != nil {
		return StreamDelay{}, err
	}
	if d.Shift == nil || d.Min == nil || d.Max == nil || *d.Shift < 0 || *d.Min < 0 || *d.Min > *d.Max {
		logger.Error("time shift response invalid", "room", c.roomID)
		return StreamDelay{}, errors.New(i18n.T(i18n.BiliStreamDelayResponseInvalid))
	}
	logger.Debug("stream delay read", "seconds", *d.Shift, "min", *d.Min, "max", *d.Max)
	return StreamDelay{Seconds: *d.Shift, Min: *d.Min, Max: *d.Max}, nil
}

func (c *Client) SetTimeShift(ctx context.Context, shift int) error {
	delay, err := c.TimeShift(ctx)
	if err != nil {
		return err
	}
	logger.Debug("stream delay requested", "seconds", shift)
	if shift != 0 && (shift < delay.Min || shift > delay.Max) {
		return fmt.Errorf(i18n.T(i18n.BiliStreamDelayOutOfRange), delay.Min, delay.Max)
	}
	p, err := c.csrf(values("room_id", decimal(c.roomID), "time_shift", decimal(int64(shift))))
	if err != nil {
		return err
	}
	return c.call(ctx, http.MethodPost, c.LiveBase, "/xlive/app-blink/v1/upStreamConfig/SetAnchorSelfStreamTimeShift", nil, signed(p), false, false, nil)
}
