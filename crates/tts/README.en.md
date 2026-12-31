# Arcana World speech

[中文](README.md) · **English** · [Back to Arcana World](../../README.en.md)

## Quick start

1. Press `4` for TTS in the terminal (`--tui`) or open Speech → Voice in the native window (`--gui`).
2. Pick a provider and voice. Enter an API key for Qwen or Doubao, or install a local model. Use Preview voice or Preview the current voice to check the volume on this computer.
3. Choose chat messages, gifts, Super Chats, or other events under Select events (terminal) or Voice events (GUI), then turn on speech. Likes are off by default.

Provider settings, volume, and event choices are saved. The speech switch lasts only for this run. `--tts` enables speech; `--tts=false` disables speech and previews. Both lock the switch.

Up to five messages can wait in the queue. New messages are skipped when it fills up. Stopping playback and clearing the queue leaves speech on for future events. For busy rooms, select fewer events or add [speech block words](../../docs/blocklist.md).

To change the wording, edit `templates/tts.en.yaml` or `templates/tts.zh-CN.yaml` in the data directory and restart. See Customize overlay and TTS formats in terminal help for examples.

## Which voice should I use?

| Voice | What it offers | What you need |
| --- | --- | --- |
| Edge | Free, several Chinese voices, occasionally unreachable for a while | Internet access |
| Qwen | Cloud synthesis with a choice of model and language | An Alibaba Cloud Model Studio API key |
| Doubao | Cloud synthesis with a choice of resource and voice | A Volcano Engine API key |
| MeloTTS | Local, Chinese and English, one female voice | About 175 MB |
| Kokoro v1.1 | Local, Chinese and English, 103 voices | About 405 MB |
| Piper | Local, English only, an American female voice | About 72 MB |

Online voices send text to the provider. Qwen and Doubao may charge for usage. Local models work offline once installed.

## Qwen and Doubao

Enable speech synthesis on the provider's platform, create an API key, and enter it in the provider settings.

- [Qwen (Alibaba Cloud Model Studio)](https://www.alibabacloud.com/help/en/model-studio/qwen-tts-api): the default endpoint is for mainland China. For international accounts, use your region's endpoint.
- [Doubao (Volcano Engine)](https://www.volcengine.com/docs/6561/1598757): the default voice is Vivi 2.0. To change it, enter a resource ID and [voice ID](https://www.volcengine.com/docs/6561/1257544) enabled for your account.

Saved keys are hidden. Enter a new key to replace one. Restore default settings keeps keys; Clear application data deletes them.

## Local models

**When upgrading, replace the main program and `libexec/` together, then reinstall any local voices that used ONNX models.** Cloud voices need no model downloads.

Choose Install model in the provider settings. The app downloads Burn weights and resources from [ModelScope](https://www.modelscope.cn/models/lingluo121/arcana-world-tts-burn) first and tries [Hugging Face](https://huggingface.co/LingLambda/arcana-world-tts-burn) if that fails. Preview the voice before enabling speech.

Models live in `models/tts/` next to the actual executable, regardless of `--config-dir`. Resetting settings or clearing application data keeps models. For read-only installations such as the Nix store, use the release archive in a writable directory instead.

### Offline installation

On a connected computer, download the entire folder for your model from either repository above, including its license files. Copy that folder into `models/tts/` on the offline computer and choose Install model. For example, MeloTTS needs `models/tts/melo/melo.bpk` and `models/tts/melo/assets.tar.gz`. Leave the archive intact.

| Model | Download folder | Installed folder under `models/tts/` |
| --- | --- | --- |
| MeloTTS | `melo/` | `melo-zh-en/` |
| Kokoro v1.1 | `kokoro/` | `kokoro-multi-lang-v1_1/` |
| Piper | `piper/` | `vits-piper-en_US-ljspeech-medium/` |

If another computer already has the same model version installed, copy the installed folder instead. Keep the `.bpk` file alongside `assets/` and choose Verify model.

## GPU or CPU

Select GPU or CPU under Run on. If GPU initialization fails, update your graphics driver or switch to CPU. Linux needs a Vulkan driver for GPU synthesis and ALSA for playback.

## Troubleshooting

| Problem | What to do |
| --- | --- |
| The preview is silent | Check this computer's output device, system volume, and TTS volume |
| The preview works, but nothing is read during a stream | Check the speech switch, chat listening, and selected events; only events that arrive after you turn speech on are read |
| The API key is rejected or the service is not enabled | Enter the API key again and make sure your account has speech synthesis and the chosen voice enabled |
| Cannot reach the service | Check the network and proxy; for Qwen and Doubao, also check the service address |
| Model verification fails | Check the folder layout and make sure the `.bpk` and `assets.tar.gz` files belong to the same model. Move damaged downloads out of the folder and reinstall |
| The folder cannot be written | Move the whole program to a writable location, then install the model |
| The speech component is missing | Extract the archive again. Keep `libexec/` next to the main program and upgrade both together. On macOS follow the quarantine instructions in `看我.txt` in the archive |

`arcana-world --doctor --tts` checks the helper path and model files without testing synthesis, playback, or connectivity.

## Building from source

Run `make` from the project root to build everything or `make tts` for the speech helper alone. See [platform requirements](../../docs/building.md#语音) (Chinese) and [acknowledgments](../../README.en.md#acknowledgments).
