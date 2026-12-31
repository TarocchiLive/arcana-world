---
description: "Arcana World 的命令行参数：选择启动界面、临时修改设置、诊断和检查更新。"
---

# 命令行参数

在程序名后添加参数，选择界面或临时修改设置。

::: code-group

```powershell [Windows]
.\arcana-world.exe --gui
```

```sh [macOS / Linux]
./arcana-world --gui
```

```sh [APT / Scoop]
arcana-world --gui
```

:::

## 选择界面 {#launch}

| 参数 | 作用 |
| --- | --- |
| `--gui` | 本次打开图形界面 |
| `--tui` | 本次打开终端界面 |
| `--default-gui` | 以后默认打开图形界面，保存后退出 |
| `--default-tui` | 以后默认打开终端界面，保存后退出 |

Windows 上双击 `arcana-world-gui.exe` 等同于 `arcana-world.exe --gui`，不显示终端窗口。

不带参数时打开默认界面，没有设置过则为终端界面。切换前先退出正在运行的程序，两个界面退出时处理的直播范围[有所不同](/guide/live#quit)。

## 本次运行的设置 {#overrides}

只对本次运行生效，不改变已保存的设置。对应的设置项会变为只读。

| 参数 | 作用 |
| --- | --- |
| `--lang 语言` | 界面语言：`auto`（跟随系统）、`zh-CN`、`en` |
| `--obs-auto-connect` | 自动连接 OBS，`=false` 关闭 |
| `--obs-auto-stream` | 开播时自动推流，`=false` 关闭 |
| `--overlay` | 开启浮层，`=false` 关闭 |
| `--overlay-executable 路径` | 使用指定的浮层程序，须与主程序版本和所选样式一致 |
| `--tts` | 开启语音播报，`=false` 关闭播报和试听 |
| `--proxy 地址` | 使用 HTTP(S) 或 SOCKS5 代理，`direct` 表示不用代理 |
| `--websocket-addr IP:端口` | 在指定地址开启 [WebSocket 广播](/features/websocket) |

## 数据与日志 {#data}

| 参数 | 作用 |
| --- | --- |
| `--config-dir 目录` | 使用指定的[数据目录](/reference/data)，默认 `~/.arcana/world` |
| `--credential-backend 方式` | [登录信息的保存方式](/reference/data#credentials)：`auto`（默认）、`system`、`file`、`memory` |
| `--log-level 级别` | 日志级别：`debug`、`info`（默认）、`warn`、`error` |

## 诊断与更新 {#diagnostics}

| 参数 | 作用 |
| --- | --- |
| `--doctor` | 检查配置、凭据存储和各组件，不修改任何内容 |
| `--check-update` | 检查是否有新的稳定版，不会自动下载 |
| `--version` | 显示版本号 |
| `--help`、`-h` | 显示帮助 |

`--doctor` 的结果以 `[OK]`、`[WARN]` 或 `[ERROR]` 开头，只有 `[ERROR]` 需要处理。检查浮层或语音时，加上 `--overlay` 或 `--tts`。

## 组合限制 {#limits}

组合错误时程序会提示并退出：

- `--gui`、`--tui`、`--default-gui`、`--default-tui`、`--doctor`、`--check-update` 每次只能用一个。
- `--default-gui` 和 `--default-tui` 只能搭配 `--config-dir`、`--lang`、`--credential-backend`。
- 开关的值要用等号，例如 `--tts=false`，不能写成 `--tts false`。
