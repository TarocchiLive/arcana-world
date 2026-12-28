use super::{Content, Panel};
use crate::{Action, Shell, ui::*};
use arcana_bridge::{Framing, Reply, Request};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable,
        button::ButtonVariants,
        slider::{Slider, SliderEvent, SliderState},
    },
    prelude::*,
    *,
};
use std::path::Path;

pub(super) struct Crop {
    focus: FocusHandle,
    sliders: [Entity<SliderState>; 3],
    frame: Option<Framing>,
    confirmed: Option<Framing>,
    requested: Option<Framing>,
    drag: Option<Point<Pixels>>,
    wheel: f32,
    bytes: usize,
    pub(super) review: bool,
}

impl Crop {
    pub(super) fn new(cx: &mut Context<Shell>) -> Self {
        let sliders = std::array::from_fn(|index| {
            cx.new(|_| {
                if index == 0 {
                    SliderState::new()
                        .min(1.)
                        .max(8.)
                        .step(1.)
                        .default_value(1.)
                } else {
                    SliderState::new()
                        .min(0.)
                        .max(1.)
                        .step(0.01)
                        .default_value(0.5)
                }
            })
        });
        Self {
            focus: cx.focus_handle().tab_stop(true),
            sliders,
            frame: None,
            confirmed: None,
            requested: None,
            drag: None,
            wheel: 0.,
            bytes: 0,
            review: false,
        }
    }

    pub(super) fn subscribe(&self, window: &Window, cx: &mut Context<Panel>) {
        for (index, slider) in self.sliders.iter().enumerate() {
            cx.subscribe_in(
                slider,
                window,
                move |panel, _, event: &SliderEvent, window, cx| {
                    if let SliderEvent::Change(value) = event {
                        panel.adjust_crop(window, cx, |frame| match index {
                            0 => frame.zoom = value.start().round() as i32,
                            1 => frame.x = f64::from(value.start()),
                            _ => frame.y = f64::from(value.start()),
                        });
                    }
                },
            )
            .detach();
        }
    }

    fn sync(&self, frame: Framing, window: &mut Window, cx: &mut App) {
        let values = [frame.zoom as f32, frame.x as f32, frame.y as f32];
        for (slider, value) in self.sliders.iter().zip(values) {
            if slider.read(cx).value().start() != value {
                slider.update(cx, |slider, cx| slider.set_value(value, window, cx));
            }
        }
    }
}

// 原图缩放后的宽高（相对画框）。与 Go 的取景中心使用同一坐标系。
fn geometry(frame: &Framing) -> (f64, f64) {
    let ratio = f64::from(frame.source_width) * 3. / (f64::from(frame.source_height) * 4.);
    let zoom = f64::from(frame.zoom);
    (ratio.max(1.) * zoom, (1. / ratio).max(1.) * zoom)
}

fn reset(frame: &mut Framing) {
    frame.zoom = 1;
    frame.x = 0.5;
    frame.y = 0.5;
}

impl Panel {
    pub(super) fn pick_cover(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                crate::tr(
                    "选择直播封面（JPEG、PNG 或 GIF，最大 20 MiB）",
                    "Choose a JPEG, PNG or GIF cover up to 20 MiB",
                )
                .into(),
            ),
        });
        cx.spawn(async move |panel, cx| {
            let answer = answer.await;
            let _ = panel.update(cx, |panel, cx| match answer {
                Ok(Ok(Some(files))) => {
                    if let Some(path) = files.first() {
                        panel.load_cover(path, cx);
                    }
                }
                Ok(Ok(None)) => {}
                _ => {
                    panel.error = crate::tr("无法打开文件选择器", "Cannot open file picker").into();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn load_cover(&mut self, path: &Path, cx: &mut Context<Self>) {
        if self.busy || !matches!(&self.content, Content::Cover(crop) if !crop.review) {
            return;
        }
        let Some(path) = path.to_str() else {
            self.error = crate::tr(
                "文件路径无法识别，请更换图片位置",
                "Invalid file path. Move the image and try again.",
            )
            .into();
            cx.notify();
            return;
        };
        self.send(
            Request {
                action: Action::Cover as i32,
                path: path.to_owned(),
                ..Default::default()
            },
            cx,
        );
    }

    fn adjust_crop(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Framing),
    ) {
        let Content::Cover(crop) = &mut self.content else {
            return;
        };
        let Some(mut next) = crop.frame else { return };
        if self.dismiss || crop.review || (self.busy && crop.requested.is_none()) {
            return;
        }
        change(&mut next);
        next.zoom = next.zoom.clamp(1, 8);
        let (w, h) = geometry(&next);
        next.x = next.x.clamp(0.5 / w, 1. - 0.5 / w);
        next.y = next.y.clamp(0.5 / h, 1. - 0.5 / h);
        crop.sync(next, window, cx);
        if crop.frame == Some(next) {
            return;
        }
        crop.frame = Some(next);
        // 拖动期间只保留最后一次取景；上一帧处理完才使用它的新操作编号。
        if !self.busy {
            self.reframe(next, window, cx);
        }
        cx.notify();
    }

    fn reframe(&mut self, next: Framing, window: &mut Window, cx: &mut Context<Self>) {
        self.send(
            Request {
                action: Action::ReframeCover as i32,
                framing: Some(next),
                ..Default::default()
            },
            cx,
        );
        if let Content::Cover(crop) = &mut self.content {
            crop.requested = self.busy.then_some(next);
            if !self.busy
                && let Some(frame) = crop.confirmed
            {
                crop.frame = Some(frame);
                crop.sync(frame, window, cx);
            }
        }
    }

    pub(super) fn apply_cover(
        &mut self,
        reply: &mut Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Content::Cover(crop) = &mut self.content else {
            return;
        };
        self.busy = false;
        self.error = reply.error.clone().into();
        let requested = crop.requested.take();
        if let Some(frame) = reply.framing {
            self.operation_id = reply.operation_id;
            if self.dismiss {
                return;
            }
            crop.confirmed = Some(frame);
            let next = crop
                .frame
                .filter(|_| requested.is_some() && requested != crop.frame);
            if next.is_none() {
                crop.frame = Some(frame);
                crop.sync(frame, window, cx);
            }
            if requested.is_none() {
                crop.drag = None;
                crop.wheel = 0.;
                crop.focus.focus(window, cx);
            }
            crop.bytes = reply.cover_jpeg.len();
            self.decode(std::mem::take(&mut reply.cover_jpeg), cx);
            if let Some(next) = next {
                // 回执来自 Shell 更新栈，退出当前更新后才能提交下一次取景。
                cx.defer_in(window, move |panel, window, cx| {
                    panel.reframe(next, window, cx)
                });
            }
        } else if let Some(frame) = crop.confirmed {
            crop.frame = Some(frame);
            crop.sync(frame, window, cx);
        }
        cx.notify();
    }

    fn drag_crop(
        &mut self,
        event: &MouseMoveEvent,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Content::Cover(crop) = &mut self.content else {
            return;
        };
        let Some(previous) = crop.drag else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            crop.drag = None;
            return;
        }
        crop.drag = Some(event.position);
        let offset = event.position - previous;
        self.adjust_crop(window, cx, |frame| {
            let (w, h) = geometry(frame);
            frame.x -= f64::from(f32::from(offset.x) / width) / w;
            frame.y -= f64::from(f32::from(offset.y) / (width * 0.75)) / h;
        });
    }

    fn zoom_crop(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Content::Cover(crop) = &mut self.content else {
            return;
        };
        cx.stop_propagation();
        crop.wheel += f32::from(event.delta.pixel_delta(px(40.)).y) / 40.;
        let steps = crop.wheel.trunc() as i32;
        if steps != 0 {
            crop.wheel -= steps as f32;
            self.adjust_crop(window, cx, |frame| frame.zoom += steps);
        }
    }

    fn crop_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if !matches!(
            key,
            "left" | "right" | "up" | "down" | "=" | "+" | "-" | "0"
        ) {
            return;
        }
        cx.stop_propagation();
        self.adjust_crop(window, cx, |frame| {
            let (width, height) = geometry(frame);
            match key {
                "left" => frame.x -= 0.02 / width,
                "right" => frame.x += 0.02 / width,
                "up" => frame.y -= 0.02 / height,
                "down" => frame.y += 0.02 / height,
                "=" | "+" => frame.zoom += 1,
                "-" => frame.zoom -= 1,
                _ => reset(frame),
            }
        });
    }

    pub(super) fn cover_body(&self, crop: &Crop, window: &Window, cx: &Context<Self>) -> Div {
        let size = window.viewport_size();
        let width = (f32::from(size.width) - 100.)
            .min(f32::from(size.height) * 0.69)
            .clamp(160., 720.);
        let height = width * 0.75;
        let mut body = column().items_center().gap_3();
        if crop.review {
            return body
                .child(muted(format!(
                    "720 × 540 · JPEG · {:.0} KiB",
                    crop.bytes as f64 / 1024.
                )))
                .child(self.picture(width.min(440.), height.min(330.)));
        }
        let stage = column()
            .id("cover-stage")
            .flex_none()
            .w(px(width))
            .h(px(height))
            .rounded(px(10.))
            .overflow_hidden()
            .bg(surface2(cx))
            .items_center()
            .justify_center()
            .track_focus(&crop.focus)
            .drag_over::<ExternalPaths>(|style, _, _, cx| {
                style
                    .border_2()
                    .border_color(cx.theme().primary)
                    .bg(accent_soft(cx))
            })
            .on_drop(cx.listener(|panel, files: &ExternalPaths, _, cx| {
                if let [file] = files.paths() {
                    panel.load_cover(file, cx);
                } else {
                    panel.error =
                        crate::tr("请每次选择一张图片。", "Choose one image at a time.").into();
                    cx.notify();
                }
            }));
        let Some(frame) = crop.frame else {
            return body.child(stage.border_2().border_dashed().border_color(cx.theme().border)
                .cursor_pointer().hover(|s| s.bg(accent_soft(cx)).border_color(cx.theme().primary))
                .child(heading(if self.busy { crate::tr("正在加载图片…", "Loading image…") } else { crate::tr("选择封面图片", "Choose a cover image") }))
                .on_key_down(cx.listener(|panel, event: &KeyDownEvent, _, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                        cx.stop_propagation();
                        panel.pick_cover(cx);
                    }
                }))
                .child(muted(crate::tr("或拖入 PNG、JPEG 或 GIF · 最大 20 MiB、2500 万像素", "Or drop a PNG, JPEG or GIF · Up to 20 MiB and 25 megapixels")))
                .on_click(cx.listener(|panel, _, _, cx| panel.pick_cover(cx))))
                .child(muted(crate::tr("将生成 720 × 540 的 4:3 封面，最终确认后才会上传到哔哩哔哩。", "The cover will be 720 × 540 (4:3). Confirm the preview before uploading to Bilibili.")));
        };
        let locked = self.busy && crop.requested.is_none();
        let focus = crop.focus.clone();
        body = body
            .child(
                stage
                    .cursor(if crop.drag.is_some() {
                        CursorStyle::ClosedHand
                    } else {
                        CursorStyle::OpenHand
                    })
                    .child(self.picture(width, height))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |panel, event: &MouseDownEvent, window, cx| {
                            if let Content::Cover(crop) = &mut panel.content {
                                focus.focus(window, cx);
                                crop.drag = Some(event.position);
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_move(cx.listener(move |panel, event, window, cx| {
                        panel.drag_crop(event, width, window, cx)
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::end_drag))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::end_drag))
                    .on_scroll(cx.listener(Self::zoom_crop))
                    .on_key_down(cx.listener(Self::crop_key)),
            )
            .child(muted(crate::tr(
                "拖动或用方向键调整取景，滚轮缩放。最终确认后才会上传到哔哩哔哩。",
                "Drag or use arrow keys to crop. Scroll to zoom. Confirm before uploading.",
            )));
        body.child(
            column().gap_1().w_full().children(
                [
                    crate::tr("缩放", "Zoom"),
                    crate::tr("水平", "Horizontal"),
                    crate::tr("垂直", "Vertical"),
                ]
                .into_iter()
                .enumerate()
                .map(|(i, label)| {
                    let text = match i {
                        0 => format!("{}×", frame.zoom),
                        1 => format!("{:.0}%", frame.x * 100.),
                        _ => format!("{:.0}%", frame.y * 100.),
                    };
                    row()
                        .h(px(24.))
                        .child(muted(label))
                        .child(
                            div().flex_1().child(
                                Slider::new(&crop.sliders[i])
                                    .disabled(locked)
                                    .accessibility_label(label),
                            ),
                        )
                        .child(muted(text).w(px(44.)))
                }),
            ),
        )
        .child(
            row()
                .w_full()
                .flex_wrap()
                .child(
                    button("replace-cover", crate::tr("更换图片", "Choose another"))
                        .ghost()
                        .disabled(self.busy)
                        .on_click(cx.listener(|panel, _, _, cx| panel.pick_cover(cx))),
                )
                .child(
                    button("reset-crop", crate::tr("重置裁剪", "Reset crop"))
                        .ghost()
                        .disabled(locked)
                        .on_click(
                            cx.listener(|panel, _, window, cx| {
                                panel.adjust_crop(window, cx, reset)
                            }),
                        ),
                )
                .child(div().flex_1())
                .child(
                    button("preview-cover", crate::tr("预览封面", "Preview cover"))
                        .primary()
                        .disabled(
                            self.busy
                                || self.decoding.is_some()
                                || self.image.is_none()
                                || crop.frame != crop.confirmed,
                        )
                        .on_click(cx.listener(|panel, _, _, cx| {
                            if let Content::Cover(crop) = &mut panel.content {
                                crop.review = true;
                                cx.notify();
                            }
                        })),
                ),
        )
    }

    fn end_drag(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Content::Cover(crop) = &mut self.content
            && crop.drag.take().is_some()
        {
            cx.notify();
        }
    }
}
