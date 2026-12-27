use super::*;
use gpui_kit::component::{WindowExt, scroll::ScrollableElement};

impl Shell {
    pub(super) fn choose_displays(&mut self, cx: &mut Context<Self>) {
        let original = self.outputs.data.overlay.as_ref().unwrap();
        let selection = api::Overlay {
            elegant: original.elegant,
            explicit_displays: original.explicit_displays,
            displays: original.displays.clone(),
            ..Default::default()
        };
        self.submit(
            Request {
                action: Action::ChooseDisplays as i32,
                outputs: Some(api::Outputs {
                    overlay: Some(selection),
                    ..Default::default()
                }),
                ..Default::default()
            },
            cx,
        );
    }

    pub(super) fn pick_displays(
        &mut self,
        displays: Vec<api::Display>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) {
            return;
        }
        let shell = cx.entity();
        let picker = cx.new(|_| DisplayPicker(displays));
        window.open_dialog(cx, move |dialog, _, _| {
            let shell = shell.clone();
            let picker = picker.clone();
            dialog
                .entrance(gpui_kit::component::dialog::DialogEntrance::Fade)
                .centered()
                .width(px(470.))
                .title(tr("选择浮层显示器", "Choose displays"))
                .child(picker.clone())
                .footer(
                    row()
                        .justify_end()
                        .child(
                            button("outputs-display-cancel", tr("取消", "Cancel"))
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            button("outputs-display-apply", tr("应用选择", "Apply"))
                                .primary()
                                .on_click(move |_, window, cx| {
                                    shell.update(cx, |shell, cx| {
                                        let displays = picker
                                            .read(cx)
                                            .0
                                            .iter()
                                            .filter(|d| d.selected)
                                            .map(|d| d.id.clone())
                                            .collect();
                                        shell.change_overlay(cx, move |overlay| {
                                            overlay.explicit_displays = true;
                                            overlay.displays = displays;
                                        });
                                    });
                                    window.close_dialog(cx);
                                }),
                        ),
                )
        });
    }
}

struct DisplayPicker(Vec<api::Display>);

impl Render for DisplayPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = column().gap_3();
        if self.0.is_empty() {
            list = list.child(muted(tr("未检测到显示器", "No displays detected.")));
        }
        for (index, display) in self.0.iter().enumerate() {
            list = list.child(
                row().child(icon(I::Monitor)).child(
                    Checkbox::new(("outputs-display", index))
                        .label(display.label.clone())
                        .checked(display.selected)
                        .on_change(cx.listener(move |this, checked: &bool, _, cx| {
                            this.0[index].selected = *checked;
                            cx.notify();
                        })),
                ),
            );
        }
        column().child(div().max_h(px(216.)).child(list).overflow_y_scrollbar())
            .child(muted(tr("不勾选任何显示器会隐藏浮层。已勾选的设备重新连接后恢复显示。", "Select no displays to hide the overlay. Selected displays show it again when reconnected.")))
    }
}
