# Arcana World 语音播报

**中文** · [English](README.en.md) · [返回 Arcana World](../../README.md)

## 快速开始

1. 终端（`--tui`）按 `4` 打开「TTS」，原生窗口（`--gui`）打开「语音播报 → 声音」。
2. 选择供应商和音色。千问、豆包需填 API Key，本地语音需安装模型。用「试听语音」或「试听当前音色」检查本机音量。
3. 在终端「选择事件」或原生窗口「语音事件」中勾选弹幕、礼物、醒目留言等，打开语音播报。默认不播报点赞，可手动勾选。

供应商设置、音量和事件选择会保存，播报开关只对本次运行有效。`--tts` 启用播报，`--tts=false` 禁用播报和试听，两者都会锁定开关。

最多可排队 5 条，排满后跳过新消息。用「停止播放并清空队列」中断当前和待播内容，后续消息照常播报。消息过多时可减少事件或设置[播报屏蔽词](../../docs/blocklist.md)。

要修改措辞，编辑数据目录中的 `templates/tts.zh-CN.yaml` 或 `templates/tts.en.yaml` 后重启。示例见终端帮助「自定义浮层与 TTS 播报格式」。

## 选哪种语音

| 语音 | 特点 | 需要准备 |
| --- | --- | --- |
| Edge | 免费，多种中文音色，偶尔会暂时连不上 | 联网 |
| 千问 | 云端合成，可选模型和语言 | 阿里云百炼 API Key |
| 豆包 | 云端合成，可选资源和音色 | 火山引擎 API Key |
| MeloTTS | 本地，中英双语，一个女声 | 下载约 175 MB |
| Kokoro v1.1 | 本地，中英双语，103 个音色 | 下载约 405 MB |
| Piper | 本地，只说英语，美式女声 | 下载约 72 MB |

在线语音会把文字发给供应商，千问和豆包可能收费。本地模型装好后可离线使用。

## 千问和豆包

在对应平台开通语音合成，创建 API Key 后填入供应商设置。

- [千问（阿里云百炼）](https://www.alibabacloud.com/help/en/model-studio/qwen-tts-api)：默认地址对应中国内地，国际站账号请改用所在地域的地址。
- [豆包（火山引擎）](https://www.volcengine.com/docs/6561/1598757)：默认音色为 Vivi 2.0。更换时填写已开通的资源 ID 和[音色 ID](https://www.volcengine.com/docs/6561/1257544)。

API Key 保存后隐藏，重新填写即可更换。「恢复默认设置」保留密钥，「清除应用数据」删除密钥。

## 本地模型

**从旧版升级时，请同时替换主程序和 `libexec/`，再为用到的本地语音重新安装模型。** 旧版 ONNX 模型不能直接使用。在线语音不需要安装模型。

在供应商设置点「安装模型」。应用优先从[魔搭](https://www.modelscope.cn/models/lingluo121/arcana-world-tts-burn)下载 Burn 权重和配套资源，失败时改用 [Hugging Face](https://huggingface.co/LingLambda/arcana-world-tts-burn)。安装完成后先试听，再开启播报。

模型保存在主程序实际安装目录的 `models/tts/`，与 `--config-dir` 无关。「恢复默认设置」和「清除应用数据」都保留模型。只读安装（如 Nix store）请改用解压到可写目录的发行包。

### 离线安装

在联网电脑上从上面任一仓库下载所需模型的整个目录，保留许可文件。把目录复制到离线电脑的 `models/tts/` 下，再点「安装模型」。例如，MeloTTS 需要 `models/tts/melo/melo.bpk` 和 `models/tts/melo/assets.tar.gz`，不必手动解压。

| 模型 | 下载目录 | 安装后目录（相对 `models/tts/`） |
| --- | --- | --- |
| MeloTTS | `melo/` | `melo-zh-en/` |
| Kokoro v1.1 | `kokoro/` | `kokoro-multi-lang-v1_1/` |
| Piper | `piper/` | `vits-piper-en_US-ljspeech-medium/` |

若另一台电脑已安装同版模型，可直接复制表中「安装后目录」，确保 `.bpk` 文件和 `assets/` 并列，再点「校验模型」。

## GPU 还是 CPU

本地语音可在「运行设备」中选择 GPU 或 CPU。如果 GPU 启动失败，更新显卡驱动或改用 CPU。Linux 使用 GPU 需要 Vulkan 驱动，播放声音需要 ALSA。

## 常见问题

| 现象 | 怎么办 |
| --- | --- |
| 试听没有声音 | 检查这台电脑的输出设备、系统音量和 TTS 音量 |
| 试听正常，直播时不读 | 检查语音播报开关、弹幕监听和事件选择；只会读打开播报后收到的新事件 |
| 提示 API Key 不正确或服务未开通 | 重新填写 API Key，并确认账号已开通语音合成和所选音色 |
| 提示无法连接 | 检查网络和代理；千问、豆包还要检查服务地址 |
| 模型校验失败 | 核对目录层级，确保 `.bpk` 和 `assets.tar.gz` 来自同一模型。移走损坏的下载文件后重新安装 |
| 提示文件夹无法写入 | 把整套程序移到可以写入的位置再安装模型 |
| 找不到语音组件 | 重新解压发行包，保留主程序旁的 `libexec/`，升级时一起替换。macOS 按包内「看我.txt」处理下载隔离标记 |

`arcana-world --doctor --tts` 检查语音程序路径和模型文件，不测试合成、播放或网络连接。

## 从源码构建

在项目根目录运行 `make` 构建整套程序，或用 `make tts` 单独构建语音程序。参见[平台要求](../../docs/building.md#语音)和[主项目致谢](../../README.md#致谢)。
