package overlay

import (
	"context"
	"sync"
	"sync/atomic"
	"time"

	"arcana-world/internal/ipc/wire"
)

// 和渲染器可见图片的并发上限一致。慢速网络不占用事件读写协程。
const maxAssetRequests = 3

type assetRequests struct {
	ctx   context.Context
	load  func(context.Context, string) []byte
	slots chan struct{}
	ready chan *wire.OverlayAsset
	work  sync.WaitGroup
	// 只解析已下发快照中的标识，不能提前切到仍在合并或限频中的下一帧。
	current atomic.Pointer[chatMessages]
}

func (a *assetRequests) init(ctx context.Context, load func(context.Context, string) []byte) {
	a.ctx, a.load = ctx, load
	a.slots = make(chan struct{}, maxAssetRequests)
	a.ready = make(chan *wire.OverlayAsset, maxAssetRequests)
}

func (a *assetRequests) fetch(source string, response *wire.OverlayAsset) {
	defer func() { <-a.slots }()
	ctx, cancel := context.WithTimeout(a.ctx, 12*time.Second)
	response.Data = a.load(ctx, source)
	cancel()
	select {
	case a.ready <- response:
	case <-a.ctx.Done():
	}
}

func (a *assetRequests) request(id string) bool {
	if len(id) != 32 {
		return false
	}
	response := &wire.OverlayAsset{Id: id}
	var source string
	if messages := a.current.Load(); messages != nil {
		source = messages.assets[id]
	}
	if source != "" && a.load != nil {
		select {
		case a.slots <- struct{}{}:
			a.work.Go(func() { a.fetch(source, response) })
			return true
		default:
		}
	}
	// 滚出快照或请求超额时让渲染器保留文字。不能因对方停止读管道而积压回复。
	select {
	case a.ready <- response:
		return true
	default:
		return false
	}
}
