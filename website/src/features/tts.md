---
description: "让电脑朗读弹幕、礼物和醒目留言：选择语音、试听、选择事件，然后打开播报。"
---

# 语音播报

让电脑读出弹幕、礼物和醒目留言。声音从运行 Arcana World 的电脑播放。

图形界面打开「语音播报」，终端界面按 `4` 打开「TTS」。

![图形界面的语音播报页](/screenshots/gui-voice.webp)

## 1. 选择语音 {#choose-voice}

- **想马上用**：保持默认的 Edge，免费，不用注册。
- **要离线使用**：选 MeloTTS，需先下载模型。
- **只读英文**：选 Piper，下载最小。

| 语音供应商 | 语言和音色 | 费用 | 准备 |
| --- | --- | --- | --- |
| Edge（默认） | 中文，10 种音色 | 免费 | 联网，偶尔会暂时连不上 |
| 千问 | 多种音色 | 付费 | [API Key](#cloud) |
| 豆包 | 多种音色 | 付费 | [API Key](#cloud) |
| MeloTTS | 中英双语，1 种音色 | 免费 | [下载模型](#install-models)，约 175 MB |
| Kokoro v1.1 | 中英双语，103 种音色 | 免费 | [下载模型](#install-models)，约 405 MB |
| Piper | 仅英语，1 种音色 | 免费 | [下载模型](#install-models)，约 72 MB |

Edge、千问和豆包会把要读的文字发送给服务商。本地模型安装后不用联网，但会占用 CPU 或显卡。各家的设置分开保存，换回来不用重新填写。

在所选语音的设置（例如「Edge 设置」）中更换音色，用「TTS 音量（0–100）」调节音量，默认 80。

### 填写 API Key {#cloud}

- **千问**：在[阿里云百炼](https://www.alibabacloud.com/help/en/model-studio/qwen-tts-api)开通语音合成，创建 API Key，填入「千问 TTS 设置」。默认地址对应中国内地，国际站账号需把「Base URL」改为所在地域的地址。
- **豆包**：在[火山引擎](https://www.volcengine.com/docs/6561/1598757)开通语音合成，获取 API Key，填入「豆包 TTS 设置」。更换音色时，填写账号已开通的「资源 ID」和[音色 ID](https://www.volcengine.com/docs/6561/1257544)。

API Key 保存后不再显示，更换时直接填新的。

### 安装本地模型 {#install-models}

选择 MeloTTS、Kokoro 或 Piper，在它的设置中点「安装模型」。模型保存在程序旁的 `models/tts/`，程序需要放在能写入的位置。

下载和校验在后台进行，期间可以开播、停播和发弹幕，**语音播报会暂停到任务结束**。可以随时取消，下次接着下载。

::: details 手动下载模型
从[魔搭](https://www.modelscope.cn/models/lingluo121/arcana-world-tts-burn)或 [Hugging Face](https://huggingface.co/LingLambda/arcana-world-tts-burn) 下载 `melo/`、`kokoro/` 或 `piper/` 整个目录，复制到 `models/tts/`，不用解压，再点「安装模型」。

例如 MeloTTS 需要 `models/tts/melo/melo.bpk` 和 `models/tts/melo/assets.tar.gz`。
:::

::: details 运行设备和系统要求
- 「运行设备」可选 GPU 或 CPU。MeloTTS 和 Kokoro 默认用 GPU，Piper 默认用 CPU。
- 「CPU 线程数」默认 4，「语速」默认 1。
- Linux 播放声音需要 ALSA，用 GPU 合成还需要 Vulkan 驱动。
- macOS 需要 Apple 芯片和 macOS 14 或更高版本。
:::

## 2. 试听 {#preview}

点「试听语音」（终端界面为「试听当前音色」），听到示例就说明可以用了。试听时实时播报会暂停，结束后自动恢复。

## 3. 选择读哪些消息 {#events}

图形界面打开「语音事件」，终端界面选择「选择事件」。默认不读点赞，其他事件都读。

![「语音事件」中的默认选择](/screenshots/gui-speech-events.webp)

消息太多时，只勾选礼物和醒目留言，或用[播报屏蔽词](/features/chat#blocklist)跳过一部分。想改变读法，见[自定义文字](/features/templates)。

## 4. 打开播报 {#enable}

打开页面顶部的「语音播报」开关，终端界面选择「启用 / 停用语音播报」。只读打开之后收到的消息。

**播报开关每次启动程序后都要重新打开。** 音色、音量和事件选择会保存。

- 打断正在读的内容：点「停止播放并清空队列」（终端界面为「停止当前播放并清空队列」），之后的新消息照常播报。
- 消息来得太快时最多排队 5 条，多出的会跳过。

没有声音或出现错误时见[常见问题](/reference/troubleshooting#no-sound)。
