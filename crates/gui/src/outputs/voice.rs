use super::*;
use gpui_kit::component::{
    IndexPath,
    input::Input,
    select::{SearchableVec, Select, SelectState},
};

const PROVIDERS: &[&str] = &["Edge", "MeloTTS", "Kokoro", "Piper", "千问", "豆包"];
const EDGE: usize = 0;
const MELO: usize = 1;
const KOKORO: usize = 2;
const PIPER: usize = 3;
const QWEN: usize = 4;
const DOUBAO: usize = 5;

pub(super) struct Voice {
    provider: usize,
    volume: Percent,
    edge: Entity<SelectState<SearchableVec<&'static str>>>,
    local: [Option<Local>; 3],
    cloud: [Option<Cloud>; 2],
}

impl Voice {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let voices = SearchableVec::new(vec![
            "晓晓（普通话女声）",
            "晓伊（普通话女声）",
            "云希（普通话男声）",
            "云健（普通话男声）",
            "云夏（普通话男声）",
            "云扬（普通话男声）",
            "晓佳（粤语女声）",
            "云龙（粤语男声）",
            "晓臻（台湾普通话女声）",
            "云哲（台湾普通话男声）",
        ]);
        Self {
            provider: EDGE,
            volume: Percent::new(80., cx),
            edge: cx.new(|cx| SelectState::new(voices, Some(IndexPath::new(0)), window, cx)),
            local: [None, None, None],
            cloud: [None, None],
        }
    }

    pub(super) fn view(&mut self, window: &mut Window, cx: &mut Context<Shell>) -> Div {
        let provider = self.provider;
        let providers = tabs(
            "outputs-provider",
            PROVIDERS,
            provider,
            cx,
            |shell, index, _| {
                shell.outputs.voice.as_mut().unwrap().provider = index;
            },
        );
        let options = match provider {
            EDGE => card(cx)
                .child(row().child(heading("Edge 朗读")).child(badge("在线")))
                .child(field(
                    "音色",
                    Select::new(&self.edge)
                        .accessibility_label("Edge 音色")
                        .w_full(),
                )),
            MELO..=PIPER => self.local[provider - MELO]
                .get_or_insert_with(|| Local::new(provider, window, cx))
                .view(provider, cx),
            QWEN..=DOUBAO => self.cloud[provider - QWEN]
                .get_or_insert_with(|| Cloud::new(provider, window, cx))
                .view(provider, cx),
            _ => unreachable!(),
        };
        column()
            .flex_none()
            .child(
                card(cx)
                    .child(row().child(icon(I::AudioLines)).child(heading("语音服务")))
                    .child(providers)
                    .child(self.volume.field("播报音量", cx)),
            )
            .child(options)
            .child(
                row()
                    .child(
                        button("outputs-voice-play", "试听语音")
                            .primary()
                            .icon(I::Play)
                            .on_click(cx.listener(|shell, _, _, cx| {
                                shell.request(Action::PreviewVoice, cx)
                            })),
                    )
                    .child(
                        button("outputs-voice-stop", "停止试听")
                            .icon(I::Square)
                            .on_click(
                                cx.listener(|shell, _, _, cx| shell.request(Action::StopVoice, cx)),
                            ),
                    )
                    .child(muted("仅预览设置，不播放音频或发送文本。")),
            )
    }
}

struct Local {
    backend: usize,
    threads: Number,
    speed: Number,
    kokoro: Option<Entity<SelectState<SearchableVec<String>>>>,
}

impl Local {
    fn new(provider: usize, window: &mut Window, cx: &mut Context<Shell>) -> Self {
        Self {
            backend: 0,
            threads: Number::new("推理线程数", 4, 1, 32, window, cx),
            speed: Number::new("语速（%）", 100, 50, 200, window, cx),
            kokoro: (provider == KOKORO).then(|| {
                cx.new(|cx| {
                    SelectState::new(kokoro_voices(), Some(IndexPath::new(3)), window, cx)
                        .searchable(true)
                })
            }),
        }
    }

    fn view(&self, provider: usize, cx: &mut Context<Shell>) -> Div {
        let backend = tabs(
            "outputs-local-backend",
            &["WebGPU", "CPU"],
            self.backend,
            cx,
            move |shell, index, _| {
                let voice = shell.outputs.voice.as_mut().unwrap();
                voice.local[provider - MELO].as_mut().unwrap().backend = index;
            },
        );
        let title = match provider {
            MELO => "MeloTTS · 中英双语",
            KOKORO => "Kokoro v1.1 · 中英双语",
            _ => "Piper · 仅英语",
        };
        card(cx)
            .child(row().child(heading(title)).child(badge("本地模型")))
            .child(
                grid(3)
                    .child(field("推理后端", backend))
                    .child(self.threads.field())
                    .child(self.speed.field()),
            )
            .when_some(self.kokoro.as_ref(), |panel, voices| {
                panel.child(field(
                    "音色",
                    Select::new(voices)
                        .w_full()
                        .accessibility_label("Kokoro 音色")
                        .search_placeholder("按音色名、语言或 ID 搜索"),
                ))
            })
            .when(provider == PIPER, |panel| {
                panel.child(setting("音色", "", badge("LJSpeech · 美式英语女声")))
            })
            .child(setting(
                "语音模型",
                "预览模式不读取本机的模型状态。",
                row()
                    .child(button("outputs-model-install", "安装模型").on_click(
                        cx.listener(|shell, _, _, cx| shell.request(Action::InstallVoiceModel, cx)),
                    ))
                    .child(button("outputs-model-verify", "校验模型").on_click(
                        cx.listener(|shell, _, _, cx| shell.request(Action::VerifyVoiceModel, cx)),
                    )),
            ))
    }
}

// Kokoro v1.1 的 ID 按音色文件中的顺序排列，并非音色名中的数字。
fn kokoro_voices() -> SearchableVec<String> {
    const FEMALE: &[u8] = &[
        1, 2, 3, 4, 5, 6, 7, 8, 17, 18, 19, 21, 22, 23, 24, 26, 27, 28, 32, 36, 38, 39, 40, 42, 43,
        44, 46, 47, 48, 49, 51, 59, 60, 67, 70, 71, 72, 73, 74, 75, 76, 77, 78, 79, 83, 84, 85, 86,
        87, 88, 90, 92, 93, 94, 99,
    ];
    let mut voices = Vec::with_capacity(103);
    voices.extend(
        [
            "af_maple（美式英语女声，ID 0）",
            "af_sol（美式英语女声，ID 1）",
            "bf_vale（英式英语女声，ID 2）",
        ]
        .map(String::from),
    );
    for &n in FEMALE {
        voices.push(format!("zf_{n:03}（中文女声，ID {}）", voices.len()));
    }
    for n in (1..=100).filter(|n| FEMALE.binary_search(n).is_err()) {
        voices.push(format!("zm_{n:03}（中文男声，ID {}）", voices.len()));
    }
    SearchableVec::new(voices)
}

struct Cloud {
    endpoint: Entity<InputState>,
    model: Entity<InputState>,
    voice: Entity<InputState>,
    language: Option<Entity<InputState>>,
}

impl Cloud {
    fn new(provider: usize, window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let (endpoint, model, voice) = if provider == QWEN {
            (
                "https://dashscope.aliyuncs.com/api/v1",
                "qwen3-tts-flash",
                "Cherry",
            )
        } else {
            (
                "https://openspeech.bytedance.com",
                "seed-tts-2.0",
                "zh_female_vv_uranus_bigtts",
            )
        };
        let mut text =
            |value: &'static str| cx.new(|cx| InputState::new(window, cx).default_value(value));
        Self {
            endpoint: text(endpoint),
            model: text(model),
            voice: text(voice),
            language: (provider == QWEN).then(|| text("Auto")),
        }
    }

    fn view(&self, provider: usize, cx: &App) -> Div {
        let model = if provider == QWEN {
            "模型"
        } else {
            "资源 ID"
        };
        card(cx)
            .child(
                row()
                    .child(heading(PROVIDERS[provider]))
                    .child(badge("云端")),
            )
            .child(field("服务地址（Base URL）", Input::new(&self.endpoint)))
            .child(
                grid(if self.language.is_some() { 3 } else { 2 })
                    .child(field(model, Input::new(&self.model)))
                    .child(field("音色", Input::new(&self.voice)))
                    .when_some(self.language.as_ref(), |row, language| {
                        row.child(field("语言", Input::new(language)))
                    }),
            )
            .child(setting(
                "API Key",
                "请勿在服务地址或其他字段中填写密钥。",
                badge("预览不接受密钥"),
            ))
    }
}
