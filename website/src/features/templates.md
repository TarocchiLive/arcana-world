---
description: "通过编辑 YAML 模板文件，自定义浮层显示的文字和语音播报的措辞。"
---

# 自定义浮层与播报文字

编辑模板可让[浮层](/features/overlay)只显示弹幕正文，或让[语音播报](/features/tts)在收到礼物时致谢。模板不影响弹幕列表和浮层头像。

## 模板文件位置 {#files}

模板位于配置目录的 `templates` 文件夹中，Arcana World 首次启动时自动生成：

- macOS、Linux：`~/.arcana/world/templates/`
- Windows：`%USERPROFILE%\.arcana\world\templates\`

| 用途 | 中文界面 | 英文界面 |
| --- | --- | --- |
| 浮层 | `overlay.zh-CN.yaml` | `overlay.en.yaml` |
| 语音播报 | `tts.zh-CN.yaml` | `tts.en.yaml` |

使用 `--config-dir` 时，模板位于指定[数据目录](/reference/data)的 `templates/` 下。

## 修改与生效 {#edit}

1. 用文本编辑器打开当前界面语言对应的模板。
2. 找到 `chat`（弹幕）、`gift`（礼物）等事件，修改冒号右侧引号内的内容。单引号包裹的文字中，用 `''` 表示一个单引号。
3. 保存后重启 Arcana World。打开浮层的「示例预览」可查看模板效果。语音试听使用固定文字，播报模板需开启播报并收到对应事件后才能听到。

只改想调整的事件即可。未填写或留空的事件沿用默认格式。要隐藏某类消息，请改用[浮层事件选择](/features/overlay#enable)或[语音事件选择](/features/tts#events)。

## 示例 {#examples}

浮层文件（`overlay.zh-CN.yaml`）：

```yaml
# 消息文字只保留弹幕正文
chat: '{{.Text}}'
# 精美浮层的礼物卡片已显示昵称、金额和数量
gift: '送出了{{.Gift}}'
```

盲盒在浮层中单独显示来源和开出的礼物，不套用普通礼物的 `gift` 模板。

播报文件（`tts.zh-CN.yaml`）：

```yaml
chat: '{{.User}}说：{{.Text}}'
gift: '谢谢{{.User}}送来的{{if gt .Count 0}}{{.Count}}个{{end}}{{.Gift}}'
sc: '{{.User}}发送了{{.Amount}}元醒目留言：{{.Text}}'
```

如需在浮层上显示时间，可写成：

```yaml
chat: '{{.Time.Format "15:04"}} {{.User}}：{{.Text}}'
```

`"15:04"` 是 Go 的时间格式写法，表示“时:分”；如需显示秒，写作 `"15:04:05"`。不支持 `HH:mm` 等写法。

## 常用字段 {#fields}

| 字段 | 内容 |
| --- | --- |
| `.User` | 用户名 |
| `.Text` | 弹幕或留言正文 |
| `.Gift` | 礼物名称 |
| `.Count` | 礼物数量 |
| `.Coins` | 礼物金额，带单位，例如「（100金瓜子）」 |
| `.Amount` | 醒目留言金额（元） |
| `.Time` | 收到的时间 |
| `.Guard` | 大航海等级，例如舰长、提督、总督 |

模板文件中每个事件上方的注释列出了该事件的其他可用字段。

## 模板错误处理 {#fallback}

模板有误时，应用会提示出错的文件，可定位时还会给出事件和行号。此时**整份文件**暂时改用内置的默认格式（浮层与播报互不影响），按提示修正并重启后即恢复。

如需恢复默认模板，删除该模板文件并重启，应用会重新生成默认文件。

:::: details 进阶：更多字段与语法
::: v-pre
模板采用 [Go text/template](https://pkg.go.dev/text/template) 的安全子集，支持：

- 字段：`{{.User}}`
- 条件：`{{if gt .Count 0}} × {{.Count}}{{end}}`
- `with`：`{{with .GuardDuration}}{{.}}的{{end}}`，在其中用 `{{$.User}}` 访问外层字段
- 函数：`and`、`or`、`not`、`len`、`eq`、`ne`、`lt`、`le`、`gt`、`ge`

不支持 `range`、变量、命名模板及其他函数。

更多字段：`.CoinType`、`.GuardDuration`、`.Silent`、`.UID`、`.RoomID`、`.MedalName`、`.MedalLevel`、`.Title` 等，并非所有事件都提供。部分事件的数据需通过 `{{.F "data.username" "观众"}}`（文字，第二个参数为缺失时的替代值）或 `{{.N "data.gift_num"}}`（数字）读取，可用字段名以模板文件中的注释为准。

礼物的 `.Amount` 为金瓜子或银瓜子数量，而非人民币金额。
:::
::::
