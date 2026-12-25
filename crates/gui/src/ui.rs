use crate::Shell;
use gpui_kit::{
    assets::IconName as I,
    component::{
        ActiveTheme, Icon, Theme,
        button::{Button, ButtonVariants},
        input::InputState,
    },
    prelude::*,
    *,
};
use std::sync::Arc;

pub(super) fn palette(cx: &mut App) {
    Theme::update(cx, |theme| {
        let dark = theme.is_dark();
        let colors = &mut theme.colors;
        colors.background = rgb(if dark { 0x22232e } else { 0xffffff }).into();
        colors.foreground = rgb(if dark { 0xf2f1fc } else { 0x27283c }).into();
        colors.muted = rgb(if dark { 0x191a24 } else { 0xf5f6fb }).into();
        colors.border = rgb(if dark { 0x38394a } else { 0xe2e4ef }).into();
        colors.primary = rgb(if dark { 0xb5a6ff } else { 0x6653c8 }).into();
        colors.primary_hover = rgb(if dark { 0xc4baff } else { 0x5743bc }).into();
        colors.primary_active = rgb(if dark { 0x9b8dec } else { 0x4a39a4 }).into();
        colors.primary_foreground = colors.background;
        colors.button_primary = colors.primary;
        colors.button_primary_hover = colors.primary_hover;
        colors.button_primary_active = colors.primary_active;
        colors.button_primary_foreground = colors.primary_foreground;
        colors.ring = colors.primary;
        theme.radius = px(7.);
    });
}

pub(super) fn artwork(bytes: &'static [u8]) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Webp, bytes.to_vec()))
}

pub(super) fn row() -> Div {
    div().flex().flex_row().items_center().gap(px(10.))
}

pub(super) fn column() -> Div {
    div().flex().flex_col().gap(px(16.))
}

pub(super) fn card(cx: &App) -> Div {
    column()
        .w_full()
        .flex_none()
        .p(px(20.))
        .rounded(px(14.))
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().background)
}

pub(super) fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

pub(super) fn muted(text: impl Into<SharedString>) -> Div {
    div().text_size(px(13.)).opacity(0.7).child(text.into())
}

pub(super) fn icon(name: I) -> Icon {
    Icon::new(name).size(px(18.))
}

pub(super) fn badge(text: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .text_size(px(12.))
        .px_2()
        .py(px(3.))
        .rounded_full()
        .bg(rgb(0xebe7ff))
        .text_color(rgb(0x5842ab))
        .child(text.into())
}

pub(super) fn field(label: &'static str, control: impl IntoElement) -> Div {
    column()
        .gap_2()
        .min_w_0()
        .child(div().font_weight(FontWeight::MEDIUM).child(label))
        .child(control)
}

pub(super) fn setting(label: &'static str, hint: &'static str, control: impl IntoElement) -> Div {
    row()
        .justify_between()
        .child(
            column()
                .gap_1()
                .flex_1()
                .min_w_0()
                .child(label)
                .when(!hint.is_empty(), |el| el.child(muted(hint))),
        )
        .child(control)
}

pub(super) fn button(id: &'static str, label: &'static str) -> Button {
    Button::new(id).label(label)
}

pub(super) fn tabs(
    id: &'static str,
    labels: &'static [&'static str],
    selected: usize,
    cx: &mut Context<Shell>,
    change: impl Fn(&mut Shell, usize, &mut Context<Shell>) + Copy + 'static,
) -> Div {
    row()
        .flex_wrap()
        .gap_1()
        .children(labels.iter().enumerate().map(|(index, &label)| {
            Button::new((id, index))
                .label(label)
                .when_else(index == selected, |b| b.primary(), |b| b.ghost())
                .on_click(cx.listener(move |shell, _, _, cx| {
                    change(shell, index, cx);
                    cx.notify();
                }))
        }))
}

pub(super) fn input(
    placeholder: &'static str,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
}
