# 架构概览

Go 主程序管理账号、直播间、OBS、弹幕和存储。终端界面直接在主程序内运行；图形界面由独立的 Rust 窗口进程显示。浮层和语音按需启动。

[构建指南](building.md) · [协作约定](../AGENTS.md)

## 入口与所有权

| 位置 | 职责 |
| --- | --- |
| `cmd/arcana-world` | 解析参数、选择界面、处理退出信号、诊断和检查更新 |
| `internal/tui`、`internal/termimage` | Bubble Tea 终端界面与内联图片 |
| `crates/gui` | GPUI 窗口、导航、表单和消息列表 |
| `internal/desktop`、`internal/tray`、`crates/tray` | 桌面会话、窗口交接和系统托盘 |
| `internal/process`、`internal/ipc`、`crates/bridge` | 进程管理、管道分帧和协议绑定 |
| `internal/app` | 两个界面共用的业务会话、设置和输出服务 |
| `internal/bili`、`internal/obs`、`internal/rtmpsrt` | 平台 API、OBS WebSocket v5 和本地推流转发 |
| `internal/config`、`internal/store`、`internal/journal` | 配置、持久化、凭据、日志和目录锁 |
| `internal/danmaku`、`internal/presentation`、`internal/broadcast` | 弹幕监听、历史、显示规则和只读广播 |
| `internal/overlay`、`internal/tts` | 浮层渲染、语音合成与播放 |

启动时先锁定数据目录 `~/.arcana/world`，打开日志和存储，再把资源交给所选界面。两个界面共用账号、配置和历史，同一目录一次只运行一个实例。`--config-dir` 可另选目录。

`--gui`、`--tui` 覆盖本次启动。未指定时读取 `default_ui`，首次进入终端。`--default-gui`、`--default-tui` 持锁保存偏好后退出。`--doctor` 只读检查运行环境，`--check-update` 查询稳定版。

## 会话与直播状态

`app.Session` 串行处理账号切换、开播、停播和退出。平台与 OBS 的操作分步生效，出错时保留已完成步骤的结果。

- **切换账号**：先独立验证新身份，再查询旧账号的直播间并停播。清理成功后才提交切换或删除当前账号。
- **开播**：检查 OBS 推流状态，向平台开播，再向已连接的 OBS 写入推流目标。开启自动推流时通知 OBS 开始推流；此步失败时直播间可能已经开启。
- **停播**：先停止受控的 OBS 推流，再关闭直播间。使用 [RTMPSRT](building.md#rtmpsrt-运行库) 时，转发依赖主程序和本机 OBS 控制连接。
- **退出**：取消在途任务，按设置停止 OBS、关闭直播间。终端检查当前账号的直播；图形界面仅处理本窗口发起的直播。回收输出、监听器和广播后关闭历史库及日志，最后释放目录锁。

## 原生窗口与 Go 的边界

主程序在初始线程运行托盘事件循环，通过 C ABI 调用 Rust 托盘库。窗口进程与主程序通过匿名管道交换 [Protobuf 消息](../protocol/desktop.proto)。

- 命令与回执按请求号匹配，单帧上限 8 MiB。Go 串行执行普通命令，接收循环可取消在途操作。
- 请求号 `0` 表示主动通知。账号或房间变化时核对会话代次，丢弃过期结果。
- 进入弹幕页才分页读取消息并查询观众。离开时释放显示快照，后台监听和输出继续运行。
- 进入轻量模式时，确认托盘可用后交接快照并退出窗口。主程序保留直播会话，从托盘恢复时重新创建窗口。

## 弹幕：实时广播与历史读取

```mermaid
flowchart LR
    Room[直播间] --> Listener[弹幕监听]
    Listener -->|实时帧| WS[WebSocket 广播]
    Listener --> History[(history.db)]
    History --> TUI[终端列表]
    History --> GUI[窗口列表]
    History --> Output[窗口输出服务]
    TUI -->|列表快照| Overlay[桌面浮层]
    Output --> Overlay
    Output --> Speech[语音队列]
    History -->|终端新事件| Speech
```

`danmaku.Listener` 断线后退避重连，历史记录保留断档标记。`History` 按房间保存原始载荷和解析结果，有可靠标识时去重。一次批量推送可产生多个事件，修订号只表示数据变化。

| 消费者 | 数据来源与过滤 |
| --- | --- |
| 弹幕列表 | 终端按时间查询，窗口按房间和序号分页。两者使用[显示白名单](danmaku-whitelist.md)和全局[屏蔽词](blocklist.md) |
| 浮层 | 终端读取主列表快照，窗口由 `app.LiveOutput` 独立读取历史。按事件和模板输出，最多 100 条 |
| 语音 | 从进入房间时的最新序号开始，只播报新事件。按语音事件、全局词和播报词过滤 |
| [WebSocket 广播](websocket-broadcast.md) | 在写入历史前筛选实时帧，使用独立白名单，转发原始 JSON |

[事件目录](../internal/presentation/events.go)定义浮层和语音的事件与默认模板。[聊天规则](../internal/presentation/chat.go)另设可选事件。自定义模板在重启后加载，校验或执行失败时回退到内置模板。

## 辅助进程与协议

`internal/helperpath` 从主程序实际安装目录定位 `libexec/`。托管进程通过标准输入输出通信，诊断写入标准错误。关闭时先结束输入，超时后强制终止并回收。

### 浮层：匿名管道与 Protobuf

`overlay.Start` 根据后端选择程序。每帧为 4 字节大端长度加 [Protobuf 负载](../protocol/overlay.proto)。主程序校验 `hello` 的版本、后端和能力，发送 `config`，收到 `ready` 后开始推送快照。切换后端时重建进程。

主程序把平台事件映射为发言、礼物、盲盒、会员、付费留言、互动、通知或状态。`snapshot-v3` 按事件类型排版，正文不决定类型。精美浮层按可见素材标识请求图片，主程序负责目录查询和下载；图片回复独立于消息快照。

显示器枚举通过 `-list-displays -display-config-stdin` 单独调用，返回 JSON。后端与显示限制见[浮层说明](../cmd/arcana-world-overlay/README.md)和 [GNOME 扩展](gnome-overlay.md)。

### 语音：标准输入输出

`tts.Manager` 默认排队 5 条，队满时丢弃新请求。在线合成由主程序完成，本地模型由语音进程加载。两者共用播放进程。

| 模式 | 就绪帧 | 请求与响应 |
| --- | --- | --- |
| `worker` | `local-tts-v1` | UTF-8 文本（最多 2048 字节）→ 单声道 PCM16 WAV |
| `play-worker` | `audio-play-v1` | 音频（最多 16 MiB、120 秒）→ `played` |
| `play` | 无 | 从标准输入读取一段音频，播放后退出 |

常驻模式使用 4 字节小端长度加负载，先发送 [Hello](../protocol/common.proto) 和就绪帧，再逐条处理请求。交互失败或取消时回收进程，下次按需重建。模型和播放设置见[语音说明](../cmd/arcana-world-tts/README.md)。

## 配置、凭据与诊断

- `store` 通过临时文件替换 `config.json`。账号增删同步更新凭据，索引写入失败时尝试回滚。
- Cookie、OBS 密码、广播令牌和语音密钥由凭据后端管理。`auto` 优先沿用已有文件，否则使用系统密钥环。`memory` 只影响凭据，配置与历史仍写盘。
- `danmaku/history.db` 和 `logs/arcana-world.log` 保留七天。清除应用数据时先关闭资源，再删除凭据和账号索引；安装目录下的 `models/tts/` 单独保留。
- Go 文案由 `internal/i18n` 嵌入，增改时同步中英文键和格式参数。窗口标签在 `crates/gui` 中维护。
