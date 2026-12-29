# Arcana World speech

[中文](README.md) · **English** · [Back to Arcana World](../../README.en.md)

## Quick start

1. Press `4` for TTS in the terminal (`--tui`) or open Speech → Voice in the native window (`--gui`).
2. Pick a provider and voice. Enter an API key for Qwen or Doubao, or install a local model. Use Preview voice or Preview the current voice to check the volume on this computer.
3. Choose chat messages, gifts, Super Chats, or other events under Select events (terminal) or Voice events (GUI), then turn on speech.

Provider settings, volume, and event choices are saved. The speech switch lasts only for this run. `--tts` enables speech; `--tts=false` disables speech and previews. Both lock the switch.

Up to five messages can wait in the queue. New messages are skipped when it fills up. Stopping playback and clearing the queue leaves speech on for future events. For busy rooms, select fewer events or add [speech block words](../../docs/blocklist.md).

To change the wording, edit `templates/tts.en.yaml` or `templates/tts.zh-CN.yaml` in the data directory and restart. See Customize overlay and TTS formats in terminal help for examples.

## Which voice should I use?

| Voice | What it offers | What you need |
| --- | --- | --- |
| Edge | Free, several Chinese voices, occasionally unreachable for a while | Internet access |
| Qwen | Cloud synthesis with a choice of model and language | An Alibaba Cloud Model Studio API key |
| Doubao | Cloud synthesis with a choice of resource and voice | A Volcano Engine API key |
| MeloTTS | Local, Chinese and English, one female voice | About 164 MB model download |
| Kokoro v1.1 | Local, Chinese and English, 103 voices | About 365 MB model download |
| Piper | Local, English only, an American female voice | About 67 MB model download |

Online voices send text to the provider. Qwen and Doubao may charge for usage. Local models work offline once installed.

## Qwen and Doubao

Enable speech synthesis on the provider's platform, create an API key, and enter it in the provider settings.

- [Qwen (Alibaba Cloud Model Studio)](https://www.alibabacloud.com/help/en/model-studio/qwen-tts-api): the default endpoint is for mainland China. For international accounts, use your region's endpoint.
- [Doubao (Volcano Engine)](https://www.volcengine.com/docs/6561/1598757): the default voice is Vivi 2.0. To change it, enter a resource ID and [voice ID](https://www.volcengine.com/docs/6561/1257544) enabled for your account.

Saved keys are hidden. Enter a new key to replace one. Restore default settings keeps keys; Clear application data deletes them.

## Local models

Choose Install model in the provider settings. The app checks existing models and archives before downloading missing files. After canceling, choose Install model again to resume if the server supports it.

Models live in `models/tts/` next to the actual executable, regardless of `--config-dir`. For read-only installations such as the Nix store, use the release archive in a writable directory instead. Resetting settings or clearing application data keeps models. You can move this directory when upgrading.

### Installing a model yourself

| Model | Download | Model folder (inside `models/tts/`) |
| --- | --- | --- |
| MeloTTS | [ZIP](https://dl.hdslb.com/bili/bililive/win/sherpa-onnx-shared-resources/27d5522a87dd49aa7f34f01fd5d9f9ee.zip) | `melo-zh-en/` |
| Kokoro v1.1 | [tar.bz2](https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kokoro-multi-lang-v1_1.tar.bz2) | `kokoro-multi-lang-v1_1/` |
| Piper | [tar.bz2](https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/vits-piper-en_US-ljspeech-medium.tar.bz2) | `vits-piper-en_US-ljspeech-medium/` |

Keep the included licenses and choose one installation method:

- Put the archive at the exact path and filename shown in settings (e.g., rename the MeloTTS ZIP to `melo-zh-en.zip`), then choose Install model.
- Extract all files directly into the model folder without an extra subfolder, then choose Verify model.

## GPU or CPU

Local voices use the GPU by default. If it fails to start, set Run on to CPU. You can also adjust CPU threads and speech speed in settings.

| System | GPU requirements |
| --- | --- |
| macOS | Apple silicon on macOS 14 or later |
| Windows | x64 or ARM64 |
| Linux | x64 or ARM64 with a Vulkan graphics driver. The archive includes the Vulkan loader. NixOS detects system drivers automatically |

## Troubleshooting

| Problem | What to do |
| --- | --- |
| The preview is silent | Check this computer's output device, system volume, and TTS volume |
| The preview works, but nothing is read during a stream | Check the speech switch, chat listening, and selected events; only events that arrive after you turn speech on are read |
| The API key is rejected or the service is not enabled | Enter the API key again and make sure your account has speech synthesis and the chosen voice enabled |
| Cannot reach the service | Check the network and proxy; for Qwen and Doubao, also check the service address |
| Model verification fails | Check the model version and folder layout. If the archive is damaged, move it out of the folder before choosing Install model to download it again |
| The folder cannot be written | Move the whole program to a writable location, then install the model |
| The speech component is missing | Extract the archive again. Keep `libexec/` next to the main program and upgrade both together. On macOS follow the quarantine instructions in `看我.txt` in the archive |

`arcana-world --doctor --tts` checks the helper path and model files without testing synthesis, playback, or connectivity.

## Building from source

Run `make` from the project root to build everything or `make tts` for the speech helper alone. See [platform requirements](../../docs/building.md#语音) (Chinese) and [acknowledgments](../../README.en.md#acknowledgments).
