use crate::{Page, Shell, ui::*};
use gpui_kit::{
    assets::IconName as I,
    component::{
        button::ButtonVariants,
        input::{Input, InputEvent, InputState},
    },
    prelude::*,
    *,
};

use super::{ACTIVITY, BEHAVIOR, CONNECTIONS, MAINTENANCE, section};

pub(super) struct Guide {
    search: Entity<InputState>,
    _subscription: Subscription,
    selected: &'static str,
    results: Vec<&'static Topic>,
}

impl Guide {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let search = input("搜索主题或步骤，例如 OBS、弹幕、登录", window, cx);
        let subscription = cx.subscribe(&search, |shell, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let guide = shell.preferences.guide.as_mut().unwrap();
                guide.filter(&input.read(cx).value());
                cx.notify();
            }
        });
        Self {
            search,
            _subscription: subscription,
            selected: TOPICS[0].title,
            results: TOPICS.iter().collect(),
        }
    }

    fn filter(&mut self, query: &str) {
        self.results.clear();
        self.results.extend(TOPICS.iter().filter(|topic| {
            query.split_whitespace().all(|word| {
                let contains = |text: &str| {
                    text.as_bytes()
                        .windows(word.len())
                        .any(|part| part.eq_ignore_ascii_case(word.as_bytes()))
                };
                contains(topic.title) || topic.steps.iter().any(|step| contains(step))
            })
        }));
    }

    pub(super) fn show_login(&mut self, window: &mut Window, cx: &mut Context<Shell>) {
        self.search
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.filter("");
        self.selected = LOGIN;
    }
}

impl Shell {
    pub(crate) fn guide(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let guide = self
            .preferences
            .guide
            .get_or_insert_with(|| Guide::new(window, cx));
        let page = column()
            .w_full()
            .flex_none()
            .child(
                Input::new(&guide.search)
                    .prefix(icon(I::Search))
                    .cleanable(true),
            )
            .child(muted(
                "本指南介绍实际开播流程。原生界面仅供预览，不会登录、推流或更改设置。",
            ));
        let Some(&first) = guide.results.first() else {
            return page
                .child(
                    card(cx)
                        .items_center()
                        .py(px(48.))
                        .child(section(I::Search, "没有匹配的主题"))
                        .child(muted("试试其他关键词，或清空搜索框查看全部主题。")),
                )
                .into_any_element();
        };
        let active = guide
            .results
            .iter()
            .copied()
            .find(|topic| topic.title == guide.selected)
            .unwrap_or(first);
        let topics =
            card(cx)
                .w(px(222.))
                .p(px(10.))
                .gap(px(4.))
                .children(guide.results.iter().map(|&topic| {
                    let item = button(topic.title, topic.title)
                        .icon(icon(topic.icon))
                        .justify_start()
                        .w_full()
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            shell.preferences.guide.as_mut().unwrap().selected = topic.title;
                            cx.notify();
                        }));
                    if active.title == topic.title {
                        item.primary()
                    } else {
                        item.ghost()
                    }
                }));
        let article = card(cx)
            .flex_1()
            .min_w_0()
            .child(section(active.icon, active.title))
            .children(active.steps.iter().enumerate().map(|(index, &text)| {
                row()
                    .items_start()
                    .child(badge((index + 1).to_string()))
                    .child(div().flex_1().min_w_0().line_height(px(24.)).child(text))
            }))
            .child(
                row().mt(px(8.)).child(
                    button("guide-open-page", active.link)
                        .icon(icon(I::ArrowRight))
                        .on_click(cx.listener(move |shell, _, _, cx| (active.open)(shell, cx))),
                ),
            );
        page.child(row().items_start().child(topics).child(article))
            .into_any_element()
    }

    fn show_settings(&mut self, tab: usize, cx: &mut Context<Self>) {
        self.preferences.tab = tab;
        self.navigate(Page::Settings, cx);
    }
}

struct Topic {
    title: &'static str,
    icon: I,
    steps: &'static [&'static str],
    link: &'static str,
    open: fn(&mut Shell, &mut Context<Shell>),
}

const LOGIN: &str = "扫码登录与切换";

static TOPICS: &[Topic] = &[
    Topic {
        title: "第一次开播",
        icon: I::Rocket,
        steps: &[
            "确认 B 站账号已开通直播间。在 OBS Studio 28 或更新版本中准备好场景，检查画面和声音。",
            "扫码登录后，在直播台刷新房间，核对标题并选择具体分区。未选择分区时无法开播。",
            "连接 OBS，确认推流目标后再开始直播。用手机打开自己的直播间，检查观众看到的画面。",
        ],
        link: "前往直播台",
        open: |shell, cx| shell.navigate(Page::Studio, cx),
    },
    Topic {
        title: LOGIN,
        icon: I::QrCode,
        steps: &[
            "在账号页选择「扫码登录」，用哔哩哔哩手机 App 扫码，核对账号后在手机上确认。",
            "二维码过期时重新发起登录。提示无法验证登录状态时，检查网络和代理设置。不要转发验证链接。",
            "切换前核对账号 UID，切换后刷新直播间。移除本地账号后，再次使用需要重新登录。",
        ],
        link: "前往账号",
        open: |shell, cx| shell.navigate(Page::Accounts, cx),
    },
    Topic {
        title: "连接 OBS",
        icon: I::Monitor,
        steps: &[
            "在 OBS 的「工具 → WebSocket 服务器设置」中启用服务器，点击「显示连接信息」查看端口和密码。",
            "本机默认地址为 ws://127.0.0.1:4455。端口不同时请按 OBS 中的实际值修改。这里需要服务器密码，而非 B 站密码或推流码。",
            "使用 RTMP 即可满足一般需求。选择「SRT 优先」时，若直播间没有 SRT 地址，会改用 RTMP。",
        ],
        link: "查看连接设置",
        open: |shell, cx| shell.show_settings(CONNECTIONS, cx),
    },
    Topic {
        title: "开播失败或黑屏",
        icon: I::Video,
        steps: &[
            "B 站要求身份验证时，在手机上按提示完成验证后重试。错误码 60045 表示平台限制，请按 B 站提示处理。",
            "房间显示「直播中」不代表 OBS 已推流。先看 OBS 的推流状态；若关闭了自动推流，请手动开始。",
            "已推流但黑屏或无声时，检查 OBS 预览、场景来源和混音器。记录错误提示与时间，分享前隐去房间隐私和推流密钥。",
        ],
        link: "查看操作记录",
        open: |shell, cx| shell.show_settings(ACTIVITY, cx),
    },
    Topic {
        title: "弹幕与观众管理",
        icon: I::MessagesSquare,
        steps: &[
            "收不到弹幕时，确认账号和直播间正确，再检查「设置 → 行为 → 接收弹幕」及全局屏蔽词。",
            "实时列表默认保留 30 条消息。修改保留消息数不会补录程序未运行期间的弹幕。",
            "禁言、拉黑和设置房管会影响直播间，操作前请核对 UID。若只想在本机隐藏特定内容，请使用屏蔽词。",
        ],
        link: "前往弹幕",
        open: |shell, cx| shell.navigate(Page::Chat, cx),
    },
    Topic {
        title: "浮层与语音播报",
        icon: I::Layers,
        steps: &[
            "先确认弹幕页能收到消息。浮层与语音播报各有独立的事件选择，请分别检查需要展示或朗读的类型。",
            "浮层不显示时，核对目标显示器、位置和自动隐藏设置。开启自动隐藏后，收到新消息才会重新显示。",
            "TTS 没有声音时先试听，检查系统输出设备和音量。若试听正常，检查播报开关、事件和播报屏蔽词。",
        ],
        link: "前往输出",
        open: |shell, cx| shell.navigate(Page::Outputs, cx),
    },
    Topic {
        title: "WebSocket 广播",
        icon: I::Radio,
        steps: &[
            "广播把弹幕、礼物等只读事件发给浏览器源或脚本，与控制 OBS 的 WebSocket 服务器不同。",
            "默认监听 127.0.0.1:7391。建议先设置随机长令牌，避免其他网页读取消息。不要在直播画面中展示带令牌的地址。",
            "客户端使用 /ws 路径。无法连接时核对端口和令牌；连接后无消息时，检查弹幕监听和全局屏蔽词。",
        ],
        link: "查看连接设置",
        open: |shell, cx| shell.show_settings(CONNECTIONS, cx),
    },
    Topic {
        title: "停播与退出",
        icon: I::LogOut,
        steps: &[
            "结束直播前核对当前直播间。停播后，分别确认 OBS 已停止推流、B 站直播间已关闭。",
            "断开 OBS 不是停播。RTMPSRT 还依赖本机转发，推流期间不要断开 OBS 或退出应用。",
            "「设置 → 行为」可分别控制退出时是否停止 OBS 推流、是否关闭直播间。停止推流不会关闭 OBS 程序。",
        ],
        link: "查看退出行为",
        open: |shell, cx| shell.show_settings(BEHAVIOR, cx),
    },
    Topic {
        title: "备份与重置",
        icon: I::HardDrive,
        steps: &[
            "完全退出程序后，备份用户目录下的 .arcana/world 文件夹。使用 --config-dir 时请备份实际指定的目录。",
            "恢复默认设置会保留登录信息和屏蔽词；清除应用数据则会移除账号信息、历史和自定义模板。",
            "系统密码库里的登录信息不会随目录迁移。更换电脑后需重新扫码登录。请勿公开备份文件。",
        ],
        link: "查看维护选项",
        open: |shell, cx| shell.show_settings(MAINTENANCE, cx),
    },
];
