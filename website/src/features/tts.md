---
description: "语音播报弹幕、礼物和醒目留言：选择语音、试听、选择播报事件，然后启用播报。"
---

# 语音播报

原生窗口打开「语音播报 → 声音」，终端按 `4` 打开「TTS」。声音从运行 Arcana World 的电脑播放。

![终端界面「TTS」页](/screenshots/tui-tts.webp)

## 1. 选择语音 {#choose-voice}

在「语音供应商」中选择一种：

| 语音 | 特点 | 准备条件 |
| --- | --- | --- |
| Edge（默认） | 免费，无需注册，10 种中文音色，偶尔暂时无法连接 | 联网 |
| 千问 | 付费云端语音 | 阿里云百炼 API Key |
| 豆包 | 付费云端语音，音色多 | 火山引擎 API Key |
| MeloTTS | 本地，中英双语，一个女声 | 下载约 175 MB |
| Kokoro v1.1 | 本地，中英双语，103 个音色 | 下载约 405 MB |
| Piper | 本地，仅英语 | 下载约 72 MB |

在线语音会将待朗读的文字发送给供应商。本地模型安装后可离线使用，合成时会占用 CPU 或 GPU。各供应商的设置单独保存。

## 2. 配置 {#configure}

默认使用 Edge 的晓晓（普通话女声）。在「Edge 设置」→「TTS 音色」中切换音色，在「TTS 音量（0–100）」中调节音量（默认 80）。

### 千问和豆包 {#cloud}

- **千问**：在[阿里云百炼](https://www.alibabacloud.com/help/en/model-studio/qwen-tts-api)开通语音合成并创建 API Key，填入「千问 TTS 设置」的「API Key」。默认地址对应中国内地，国际站账号需将「Base URL」改为所在地域的地址。
- **豆包**：在[火山引擎](https://www.volcengine.com/docs/6561/1598757)开通语音合成并获取 API Key，填入「豆包 TTS 设置」的「API Key」。默认音色为 Vivi 2.0；更换音色时，在「资源 ID」和「TTS 音色」中填写账号已开通的资源 ID 和[音色 ID](https://www.volcengine.com/docs/6561/1257544)。

API Key 保存后不再显示，如需更换，直接重新填写。

### 安装本地模型 {#install-models}

选择本地语音，在设置中点击「安装模型」。模型保存在主程序旁的 `models/tts/`，请将程序放在可写入的位置。**旧版 ONNX 模型需要重新安装。**

如果 GPU 合成失败，更新显卡驱动，或将「运行设备」改为「CPU」。Linux 播放声音需要 ALSA，GPU 合成还需要 Vulkan 驱动。

::: details 手动下载或离线安装
从[魔搭](https://www.modelscope.cn/models/lingluo121/arcana-world-tts-burn)或 [Hugging Face](https://huggingface.co/LingLambda/arcana-world-tts-burn) 下载所需目录：MeloTTS 选 `melo/`，Kokoro 选 `kokoro/`，Piper 选 `piper/`。

将整个目录复制到 `models/tts/`，再点「安装模型」。例如，MeloTTS 需要 `models/tts/melo/melo.bpk` 和 `models/tts/melo/assets.tar.gz`，不用解压。
:::

## 3. 试听 {#preview}

原生窗口点「试听语音」，终端选「试听当前音色」，电脑会朗读一句示例。没有声音时，检查该电脑的输出设备、系统音量和「TTS 音量」。

## 4. 选择播报事件 {#events}

原生窗口打开「语音播报 → 语音事件」，终端在「TTS」页打开「选择事件」。**默认不播报点赞**。想听点赞提醒，勾选「点赞」即可，重启后保留选择。

![原生窗口「语音事件」中的默认选择，点赞已关闭](/screenshots/gui-speech-events.webp)

事件选择和[弹幕浮层](/features/overlay#enable)互不影响。消息太多时，可只勾选礼物和醒目留言，或用[播报屏蔽词](/features/blocklist)跳过特定内容。

如需修改播报措辞，参见[自定义浮层与播报文字](/features/templates)。

## 5. 启用播报 {#enable}

打开原生窗口页面顶部的「语音播报」开关，或在终端选择「启用 / 停用语音播报」。只朗读开启后收到的新事件。音色、音量和事件选择会保存，播报开关仅本次运行生效。

播报直播间事件需要开启弹幕监听，参见[弹幕与观众管理](/features/chat)。

选择「停止播放并清空队列」（终端为「停止当前播放并清空队列」）可中断当前和待播内容。后续消息仍会播报，直到关闭播报开关。

## 常见问题 {#troubleshooting}

| 现象 | 处理方法 |
| --- | --- |
| 试听正常，直播时不播报 | 检查播报开关、弹幕监听和事件选择；状态显示「等待监听」表示弹幕监听未开启 |
| 提示 API Key 不正确或未开通 | 重新填写 API Key，确认账号已开通语音合成和所选音色 |
| 提示无法连接 | 检查网络和代理；千问、豆包还需检查「Base URL」 |
| Edge 暂时拒绝了请求 | 稍后重试，或更换语音 |
| 模型下载失败 | 重试，或[手动安装](#install-models) |
| 提示文件夹无法写入 | 将整套程序移到可写入的位置后再安装模型 |
| 提示找不到语音组件 | 重新完整解压发行包，保留 `libexec` 文件夹 |

更多排查方法参见[常见问题](/reference/troubleshooting)。

::: details 其他细节
- 在线语音（Edge、千问、豆包）使用「设置」中的网络代理，代理须为 http 或 socks5。
- 「恢复默认设置」保留 API Key，「清除应用数据」会删除 API Key；两者均不删除本地模型。
- 事件过快时最多排队 5 条，超出的事件会被跳过，「TTS」页显示「队满跳过」的数量。
- 本地语音还可调节「CPU 线程数」（默认 4）和「语速」（默认 1）。Linux 使用显卡合成需要支持 Vulkan 的显卡驱动；macOS 需要 Apple 芯片和 macOS 14 及以上版本。
- 启动时添加 `--tts` 或 `--tts=false` 会锁定本次运行的播报开关；`--tts=false` 同时禁用试听。参见[命令行参数](/reference/cli)。
:::
