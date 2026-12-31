//go:build nativegui && cgo

package desktop

import (
	"bytes"
	"context"
	"errors"
	"fmt"
	"image"
	"image/jpeg"
	"math"
	"strings"
	"sync"

	"golang.org/x/image/draw"

	"arcana-world/internal/app"
	"arcana-world/internal/bili"
	"arcana-world/internal/coverimage"
	"arcana-world/internal/domain"
	"arcana-world/internal/i18n"
	"arcana-world/internal/ipc/wire"
)

type roomState struct {
	verified  *domain.Account
	login     loginOperation
	areas     []domain.Area
	delay     *int32
	delayHint string
	stream    *domain.Stream
	cover     coverOperation
	thumbnail thumbnailLoad
}

type coverOperation struct {
	id    uint64
	draft *coverimage.Prepared
}

const (
	thumbnailWidth  = 352
	thumbnailHeight = 264
)

func (b *backend) invalidateRoom() {
	b.cancelThumbnail()
	b.roomState = roomState{}
}

// 缩略图由窗口持有。宿主只记住已交付或正在下载的地址；失败后下一次刷新可以重试。
type thumbnailLoad struct {
	url    string
	cancel context.CancelFunc
	failed <-chan struct{}
}

func (t thumbnailLoad) matches(url string) bool {
	select {
	case <-t.failed:
		return false
	default:
		return t.url == url
	}
}

func (b *backend) cancelThumbnail() {
	if b.thumbnail.cancel != nil {
		b.thumbnail.cancel()
	}
	b.thumbnail = thumbnailLoad{}
}

// 先交付房间，再由桥接层的任务组下载图片。后台任务不读取可变的账号或房间状态。
func (b *backend) publishThumbnail(ctx context.Context, tasks *sync.WaitGroup, push func(*wire.Push) bool, reply *wire.Reply) {
	id := reply.State.ThumbnailId
	if id == 0 {
		return
	}
	b.cancelThumbnail()
	ctx, cancel := context.WithCancel(ctx)
	client, url := b.client, b.room.CoverURL
	failed := make(chan struct{})
	b.thumbnail = thumbnailLoad{url: url, cancel: cancel, failed: failed}
	tasks.Go(func() {
		defer cancel()
		img, err := client.FetchCover(ctx, url)
		if err == nil && ctx.Err() == nil {
			var data []byte
			data, err = coverPreview(img, thumbnailWidth, thumbnailHeight)
			if err == nil && ctx.Err() == nil && push(&wire.Push{
				Generation: reply.Generation,
				Body:       &wire.Push_Thumbnail{Thumbnail: &wire.Thumbnail{Id: id, Jpeg: data}},
			}) {
				return
			}
		}
		close(failed)
	})
}

func coverPreview(img image.Image, width, height int) ([]byte, error) {
	size := img.Bounds().Size()
	if size.X > width || size.Y > height {
		scale := min(float64(width)/float64(size.X), float64(height)/float64(size.Y))
		thumb := image.NewRGBA(image.Rect(0, 0, max(1, int(float64(size.X)*scale)), max(1, int(float64(size.Y)*scale))))
		draw.ApproxBiLinear.Scale(thumb, thumb.Bounds(), img, img.Bounds(), draw.Src, nil)
		img = thumb
	}
	var buf bytes.Buffer
	if err := jpeg.Encode(&buf, img, nil); err != nil {
		return nil, err
	}
	return buf.Bytes(), nil
}

// adoptRoom 只接收平台查询结果，据此确认或解除退出时的停播责任。
func (b *backend) adoptRoom(room *domain.Room) {
	if b.room != nil && (room.ID != b.room.ID || room.CoverURL != b.room.CoverURL) {
		b.cancelThumbnail()
	}
	if b.room != nil && room.ID != b.room.ID {
		b.areas, b.delay, b.delayHint, b.stream = nil, nil, "", nil
		b.cover = coverOperation{}
	}
	// 首次取得房间资料时，监听器也可能已经独立连到了旧房间。
	if b.listener != nil && b.verified != nil {
		snap := b.listener.Snapshot()
		if snap.AccountUID == b.verified.UID && snap.RoomID > 0 && snap.RoomID != room.ID {
			b.listener.Retry()
		}
	}
	if !room.Live {
		b.stream, b.claim = nil, liveUnclaimed
	} else if b.claim == liveUncertain {
		b.claim = liveClaimed
	}
	b.room = room
}

func (b *backend) roomSnapshot() *wire.Room {
	r := b.room
	if r == nil {
		return nil
	}
	tags := make([]string, len(r.Tags))
	for i, tag := range r.Tags {
		tags[i] = tag.Content
	}
	return &wire.Room{
		Id: r.ID, Title: r.Title, Announcement: r.Announcement, Live: r.Live,
		Area: &wire.Area{Id: r.AreaID, Name: r.AreaName, Parent: r.ParentName},
		Tags: tags, TagsLoaded: r.Tags != nil, Delay: b.delay, DelayHint: b.delayHint, CoverStatus: r.CoverStatus,
		HasCover: r.CoverURL != "", StreamAvailable: b.stream != nil,
		RecentTitles: b.store.Config().RecentTitles,
	}
}

func (b *backend) queryRoom(ctx context.Context, initial bool, out *wire.Reply) error {
	state := out.State
	if b.verified == nil {
		uid := b.store.Config().ActiveUID
		defer func() { state.Identity = b.identity() }()
		state.RoomCleared = b.room == nil
		if uid == "" {
			if initial {
				return nil
			}
			return errors.New(i18n.T(i18n.TUIStatusSignInRequired))
		}
		account, err := b.session.RestoreAccount(ctx, b.client, uid)
		if err != nil {
			return err
		}
		b.verified = account
	}
	err := b.fetchRoom(ctx, out)
	if !initial && state.Room != nil {
		out.Notice = i18n.T(i18n.TUILogRoomRefreshed)
	}
	return err
}

func (b *backend) fetchRoom(ctx context.Context, out *wire.Reply) error {
	state := out.State
	room, err := app.FetchRoom(ctx, b.client)
	if room.ID == 0 {
		state.RoomCleared = b.room == nil
		return err
	}
	b.adoptRoom(&room)
	b.delay, b.delayHint = nil, ""
	delay, delayErr := b.client.TimeShift(ctx)
	if delayErr == nil {
		if delay.Seconds > math.MaxInt32 {
			delayErr = errors.New(i18n.T(i18n.BiliStreamDelayResponseInvalid))
		} else {
			b.delay = new(int32(delay.Seconds))
			b.delayHint = fmt.Sprintf(i18n.T(i18n.TUIFormDelay), delay.Min, delay.Max)
		}
	}
	state.RoomCleared = false
	state.Room = b.roomSnapshot()
	if state.Room.HasCover && !b.thumbnail.matches(room.CoverURL) {
		// 使用本次刷新编号区分同一账号、同一房间连续更换的封面。
		state.ThumbnailId = out.Id
	}
	return errors.Join(err, delayErr)
}

func (b *backend) roomCommand(ctx context.Context, req *wire.Request, out *wire.Reply) error {
	switch c := req.Command.(type) {
	case *wire.Request_Login:
		return b.beginLogin(ctx, req.Id, out)
	case *wire.Request_PollLogin, *wire.Request_CancelLogin, *wire.Request_ConfirmLogin, *wire.Request_LoginLink:
		return b.continueLogin(ctx, req, out)
	case *wire.Request_SwitchAccount, *wire.Request_DeleteAccount:
		return b.changeAccount(ctx, req, out)
	case *wire.Request_QueryRoom:
		return b.queryRoom(ctx, true, out)
	case *wire.Request_RefreshRoom:
		return b.queryRoom(ctx, false, out)
	case *wire.Request_CancelCover:
		if b.cover.id != 0 && c.CancelCover != b.cover.id {
			return errors.New(i18n.T(i18n.TUICoverEmpty))
		}
		b.cover = coverOperation{}
		out.Notice = i18n.T(i18n.TUIStatusOperationCanceled)
		return nil
	}
	if b.room == nil || b.verified == nil {
		return errors.New(i18n.T(i18n.TUIStatusRoomRequired))
	}
	switch c := req.Command.(type) {
	case *wire.Request_SaveRoom:
		changes := c.SaveRoom
		if changes.Title == nil && changes.Announcement == nil && changes.Tags == nil && changes.Delay == nil {
			return errors.New(i18n.T(i18n.TUIStatusNoEntries))
		}
		result, err := b.session.SaveRoom(ctx, b.client, b.room, app.RoomChanges{
			Title: changes.Title, Announcement: changes.Announcement, Tags: changes.Tags, Delay: changes.Delay,
		})
		if result.Delay != nil {
			b.delay = result.Delay
		}
		out.Notice, out.State.Room = result.Notice, b.roomSnapshot()
		return err
	case *wire.Request_ListAreas:
		return b.loadCategories(ctx, out)
	case *wire.Request_SetArea:
		return b.setArea(ctx, c.SetArea, out)
	case *wire.Request_OpenCover:
		if strings.TrimSpace(c.OpenCover) == "" {
			return errors.New(i18n.T(i18n.TUIValidationImagePath))
		}
		prepared, err := coverimage.PrepareJPEG(ctx, c.OpenCover)
		return b.keepCover(ctx, req.Id, prepared, err, out)
	case *wire.Request_ReframeCover:
		frame := c.ReframeCover.Framing
		if b.cover.draft == nil || c.ReframeCover.CoverId != b.cover.id || frame == nil {
			return errors.New(i18n.T(i18n.TUICoverEmpty))
		}
		prepared, err := b.cover.draft.Reframe(ctx, int(frame.Zoom), frame.X, frame.Y)
		return b.keepCover(ctx, req.Id, prepared, err, out)
	case *wire.Request_ViewCover:
		if b.room.CoverURL == "" {
			return errors.New(i18n.T(i18n.TUIStatusCoverMissing))
		}
		img, err := b.client.FetchCover(ctx, b.room.CoverURL)
		if err != nil {
			return err
		}
		preview, err := coverPreview(img, coverimage.Width, coverimage.Height)
		if err != nil {
			return err
		}
		if err := ctx.Err(); err != nil {
			return err
		}
		out.Result = &wire.Reply_Image{Image: preview}
		return nil
	case *wire.Request_UploadCover:
		return b.uploadCover(ctx, c.UploadCover, out)
	case *wire.Request_StreamInfo:
		if b.stream == nil || !b.room.Live {
			return errors.New(i18n.T(i18n.TUIStatusStreamUnavailable))
		}
		out.Result = &wire.Reply_Stream{Stream: &wire.Stream{Address: b.stream.Address, Key: b.stream.Key, Protocol: b.stream.Protocol}}
		return nil
	case *wire.Request_StartLive:
		if b.room.Live {
			return errors.New(i18n.T(i18n.TUILiveOnline))
		}
		return b.startLive(ctx, req.Id, out)
	case *wire.Request_StopLive:
		if !b.room.Live {
			return errors.New(i18n.T(i18n.TUILiveOffline))
		}
		result, err := b.session.Stop(ctx, b.client, *b.room, b.store.Config())
		if err != nil {
			return err
		}
		b.room.Live, b.stream, b.claim = false, nil, liveUnclaimed
		out.State.Room = b.roomSnapshot()
		out.Notice = i18n.T(i18n.TUILogLiveStopped)
		if result.OBSStopped {
			out.Notice = i18n.T(i18n.TUILogLiveOBSStopped)
		}
		return nil
	default:
		return errors.New(i18n.T(i18n.TUIStatusNoEntries))
	}
}

func (b *backend) loadCategories(ctx context.Context, out *wire.Reply) error {
	catalog, err := app.LoadAreas(ctx, b.client, b.room.ID, b.store.Config().RecentAreas)
	if err != nil {
		return err
	}
	b.areas = catalog.All
	areas := make([]*wire.Area, 0, len(catalog.All))
	recent := make(map[int64]bool, len(catalog.Recent))
	for _, area := range catalog.Recent {
		recent[area.ID] = true
		areas = append(areas, &wire.Area{Id: area.ID, Name: area.Name, Parent: area.Parent, Recent: true})
	}
	for _, area := range catalog.All {
		if !recent[area.ID] {
			areas = append(areas, &wire.Area{Id: area.ID, Name: area.Name, Parent: area.Parent})
		}
	}
	out.Result = &wire.Reply_Areas{Areas: &wire.Areas{Entries: areas}}
	if len(areas) == 0 {
		out.Notice = i18n.T(i18n.TUIStatusNoEntries)
	} else if catalog.HistoryErr != nil {
		out.Notice = i18n.T(i18n.TUILogRecentCategoriesFailed) + catalog.HistoryErr.Error()
	}
	return nil
}

func (b *backend) setArea(ctx context.Context, id int64, out *wire.Reply) error {
	for _, area := range b.areas {
		if area.ID != id {
			continue
		}
		applied, err := b.session.SetArea(ctx, b.client, b.room.ID, area)
		if applied != nil {
			b.room.AreaID, b.room.AreaName, b.room.ParentName = area.ID, area.Name, area.Parent
			out.State.Room = b.roomSnapshot()
			out.Notice = fmt.Sprintf(i18n.T(i18n.TUILogOperationSucceeded), i18n.T(i18n.TUIOperationUpdateCategory))
		}
		return err
	}
	return errors.New(i18n.T(i18n.BiliCategoryInvalid))
}

// 新图和取景都在成功后才替换草稿，失败时仍能操作窗口里显示的上一帧。
func (b *backend) keepCover(ctx context.Context, id uint64, prepared *coverimage.Prepared, err error, out *wire.Reply) error {
	if err != nil {
		return err
	}
	if err = ctx.Err(); err != nil {
		return err
	}
	b.cover = coverOperation{id: id, draft: prepared}
	zoom, x, y := prepared.Framing()
	out.Result = &wire.Reply_Cover{Cover: &wire.Cover{
		Id: id, Jpeg: prepared.JPEG,
		Framing: &wire.Framing{
			Zoom: int32(zoom), X: x, Y: y,
			SourceWidth: int32(prepared.SourceWidth), SourceHeight: int32(prepared.SourceHeight),
		},
	}}
	return nil
}

func (b *backend) uploadCover(ctx context.Context, id uint64, out *wire.Reply) error {
	if b.cover.draft == nil || id != b.cover.id {
		return errors.New(i18n.T(i18n.TUICoverEmpty))
	}
	update, err := b.client.UploadCover(ctx, b.cover.draft)
	if !app.ApplyCover(b.room, update, err) {
		out.Result = &wire.Reply_Cover{Cover: &wire.Cover{Id: b.cover.id}}
		return err
	}
	b.cover = coverOperation{}
	b.cancelThumbnail()
	// 已发布后无需等 CDN 回源，缩略图也不应占用完整预览的像素内存。
	if thumbnail, _ := coverPreview(update.Preview, thumbnailWidth, thumbnailHeight); len(thumbnail) != 0 {
		out.Result = &wire.Reply_Image{Image: thumbnail}
		b.thumbnail.url = update.URL
	}
	out.State.Room = b.roomSnapshot()
	out.Notice = i18n.T(i18n.TUILogCoverSubmitted) + b.room.CoverStatus
	return err
}

func (b *backend) startLive(ctx context.Context, id uint64, out *wire.Reply) error {
	if b.room.AreaID == 0 {
		return errors.New(i18n.T(i18n.TUIStatusCategoryRequired))
	}
	result, err := b.session.Start(ctx, b.client, *b.room, b.store.Config())
	var challenge *domain.FaceChallenge
	if errors.As(err, &challenge) {
		link, err := b.client.ResolveFace(ctx, challenge)
		if err != nil {
			return err
		}
		image, err := loginImage(link)
		if err != nil {
			return err
		}
		// ResolveFace 仅返回经过域名和 HTTPS 校验的哔哩哔哩验证页。
		out.Result = loginResult(&wire.Login{Id: id, Step: &wire.Login_Verification{Verification: &wire.Verification{QrPng: image, Url: link}}})
		out.Notice = i18n.T(i18n.TUIStatusIdentityRequired)
		return nil
	}
	if stream, started := result.ApplyStart(b.room, err); started {
		b.stream, b.claim = stream, liveClaimed
		out.State.Room = b.roomSnapshot()
		out.Notice = i18n.T(i18n.TUILogLiveStarted)
	} else if bili.Uncertain(err) {
		b.claim = liveUncertain
	}
	if err != nil {
		return err
	}
	if result.OBSStarted {
		out.Notice = i18n.T(i18n.TUILogLiveOBSStarted)
	} else if result.OBSConfigured && result.OBSErr == nil {
		out.Notice = i18n.T(i18n.TUILogLiveOBSConfigured)
	}
	if result.Stream.Warning != "" {
		out.Notice += " · " + result.Stream.Warning
	}
	if result.OBSErr != nil {
		return fmt.Errorf("%s%w", i18n.T(i18n.TUILogLiveOBSFailed), result.OBSErr)
	}
	return nil
}
