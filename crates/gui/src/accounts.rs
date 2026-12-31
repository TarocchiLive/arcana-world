use crate::{Action, Shell, dialogs::confirm, ui::*};
use arcana_bridge::request::Command;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
    },
    prelude::*,
    *,
};

impl Shell {
    pub(super) fn accounts(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let login =
            |id| {
                button(id, crate::tr("扫码登录", "Sign in with QR"))
                    .primary()
                    .disabled(self.show_busy())
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.open_action(Action::Login, window, cx)
                    }))
            };
        let page = column()
            .w_full()
            .flex_none()
            .gap(px(18.))
            .child(page_header(
                crate::tr("账号", "Accounts"),
                crate::tr("使用哔哩哔哩 App 扫码登录；切换账号时，各自的直播间状态相互隔离。", "Sign in by scanning a QR code with the Bilibili app. Each account keeps its own room state."),
            ).child(login("accounts-login")));
        let identity = &self.identity;
        if identity.accounts.is_empty() {
            return page
                .child(
                    card(cx)
                        .min_h(px(220.))
                        .border_dashed()
                        .items_center()
                        .justify_center()
                        .gap(px(10.))
                        .child(
                            heading(crate::tr("尚未保存账号", "No saved accounts"))
                                .text_size(px(15.)),
                        )
                        .child(muted(crate::tr(
                            "点击「扫码登录」，使用哔哩哔哩手机客户端扫码。",
                            "Choose “Sign in with QR” and scan with the Bilibili app.",
                        )))
                        .child(login("accounts-empty-login")),
                )
                .into_any_element();
        }
        let width = window.viewport_size().width;
        let cols = if width >= px(1256.) {
            3
        } else if width >= px(924.) {
            2
        } else {
            1
        };
        let mut list = div().grid().grid_cols(cols).gap(px(12.)).w_full();
        for (index, account) in identity.accounts.iter().enumerate() {
            let active = account.uid == identity.active_uid;
            let initial = account
                .name
                .chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .to_string();
            let mut item = row()
                .min_w_0()
                .gap(px(12.))
                .pl(px(16.))
                .pr(px(12.))
                .py(px(14.))
                .border_1()
                .border_color(if active {
                    cx.theme().primary.opacity(0.55)
                } else {
                    cx.theme().border
                })
                .rounded(px(10.))
                .bg(cx.theme().background)
                .shadow_xs()
                .child(
                    div()
                        .size(px(42.))
                        .flex_none()
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(accent_soft(cx))
                        .text_color(cx.theme().primary)
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(17.))
                        .child(initial),
                )
                .child(
                    column()
                        .id((ElementId::from("account-details"), account.uid.clone()))
                        .gap_0()
                        .flex_1()
                        .min_w_0()
                        .child(
                            selectable(account.name.clone())
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate(),
                        )
                        .child(
                            selectable_detail(format!("UID {}", account.uid))
                                .text_size(px(12.5))
                                .truncate(),
                        ),
                );
            if active && identity.verified {
                let green: Hsla = rgb(if cx.theme().is_dark() {
                    0x4cc38a
                } else {
                    0x198754
                })
                .into();
                item = item.child(
                    row()
                        .flex_none()
                        .gap(px(7.))
                        .rounded_full()
                        .px(px(10.))
                        .min_h(px(26.))
                        .bg(green.opacity(0.12))
                        .text_color(green)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(12.5))
                        .child(div().size(px(7.)).rounded_full().bg(green))
                        .child(crate::tr("使用中", "In use")),
                );
            } else if active {
                item = item.child(
                    button("retry-account", crate::tr("重试验证", "Retry sign-in"))
                        .disabled(self.show_busy())
                        .on_click(cx.listener(|shell, _, window, cx| {
                            shell.open_action(Action::RefreshRoom, window, cx);
                        })),
                );
            } else {
                item = item.child(
                    Button::new(("accounts-switch", index))
                        .label(crate::tr("切换", "Switch"))
                        .h(px(36.))
                        .disabled(self.show_busy())
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            shell.confirm_account(index, Action::SwitchAccount, window, cx);
                        })),
                );
            }
            list = list.child(
                item.child(
                    Button::new(("accounts-delete", index))
                        .label(crate::tr("移除", "Remove"))
                        .ghost()
                        .px(px(6.))
                        .text_color(cx.theme().danger)
                        .accessibility_label(tr_format!("移除 {}", "Remove {}", account.name))
                        .disabled(self.show_busy())
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            shell.confirm_account(index, Action::DeleteAccount, window, cx);
                        })),
                ),
            );
        }
        page.child(list).into_any_element()
    }

    fn confirm_account(
        &self,
        index: usize,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let account = &self.identity.accounts[index];
        let generation = self.generation;
        let uid = account.uid.clone();
        let name = &account.name;
        let (title, message, ok) = if action == Action::SwitchAccount {
            (
                crate::tr("切换账号？", "Switch account?"),
                tr_format!(
                    "将切换至 {name}（UID {uid}）。这可能停止当前账号的直播和 OBS 推流，即使最终切换失败，已停止的直播也不会自动恢复。",
                    "Switch to {name} (UID {uid})? This may stop the current broadcast and OBS stream. They will not resume automatically if switching fails."
                ),
                crate::tr("切换账号", "Switch account"),
            )
        } else {
            let warning = if uid == self.identity.active_uid {
                crate::tr(
                    "移除当前账号可能停止直播和 OBS 推流。",
                    "Removing the active account may stop the broadcast and OBS stream. ",
                )
            } else {
                crate::tr(
                    "此操作不会注销 B 站账号。",
                    "Your Bilibili account will not be deleted. ",
                )
            };
            (
                crate::tr("移除本机账号？", "Remove saved account?"),
                tr_format!(
                    "将移除 {name}（UID {uid}）的本地登录信息。{warning}再次使用需重新扫码登录。",
                    "Remove local sign-in data for {name} (UID {uid}). {warning}Scan again to sign in next time."
                ),
                crate::tr("移除账号", "Remove account"),
            )
        };
        confirm(title, message, ok, window, cx, move |shell, cx| {
            if generation != shell.generation {
                shell.notice(
                    crate::tr(
                        "账号已变更，请重新核对要操作的账号。",
                        "The account has changed. Check it again.",
                    ),
                    cx,
                );
                return true;
            }
            let command = if action == Action::SwitchAccount {
                Command::SwitchAccount
            } else {
                Command::DeleteAccount
            };
            shell.submit(command(uid.clone()), cx)
        });
    }
}
