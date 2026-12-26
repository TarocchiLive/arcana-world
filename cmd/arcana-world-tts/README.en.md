# Arcana World speech

[中文](README.md) · **English**

Reads chat messages, gifts, and Super Chats aloud, using an online voice or a voice installed on your computer.

[Back to Arcana World](../../README.en.md)

## Quick start

Extract the full release archive, keep `libexec/` next to the main program, and replace both when upgrading. The minimal version omits the speech helper, which is required for playback even with online voices.

1. In the native window (`--gui`), open Outputs → Voice. In the terminal (`--tui`), press `4` for TTS. Choose a provider and open its settings.
2. Pick a voice. Enter your API key for Qwen or Doubao, or install the model for a local voice. Choose Preview voice or Preview the current voice to check the volume on the computer running Arcana World.
3. Choose what to read under Voice events (GUI) or Select events (terminal), then turn on speech.

Provider settings, volume, and event choices are saved. **The speech switch lasts only for the current run.** Use `--tts` to start with speech on or `--tts=false` to disable both speech and previews. Either option locks the switch for that run.

Stopping playback and clearing the queue does not turn off speech for future events. Up to five messages can wait in the queue. New messages are skipped when it fills up. For busy rooms, select fewer events or add [speech block words](../../docs/blocklist.md).

## Which voice should I use?

| Voice | What it offers | What you need |
| --- | --- | --- |
| Edge | Free, several Chinese voices, occasionally unreachable for a while | Internet access |
| Qwen | Cloud synthesis with a choice of model and language | An Alibaba Cloud Model Studio API key |
| Doubao | Cloud synthesis with a choice of resource and voice | A Volcano Engine API key |
| MeloTTS | Local, Chinese and English, one female voice | About 164 MB model download |
| Kokoro v1.1 | Local, Chinese and English, 103 voices | About 365 MB model download |
| Piper | Local, English only, an American female voice | About 67 MB model download |

Online voices send the text to the provider for synthesis. Qwen and Doubao may charge for usage. Local voices work offline once installed but use your computer's resources.

## Qwen and Doubao

**Qwen**: turn on speech synthesis in [Alibaba Cloud Model Studio](https://www.alibabacloud.com/help/en/model-studio/qwen-tts-api), create an API key, and enter it in the settings. The default address is for the Chinese mainland region; for an international account, change it to your region's address. Model, voice, and language have defaults you can change.

**Doubao**: turn on speech synthesis in [Volcano Engine](https://www.volcengine.com/docs/6561/1598757), get an API key, and enter it in the settings. The default voice is Vivi 2.0. To use another voice, enter a resource ID and [voice ID](https://www.volcengine.com/docs/6561/1257544) your account has access to.

A saved API key is not shown again; to change it, just enter a new one. Restore default settings keeps your API keys, and Clear application data deletes them. If the network hiccups or the service is busy, the app retries twice on its own before showing an error.

## Local models

Choose Install model in the provider's settings. The app checks existing model files and local archives before downloading anything, and verifies the download before installation. If you cancel, choose Install model again to resume where the server supports it.

Models live in `models/tts/` next to the actual executable. All data directories using that installation share the same models; `--config-dir` does not change this path. Installation requires write access. For read-only installations such as the Nix store, use the full archive in a writable directory instead. Neither Clear application data nor Restore default settings removes models. When upgrading, keep `models/tts/` for the new version to verify.

### Installing a model yourself

If downloading in the app is too slow, download the model package yourself:

| Model | Download | Model folder (inside `models/tts/`) |
| --- | --- | --- |
| MeloTTS | [ZIP](https://dl.hdslb.com/bili/bililive/win/sherpa-onnx-shared-resources/27d5522a87dd49aa7f34f01fd5d9f9ee.zip) | `melo-zh-en/` |
| Kokoro v1.1 | [tar.bz2](https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kokoro-multi-lang-v1_1.tar.bz2) | `kokoro-multi-lang-v1_1/` |
| Piper | [tar.bz2](https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/vits-piper-en_US-ljspeech-medium.tar.bz2) | `vits-piper-en_US-ljspeech-medium/` |

Then do one of the following:

- Put the archive at the exact path shown in the settings, including the filename (for example, rename the MeloTTS ZIP to `melo-zh-en.zip`), then choose Install model.
- Extract all files from the archive into the model folder shown in the settings and choose Verify model. The files must sit directly in that folder, not inside an extra subfolder.

## GPU or CPU

Local voices use the graphics card by default. If you see an error that the GPU cannot start, change Run on to CPU in the settings. You can also adjust CPU threads and speech speed there.

| System | GPU support |
| --- | --- |
| macOS | Apple silicon on macOS 14 or later |
| Windows | x64 and ARM64 |
| Linux | x64 and ARM64, with a system graphics driver supporting Vulkan; release bundles include the Vulkan loader |

On NixOS, system-configured graphics drivers are discovered automatically; no manual NVIDIA, AMD, or Intel driver-file selection is needed.

## Troubleshooting

| Problem | What to do |
| --- | --- |
| The preview is silent | Check this computer's output device, system volume, and TTS volume |
| The preview works, but nothing is read during a stream | Check the speech switch, chat listening, and selected events; only events that arrive after you turn speech on are read |
| The API key is rejected or the service is not enabled | Enter the API key again and make sure your account has speech synthesis and the chosen voice enabled |
| Cannot reach the service | Check the network and proxy; for Qwen and Doubao, also check the service address |
| Model verification fails | Check the model version and folder layout. If the archive is damaged, move it out of the folder before choosing Install model to download it again |
| The folder cannot be written | Move the whole program to a writable location, then install the model |
| The speech component is missing | Extract the full release archive again and keep the `libexec/` folder |

Use `arcana-world --doctor --tts` to check the helper path and presence of local model files. This does not synthesize or play audio or test connectivity. On macOS, follow the quarantine instructions in `看我.txt` in the full release archive.

To change the wording, edit `templates/tts.en.yaml` or `templates/tts.zh-CN.yaml` in the data directory and restart. See Customize overlay and TTS formats in terminal help for examples.

## Building from source

`make tts` builds only the speech helper and its runtime libraries. Both `make desktop` and `make desktop-native` include the helper. See [Building from source](../../docs/building.md#语音) (Chinese) or run `bash scripts/build.sh --help` for platform requirements.

Keep the licenses included in the model packages. See the [main project's acknowledgments](../../README.en.md#acknowledgments) for related projects.
