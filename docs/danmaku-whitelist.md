# 弹幕显示白名单

「弹幕」页和终端「浏览历史」默认显示聊天、礼物和房间通知。如需查看附加事件，在任一界面开启以下设置：

- 终端：「设置 → 在弹幕页展示其他直播间事件」。
- 原生窗口：「设置 → 弹幕 → 显示其他事件」。

两种界面共用显示开关和条数限制，弹幕监听需单独开启。

## 默认显示

| 类别 | 包含的事件 | 常见命令 |
| --- | --- | --- |
| 弹幕 | 普通、镜像和表情弹幕的文字，弹幕撤回通知 | `DANMU_MSG`、`DANMU_MSG_MIRROR`、`RECALL_DANMU_MSG` |
| 礼物 | 单条和批量礼物 | `SEND_GIFT`、`SEND_GIFT_V2` |
| 醒目留言（SC） | 留言和删除通知；能匹配到的已删除留言不再展示原文 | `SUPER_CHAT_MESSAGE`、`SUPER_CHAT_MESSAGE_JPN`、`SUPER_CHAT_MESSAGE_DELETE` |
| 大航海 | 舰长、提督、总督的购买和本房间提示 | `GUARD_BUY`、`GUIARD_MSG`、`USER_TOAST_MSG`、`USER_TOAST_MSG_V2`、`USER_TOAST_V2` |
| 观众互动 | 入场、关注、单次点赞 | `INTERACT_WORD`、`INTERACT_WORD_V2`、`LIKE_INFO_V3_CLICK` |
| 直播状态 | 开播、停播、房间信息更新、切断、警告 | `LIVE`、`PREPARING`、`ROOM_CHANGE`、`CUT_OFF`、`WARNING` |
| 房间管理 | 禁言、禁言规则开关、任免房管 | `ROOM_BLOCK_MSG`、`ROOM_SILENT_ON`、`ROOM_SILENT_OFF`、`room_admin_entrance`、`ROOM_ADMIN_REVOKE` |

开放平台的弹幕、镜像弹幕、礼物、醒目留言及删除、大航海、入场、点赞、开播和停播也在默认范围内。判断以解析后的事件为准：例如 `DANMU_MSG:4:0:2:2:2:0` 按 `DANMU_MSG` 处理，批量礼物可拆成多条记录。

## 开启附加事件后显示

| 类别 | 内容 |
| --- | --- |
| 连接状态 | 应用记录的开始连接、监听停止和连接中断标记（`session_start`、`session_end`、`connection_lost`） |
| 观众互动 | 分享、特别关注、欢迎和入场特效、虚拟 MVP、特效与连续弹幕、礼物连击汇总 |
| 房间信息 | 累计看过人数、累计点赞数、房管名单和粉丝统计更新。累计看过人数不是当前在线人数 |
| 抽奖与红包 | 天选时刻、礼物抽奖、直播间红包的活动通知和结果 |
| PK 与连线 | 匹配、邀请、开局、比分、道具、结算等 PK 进展，以及语音和视频连线通知 |

`INTERACT_WORD` 和 `INTERACT_WORD_V2` 按动作区分：入场和关注默认显示，分享和特别关注须开启附加事件，互关不显示。入场提示不是完整的在线名单，分享通知也不代表分享已完成。

## 仍然看不到消息？

1. **检查监听。** 登录并载入自己的直播间。终端开启「设置 → 登录后自动监听弹幕」，原生窗口开启「设置 → 弹幕 → 接收弹幕」。暂停列表期间仍会接收消息，断线期间的消息不会补收。
2. **查找历史。** 主列表首次载入近 24 小时最多 10 条可见记录，之后默认保留 30 条（可设为 1–1000 条）。终端「弹幕 → 浏览历史」可按本地时间查询近七天收到的事件，不受主列表条数限制。
3. **检查过滤。** [全局屏蔽词](blocklist.md)也适用于历史。排行榜、跨房广播、互关等白名单外事件始终隐藏。显示过滤保留本地原始记录。
4. **检查输出。** [浮层](../cmd/arcana-world-overlay/README.md)和[语音](../cmd/arcana-world-tts/README.md)分别从默认事件中选择内容。[WebSocket 广播](websocket-broadcast.md)使用独立白名单，可转发互关通知。

完整分类见[默认事件目录](../internal/presentation/events.go)和[附加事件规则](../internal/presentation/chat.go)。
