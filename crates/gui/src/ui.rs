use crate::Shell;
use gpui_kit::{
    assets::IconName as I,
    component::{
        ActiveTheme, Icon, Selectable, Theme,
        button::{Button, ButtonVariants},
        input::InputState,
    },
    prelude::*,
    *,
};

pub(super) fn palette(cx: &mut App) {
    // Linux 上系统回退可能选中可变字体的最细字重；优先使用已安装的中文界面字体。
    #[cfg(target_os = "linux")]
    let family = if crate::english() {
        None
    } else {
        static FAMILY: std::sync::OnceLock<Option<&str>> = std::sync::OnceLock::new();
        *FAMILY.get_or_init(|| {
            let fonts = cx.text_system().all_font_names();
            [
                "Sarasa UI SC",
                "Microsoft YaHei",
                "Source Han Sans SC",
                "Noto Sans CJK SC",
                "WenQuanYi Micro Hei",
            ]
            .into_iter()
            .find(|family| fonts.iter().any(|name| name == family))
        })
    };
    Theme::update(cx, |theme| {
        #[cfg(target_os = "linux")]
        if let Some(family) = family {
            theme.font_family = family.into();
        }
        let dark = theme.is_dark();
        let pair = |light, night| Hsla::from(rgb(if dark { night } else { light }));
        let c = &mut theme.colors;
        c.background = pair(0xffffff, 0x181b22);
        c.foreground = pair(0x161a22, 0xe9ebf0);
        c.sidebar = pair(0xfbfbfd, 0x13161c);
        c.sidebar_foreground = pair(0x39404d, 0xc8ccd6);
        c.muted = pair(0xf4f5f8, 0x0f1116);
        c.muted_foreground = pair(0x646c7a, 0x949cab);
        c.secondary = pair(0xf2f3f7, 0x1f232c);
        c.border = pair(0xe1e4ea, 0x2a2f3a);
        c.input = pair(0xc9ced8, 0x3b4250);
        c.primary = pair(0x6c4ee0, 0x9b85ff);
        c.primary_hover = pair(0x7656ee, 0xab96ff);
        c.primary_active = pair(0x5b40cb, 0x8870f6);
        c.primary_foreground = pair(0xffffff, 0x150f2e);
        c.sidebar_accent = pair(0xefebff, 0x2a2347);
        c.sidebar_accent_foreground = c.primary;
        c.button = c.background;
        c.button_foreground = c.foreground;
        c.button_hover = c.secondary;
        c.button_active = pair(0xe8eaf0, 0x282d38);
        c.button_primary = c.primary;
        c.button_primary_hover = c.primary_hover;
        c.button_primary_active = c.primary_active;
        c.button_primary_foreground = c.primary_foreground;
        c.danger = pair(0xc4283d, 0xff6b7e);
        c.button_danger = pair(0xe0324b, 0xff5c72);
        c.button_danger_foreground = rgb(0xffffff).into();
        c.success = pair(0x198754, 0x4cc38a);
        c.warning = pair(0xb26a00, 0xf0b54b);
        c.popover = c.background;
        c.popover_foreground = c.foreground;
        c.ring = c.primary;
        theme.radius = px(7.);
        theme.radius_lg = px(10.);
    });
}

pub(super) fn accent_soft(cx: &App) -> Hsla {
    cx.theme().sidebar_accent
}

pub(super) fn surface2(cx: &App) -> Hsla {
    cx.theme().secondary
}

pub(super) fn row() -> Div {
    div().flex().flex_row().items_center().gap(px(10.))
}

pub(super) fn column() -> Div {
    div().flex().flex_col().gap(px(18.))
}

pub(super) fn card(cx: &App) -> Div {
    column()
        .w_full()
        .min_w_0()
        .flex_none()
        .p(px(18.))
        .rounded(px(10.))
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().background)
        .shadow_xs()
}

pub(super) fn page_header(title: &'static str, description: &'static str) -> Div {
    row().w_full().flex_none().items_start().gap_4().child(
        column()
            .gap_1()
            .min_w_0()
            .flex_1()
            .child(
                heading(title)
                    .text_size(px(22.))
                    .line_height(px(28.))
                    .font_weight(FontWeight::BOLD),
            )
            .when(!description.is_empty(), |el| {
                el.child(
                    muted(description)
                        .text_size(px(14.5))
                        .line_height(px(22.))
                        .max_w(px(720.)),
                )
            }),
    )
}

pub(super) fn panel(title: &'static str, extra: Option<Button>, body: Div, cx: &App) -> Div {
    card(cx)
        .p_0()
        .gap_0()
        .child(
            row()
                .min_h(px(52.))
                .pl(px(18.))
                .pr(px(10.))
                .py_2()
                .justify_between()
                .border_b_1()
                .border_color(cx.theme().border)
                .child(heading(title))
                .children(extra),
        )
        .child(body.p(px(18.)))
}

pub(super) fn help_button(topic: &'static str, cx: &Context<Shell>) -> Button {
    Button::new((ElementId::from("help"), topic))
        .ghost()
        .label(crate::tr("指南", "Guide"))
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(13.))
        .on_click(cx.listener(move |shell, _, window, cx| {
            window.blur(cx);
            shell.open_help(topic, cx);
        }))
}

pub(super) fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

pub(super) fn muted(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(13.))
        .line_height(px(19.5))
        .opacity(0.68)
        .child(text.into())
}

pub(super) fn icon(name: I) -> Icon {
    Icon::new(name).size(px(18.))
}

pub(super) fn field(label: &'static str, control: impl IntoElement) -> Div {
    column()
        .gap(px(6.))
        .min_w_0()
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .child(label),
        )
        .child(control)
}

pub(super) fn button(id: &'static str, label: &'static str) -> Button {
    Button::new(id)
        .label(label)
        .h(px(36.))
        .px(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
}

pub(super) fn subnav(
    id: &'static str,
    labels: &[&'static str],
    selected: usize,
    focus: &FocusHandle,
    compact: bool,
    cx: &Context<Shell>,
    change: impl Fn(&mut Shell, usize, &mut Context<Shell>) + Copy + 'static,
) -> Div {
    let mut menu = if compact {
        row().gap_1().w_full().flex_none().flex_wrap()
    } else {
        column().flex_none().w(px(210.)).gap(px(2.))
    };
    for (index, &label) in labels.iter().enumerate() {
        if let Some(group) = label.strip_prefix('#') {
            if compact {
                continue;
            }
            menu = menu.child(
                muted(group)
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .mx(px(10.))
                    .mb_1()
                    .when(index != 0, |el| el.mt(px(10.))),
            );
            continue;
        }
        let current = selected == index;
        menu = menu.child(
            Button::new((id, index))
                .ghost()
                .h(px(36.))
                .px(px(10.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().sidebar_foreground)
                .accessibility_label(label)
                .when_else(
                    compact,
                    |b| b.label(label),
                    |b| b.w_full().child(div().w_full().truncate().child(label)),
                )
                .selected(current)
                .aria_selected(current)
                .border_1()
                .border_color(cx.theme().transparent)
                .tab_stop(current)
                .when(current, |b| {
                    b.track_focus(focus)
                        .bg(cx.theme().background)
                        .border_color(cx.theme().border)
                        .text_color(cx.theme().primary)
                        .shadow_xs()
                })
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.section_focus.focus(window, cx);
                    change(shell, index, cx);
                    shell.scroll.set_offset(Point::default());
                    cx.notify();
                })),
        );
    }
    let target = |reverse: bool| {
        (1..=labels.len())
            .map(|n| (selected + if reverse { labels.len() - n } else { n }) % labels.len())
            .find(|&i| !labels[i].starts_with('#'))
            .unwrap_or(selected)
    };
    let (prev, next) = (target(true), target(false));
    let first = labels
        .iter()
        .position(|s| !s.starts_with('#'))
        .unwrap_or(selected);
    let last = labels
        .iter()
        .rposition(|s| !s.starts_with('#'))
        .unwrap_or(selected);
    menu.on_key_down(cx.listener(move |shell, e: &KeyDownEvent, window, cx| {
        let index = match e.keystroke.key.as_str() {
            "up" | "left" => prev,
            "down" | "right" => next,
            "home" => first,
            "end" => last,
            _ => return,
        };
        cx.stop_propagation();
        window.prevent_default();
        change(shell, index, cx);
        shell.scroll.set_offset(Point::default());
        cx.notify();
    }))
}

pub(super) fn input(
    placeholder: &'static str,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
}
