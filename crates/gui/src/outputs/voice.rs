use super::*;
use form::TextKey;
use gpui_kit::component::WindowExt;

pub(super) fn settings_title(provider: &str) -> &'static str {
    match provider {
        "edge" => tr("Edge 设置", "Edge settings"),
        "melo" => tr("MeloTTS 设置", "MeloTTS settings"),
        "kokoro" => tr("Kokoro 设置", "Kokoro settings"),
        "piper" => tr("Piper 设置", "Piper settings"),
        "qwen" => tr("千问 TTS 设置", "Qwen TTS settings"),
        "doubao" => tr("豆包 TTS 设置", "Doubao TTS settings"),
        _ => tr("语音设置", "Voice settings"),
    }
}

pub(super) fn current(data: &api::Voice) -> &api::Provider {
    data.providers
        .iter()
        .find(|p| p.id == data.provider)
        .unwrap()
}

pub(super) fn set_param(data: &mut api::Outputs, provider: String, id: String, value: String) {
    data.voice.as_mut().unwrap().providers.push(api::Provider {
        id: provider,
        fields: vec![api::Parameter {
            id,
            value,
            ..Default::default()
        }],
        ..Default::default()
    });
}

impl Form {
    pub(super) fn voice(
        &mut self,
        data: &api::Voice,
        locked_off: bool,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) -> Div {
        let selected = data
            .providers
            .iter()
            .position(|p| p.id == data.provider)
            .unwrap();
        let providers = self.select(
            ("provider", tr("语音供应商", "Speech provider"), false),
            selected,
            || {
                data.providers
                    .iter()
                    .map(|p| (p.id.clone().into(), p.label.clone().into()))
                    .collect()
            },
            window,
            cx,
            |shell, index, cx| {
                let provider = shell.outputs.data.voice.as_ref().unwrap().providers[index]
                    .id
                    .clone();
                shell.change_outputs(cx, move |data| {
                    data.voice.as_mut().unwrap().provider = provider
                });
            },
        );
        column()
            .child(
                fields(window, false)
                    .child(providers)
                    .child(self.volume(data.volume, cx)),
            )
            .child(
                row()
                    .flex_wrap()
                    .child(
                        button("outputs-voice-play", tr("试听语音", "Preview voice"))
                            .disabled(locked_off)
                            .on_click(cx.listener(|shell, _, _, cx| {
                                shell.request(Action::PreviewVoice, cx)
                            })),
                    )
                    .child(
                        button(
                            "outputs-voice-stop",
                            tr("停止播放并清空队列", "Stop playback and clear queue"),
                        )
                        .ghost()
                        .on_click(
                            cx.listener(|shell, _, _, cx| shell.request(Action::StopVoice, cx)),
                        ),
                    ),
            )
    }

    pub(super) fn provider(
        &mut self,
        data: &api::Voice,
        pending: Option<Action>,
        status: &SharedString,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) -> Div {
        let provider = current(data);
        let mut grid = fields(window, false);
        for (index, field) in provider.fields.iter().enumerate() {
            let control = if !field.options.is_empty() {
                let selected = field
                    .options
                    .iter()
                    .position(|id| id == &field.value)
                    .unwrap();
                let backend = field.id == "backend";
                self.select(
                    (
                        if backend { "backend" } else { "voice" },
                        &field.label,
                        !backend,
                    ),
                    selected,
                    || {
                        field
                            .options
                            .iter()
                            .zip(&field.labels)
                            .map(|(id, label)| (id.clone().into(), label.clone().into()))
                            .collect()
                    },
                    window,
                    cx,
                    move |shell, option, cx| {
                        let provider = current(shell.outputs.data.voice.as_ref().unwrap());
                        let field = &provider.fields[index];
                        let (provider, id, value) = (
                            provider.id.clone(),
                            field.id.clone(),
                            field.options[option].clone(),
                        );
                        shell.change_outputs(cx, move |data| set_param(data, provider, id, value));
                    },
                )
            } else {
                let key = if field.secret {
                    TextKey::Secret
                } else {
                    TextKey::Param(index)
                };
                self.text(key, &field.label, &field.value, window, cx)
            };
            grid = grid.child(control);
        }
        column().child(grid).when(provider.model, |body| {
            body.child(model_controls(provider, pending, status, cx))
        })
    }
}

pub(super) fn clear_key(shell: &Shell, window: &mut Window, cx: &mut Context<Shell>) {
    let provider = current(shell.outputs.data.voice.as_ref().unwrap());
    confirm(
        Action::SaveVoiceKey,
        provider.id.clone(),
        tr("删除语音密钥？", "Delete API key?"),
        tr_format!(
            "删除 {} 的密钥后，该服务将无法合成语音。",
            "{} will no longer be able to synthesize speech.",
            provider.label
        ),
        window,
        cx,
    );
}

fn model_controls(
    provider: &api::Provider,
    pending: Option<Action>,
    progress: &SharedString,
    cx: &mut Context<Shell>,
) -> Div {
    let body = column()
        .gap_2()
        .child(selectable_detail(provider.model_status.clone()));
    if matches!(
        pending,
        Some(Action::InstallVoiceModel | Action::VerifyVoiceModel)
    ) {
        let cancel = if pending == Some(Action::VerifyVoiceModel) {
            tr("取消校验", "Cancel verification")
        } else {
            tr("取消安装", "Cancel installation")
        };
        return body.child(
            row().flex_wrap().child(muted(progress.clone())).child(
                button("outputs-model-cancel", cancel)
                    .ghost()
                    .on_click(cx.listener(|shell, _, _, cx| shell.request(Action::Cancel, cx))),
            ),
        );
    }
    let id = provider.id.clone();
    let name = provider.label.clone();
    let size = (provider.archive_size + 500_000) / 1_000_000;
    let verify = id.clone();
    body.child(row().flex_wrap()
        .child(button("outputs-model-install", tr("安装模型", "Install model")).ghost()
            .on_click(cx.listener(move |_, _, window, cx| {
                confirm(Action::InstallVoiceModel, id.clone(), tr("安装语音模型？", "Install voice model?"),
                    tr_format!("{name} 将优先使用本地权重和资源包，下载缺失的文件（最多约 {size} MB）。校验通过后替换现有模型。",
                        "Use local weights and assets for {name} and download missing files (up to {size} MB). Replace the current model after verification."),
                    window, cx);
            })))
        .child(button("outputs-model-verify", tr("校验模型", "Verify model")).ghost()
            .on_click(cx.listener(move |shell, _, _, cx| {
                shell.submit(Request { action: Action::VerifyVoiceModel as i32, provider: verify.clone(), ..Default::default() }, cx);
            }))))
}

fn confirm(
    action: Action,
    provider: String,
    title: &'static str,
    message: String,
    window: &mut Window,
    cx: &mut Context<Shell>,
) {
    let shell = cx.entity();
    window.open_alert_dialog(cx, move |dialog, _, _| {
        let shell = shell.clone();
        let provider = provider.clone();
        dialog
            .entrance(gpui_kit::component::dialog::DialogEntrance::Fade)
            .centered()
            .confirm()
            .title(title)
            .description(message.clone())
            .ok_text(tr("确认", "Confirm"))
            .cancel_text(tr("取消", "Cancel"))
            .on_ok(move |_, _, cx| {
                shell.update(cx, |shell, cx| {
                    shell.submit(
                        Request {
                            action: action as i32,
                            provider: provider.clone(),
                            ..Default::default()
                        },
                        cx,
                    )
                })
            })
    });
}
