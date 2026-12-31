use super::*;
use gpui_kit::component::{
    Selectable,
    menu::{DropdownMenu, PopupMenuItem},
};

pub(super) struct Guide {
    search: Entity<InputState>,
    _subscription: Subscription,
    selected: &'static str,
    results: Vec<&'static Topic>,
}

impl Guide {
    fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let search = input(crate::tr("搜索帮助主题…", "Search topics…"), window, cx);
        let subscription = cx.subscribe(&search, |shell, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let guide = shell.preferences.guide.as_mut().unwrap();
                guide.filter(input.read(cx).value().trim());
                cx.notify();
            }
        });
        Self {
            search,
            _subscription: subscription,
            selected: TOPICS[0].id,
            results: TOPICS.iter().collect(),
        }
    }

    fn filter(&mut self, query: &str) {
        self.results.clear();
        self.results.extend(TOPICS.iter().filter(|topic| {
            query.is_empty()
                || [topic.title, topic.summary, topic.body].iter().any(|text| {
                    text.as_bytes()
                        .windows(query.len())
                        .any(|part| part.eq_ignore_ascii_case(query.as_bytes()))
                })
        }));
    }

    fn navigation(&self, active: Option<&Topic>, compact: bool, cx: &Context<Shell>) -> Div {
        let search = Input::new(&self.search)
            .h(px(36.))
            .aria_label(crate::tr("搜索帮助", "Search help"))
            .cleanable(true);
        if compact {
            let shell = cx.weak_entity();
            return column()
                .gap_2()
                .w_full()
                .child(search)
                .when_some(active, |el, topic| {
                    el.child(
                        Button::new("guide-topic")
                            .label(topic.title)
                            .w_full()
                            .h(px(36.))
                            .dropdown_menu(move |menu, _, cx| {
                                let Some(shell) = shell.upgrade() else {
                                    return menu;
                                };
                                let guide = shell.read(cx).preferences.guide.as_ref().unwrap();
                                guide.results.iter().fold(menu, |menu, &item| {
                                    let shell = shell.clone();
                                    menu.item(PopupMenuItem::new(item.title).on_click(
                                        move |_, _, cx| {
                                            shell.update(cx, |shell, cx| {
                                                shell
                                                    .preferences
                                                    .guide
                                                    .as_mut()
                                                    .unwrap()
                                                    .selected = item.id;
                                                shell.scroll.set_offset(Point::default());
                                                cx.notify();
                                            });
                                        },
                                    ))
                                })
                            }),
                    )
                });
        }
        let list = self.results.iter().map(|&topic| {
            let selected = active.is_some_and(|active| active.id == topic.id);
            Button::new(topic.id)
                .ghost()
                .accessibility_label(topic.title)
                .selected(selected)
                .aria_selected(selected)
                .w_full()
                .h_auto()
                .px(px(12.))
                .py(px(9.))
                .border_1()
                .border_color(cx.theme().transparent)
                .when(selected, |el| {
                    el.bg(cx.theme().background)
                        .border_color(cx.theme().border)
                        .shadow_xs()
                })
                .child(
                    column()
                        .min_w_0()
                        .w_full()
                        .gap(px(2.))
                        .whitespace_normal()
                        .child(
                            div()
                                .text_size(px(14.))
                                .line_height(px(19.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .when(selected, |el| el.text_color(cx.theme().primary))
                                .child(topic.title),
                        )
                        .child(
                            muted(topic.summary)
                                .text_size(px(12.5))
                                .line_height(px(17.5))
                                .font_weight(FontWeight::NORMAL),
                        ),
                )
                .on_click(cx.listener(move |shell, _, window, cx| {
                    window.blur(cx);
                    shell.preferences.guide.as_mut().unwrap().selected = topic.id;
                    shell.scroll.set_offset(Point::default());
                    cx.notify();
                }))
        });
        column()
            .flex_none()
            .w(px(280.))
            .gap(px(10.))
            .child(search)
            .child(column().gap(px(2.)).children(list))
    }
}

impl Shell {
    pub(crate) fn guide(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let guide = self
            .preferences
            .guide
            .get_or_insert_with(|| Guide::new(window, cx));
        // 直播台的「指南」按钮须清除旧搜索；通过侧栏返回则保留上次阅读的位置。
        if let Some(topic) = self.preferences.help_topic.take() {
            guide.selected = topic;
            if guide.search.read(cx).text() != "" {
                guide
                    .search
                    .update(cx, |state, cx| state.set_value("", window, cx));
                guide.filter("");
            }
        }
        let active = guide
            .results
            .iter()
            .copied()
            .find(|topic| topic.id == guide.selected)
            .or_else(|| guide.results.first().copied());
        let compact = window.viewport_size().width <= px(900.);
        let article = card(cx)
            .min_w_0()
            .when(!compact, |el| el.flex_1())
            .gap(px(18.))
            .px(px(30.))
            .py(px(26.));
        let article = if let Some(topic) = active {
            article
                .child(heading(topic.title).text_size(px(21.)).line_height(px(30.)))
                .child(muted(topic.summary).text_size(px(15.)).line_height(px(22.)))
                .child(
                    selectable(topic.body)
                        .id((ElementId::from("guide-body"), topic.id))
                        .text_size(px(14.))
                        .line_height(px(26.)),
                )
        } else {
            article
                .child(
                    heading(crate::tr("没有匹配的主题", "No matching topics")).text_size(px(21.)),
                )
                .child(muted(crate::tr(
                    "尝试其他关键词，或清空搜索框。",
                    "Try another search or clear the search field.",
                )))
        };
        column()
            .w_full()
            .flex_none()
            .gap(px(18.))
            .child(
                page_header(crate::tr("使用指南", "Guide"), "").child(
                    Button::new("open-docs")
                        .link()
                        .flex_none()
                        .h(px(28.))
                        .p_0()
                        .text_size(px(14.))
                        .label(crate::tr(
                            "打开项目文档 ↗",
                            "Open documentation (Chinese) ↗",
                        ))
                        .on_click(|_, _, cx| {
                            crate::open_link(cx, "https://tarocchilive.github.io/arcana-world/")
                        }),
                ),
            )
            .child(
                row()
                    .items_start()
                    .gap(px(18.))
                    .when(compact, |el| el.flex_col())
                    .child(guide.navigation(active, compact, cx))
                    .child(article),
            )
            .into_any_element()
    }
}

struct Topic {
    id: &'static str,
    title: &'static str,
    summary: &'static str,
    body: &'static str,
}

static TOPICS: std::sync::LazyLock<[Topic; 8]> = std::sync::LazyLock::new(|| {
    [
    Topic {
        id: "start",
        title: crate::tr("完成第一次开播", "Start your first broadcast"),
        summary: crate::tr("登录账号、准备房间、连接 OBS，然后确认开播。", "Sign in, prepare the room, connect OBS, then confirm going live."),
        body: crate::tr("1. 打开「账号」，用哔哩哔哩手机 App 扫码并确认登录。如二维码不可用，请复制链接在手机浏览器上打开并验证；不能在电脑浏览器中验证。请勿转发验证链接。登录后会自动载入直播间；没有显示时，回到直播台刷新房间。

2. 在直播台核对标题和分区，右侧「开播准备」会列出尚未完成的步骤。开关和下拉项修改后立即生效；数值在离开输入框或按 Enter 时保存；文本字段点「保存」或按 Enter 保存，按 Esc 撤销未保存的修改。

3. 在 OBS 中开启 WebSocket 服务器，填写相同的地址和密码后连接。启用「自动推流」时，开播会配置 OBS 并开始推流。

4. 点击顶栏的「开始直播」，核对确认内容。顶栏在每个页面都可用，并显示直播、OBS 和弹幕状态。以操作结果和直播状态为准；请求已提交不代表已经成功。

停播也需要确认。关闭窗口退出程序时，会按退出设置清理直播、OBS 和辅助进程。请在「设置 › 直播与退出」中分别确认是否停止 OBS 推流、关闭直播间。", "1. Open Accounts, scan the QR code with the Bilibili mobile app, and approve sign-in. If the QR code is unavailable, copy the link and open it in your phone's browser to verify; verification cannot be completed in a desktop browser. Your room loads automatically; if it does not appear, return to Studio and refresh the room.

2. Check the title and category in Studio; Ready to go live lists the remaining steps. Switches and menus apply immediately. Numbers save when you leave the field or press Enter. Text fields save with Save or Enter; Esc discards unsaved edits.

3. Enable the WebSocket server in OBS, enter its address and password, and connect. With automatic streaming enabled, going live configures OBS and starts its stream.

4. Choose Go live in the top bar and review the confirmation. The top bar is available on every page and shows live, OBS, and chat status. Check the operation result and live state; an accepted request is not a confirmed success.

Stopping also requires confirmation. Quitting applies the exit settings for a broadcast started in this session. Review both OBS and room settings in Settings › Streaming & exit."),
    },
    Topic {
        id: "obs",
        title: crate::tr("连接 OBS 与自动推流", "Connect OBS and automate streaming"),
        summary: crate::tr("连接地址、密码、自动连接和自动推流分别控制什么。", "Understand the address, password, auto-connect, and automatic streaming."),
        body: crate::tr("在 OBS 的「工具 → WebSocket 服务器设置」中开启服务器，点击「显示连接信息」查看密码。常用地址为 ws://127.0.0.1:4455，端口以 OBS 实际设置为准。将地址和密码填写到直播台或「设置 › 连接」中并分别保存，再点击「连接 OBS」。

「自动连接」在启动程序或开播需要连接时尝试连接 OBS。「自动推流」在开播取得推流信息后启动 OBS；未启用时，不会自动开始 OBS 推流。

修改地址或密码会断开现有连接，请重新连接。密码不会回填；无需修改时保持为空。如 OBS 未启用身份验证，可点击「清空」删除已保存的密码。

通常选择 RTMP 即可。使用 RTMPSRT 需要安装 libsrt 1.5，OBS 须与应用运行在同一台电脑上并保持连接。选择「SRT 优先」时，直播间没有 SRT 地址会退回 RTMP；「仅 SRT」不会自动切换。

已连接只表示控制通道可用，不等于正在推流。断开 OBS 也不等于停播。开播、停播和退出时请查看操作结果，分别核对 OBS 和直播间状态。", "Enable the server under Tools → WebSocket Server Settings in OBS. A common address is ws://127.0.0.1:4455; use the actual port configured in OBS. Save the matching address and password in Studio or Settings › Connections, then connect.

Auto-connect attempts to connect at application startup or when going live needs a connection. Automatic streaming starts OBS after live stream information has been obtained; disabling it prevents OBS from starting automatically.

Changing the address or password disconnects the current connection. Connect again afterward. Passwords stay hidden. Use Clear only if OBS authentication is off.

RTMP is the usual choice. RTMPSRT requires libsrt 1.5 and OBS on the same computer. Keep it connected. Prefer SRT falls back to RTMP when the room has no SRT address; SRT only does not.

Connected means the control channel is available, not that OBS is streaming. Read operation results when starting, stopping, or exiting; a failed stop is not reported as a successful stop."),
    },
    Topic {
        id: "room",
        title: crate::tr("编辑直播间", "Edit your live room"),
        summary: crate::tr("标题、分区、公告、标签、封面与直播延迟。", "Title, category, announcement, tags, cover, and stream delay."),
        body: crate::tr("先在侧栏底部确认当前账号。标题和公告在直播台直接编辑并保存；保存成功后才会更新直播间。

标签在直播台逐个添加或移除，移除前需确认，修改立即保存到直播间。最多 20 个，每个不超过 20 字；新标签需经平台审核，未通过时会提示。

选择分区时，可搜索名称并选择具体分区。分区未设置时不能开播。

封面可选择 PNG、JPEG 或 GIF 图片，文件不超过 20 MiB，像素总数不超过 2500 万。GIF 只使用首帧。拖动预览、使用方向键或滑块调整取景，滚轮或滑块调整缩放；可重置裁剪。输出与 B 站当前封面编辑器一致，为 720×540（4:3）。B 站 Web 端可能按 16:9 显示，重要内容请靠近中央。

点击「预览封面」后，裁剪结果会自动压缩为不超过 256 KiB 的 JPEG，透明区域使用白底。确认页展示最终上传图片及体积，最终确认后才会上传到 B 站。取消确认会返回裁剪并保留取景；关闭封面编辑或切换账号会清除草稿。平台审核状态与上传成功是两回事。

设置直播延时时，按提示范围输入秒数。留空或输入 0 后点击「应用」即可关闭延时。", "Check the active account at the bottom of the sidebar (top right on narrow screens) first. Edit the title and announcement directly in Studio, then save. The room updates only after saving succeeds.

Add or remove tags one at a time in Studio; removing asks for confirmation, and changes save to the room immediately. Up to 20 tags, 20 characters each. New tags go through Bilibili review, and rejected tags are reported.

Search category names and choose a specific category. You cannot go live without a category.

Choose or drop a PNG, JPEG or GIF, up to 20 MiB and 25 megapixels. Drag the preview or use arrow keys to position the crop; scroll or use the sliders to zoom. Reset restores the centered crop. Output matches Bilibili's current cover editor at 720×540 (4:3). Bilibili Web may display a 16:9 crop; keep important content near the center.

Preview cover compresses the crop to a JPEG up to 256 KiB and flattens transparency onto white. The confirmation shows the actual upload image and size; only final confirmation uploads it to Bilibili. Cancel returns to editing with the crop preserved. Closing the editor or switching accounts clears the draft. Successful upload does not mean platform review has completed.

Enter a stream delay in seconds within the displayed range. To turn it off, leave the field blank or enter 0, then click Apply."),
    },
    Topic {
        id: "chat",
        title: crate::tr("弹幕与用户管理", "Chat and user management"),
        summary: crate::tr("收发弹幕、查看观众与大航海，以及管理房管、黑名单和禁言。", "Send messages, view Audience and Fleet lists, and manage moderators, blocked users, and mutes."),
        body: crate::tr("登录并载入自己的直播间后即可发送弹幕。关闭接收或接收断线时仍可发送。每条最多 40 个字符；Enter 发送，Shift+Enter 换行。发送成功后清空原稿；失败时可修改后重发。等待结果时改写的内容会保留。离开弹幕页会清空输入。

暂停更新只停住页面内容，后台仍在接收。向上翻阅时点「最新消息」回到底部。离开弹幕页会结束暂停，返回时显示最新消息。

点击说话人名字可查看用户资料。右键消息或点击消息右侧的「操作」，可复制正文、复制 UID、查看用户资料、打开主页、禁言、拉黑或设为房管。键盘可在消息上按 Shift+F10 打开菜单，Esc 关闭。神秘用户与没有有效身份的系统消息不提供用户管理操作。

点击观众人数可打开观众列表。「观众」和「大航海」各显示前 20 名，支持刷新。「房管」「黑名单」「禁言名单」可查看已有名单、搜索用户名或 UID，并添加或解除相应状态。名单、用户资料和管理表单在浮窗中打开。禁言支持正整数小时或永久；管理写入均需确认。拉黑会解除与该用户的关系，并限制发言、投喂等互动。

提交前点「取消」或按 Esc，会返回用户资料、名单或时长选择。表单点「返回」不保留未提交的搜索或时长输入；在非确认浮窗点「关闭」或按 Esc 退出管理。

在「设置 › 弹幕」中调整监听开关、保留消息数和其他事件。「直播台 › 屏蔽词」可隐藏包含指定词的消息：全局屏蔽词既不显示也不播报，播报屏蔽词只跳过播报。应用离线期间错过的消息不会补录；历史检索仍在终端界面中提供。", "Sign in and load your room to send messages in Chat. You can still send when receiving is off or the chat feed disconnects. Messages may contain up to 40 characters. Enter sends; Shift+Enter adds a line break. A successful send clears the original draft. If sending fails, edit it or try again. Edits made while waiting are kept. Leaving Chat clears the input.

Pause updates to hold the displayed messages while receiving continues in the background. Choose Latest messages to return to the bottom. Leaving Chat ends the pause; returning loads the latest messages.

Click a sender's name to view their profile. Right-click a message or choose Actions beside it to copy its text or UID, view the sender, open their homepage, mute, block, or appoint them as a moderator. With a message focused, Shift+F10 opens the menu and Esc closes it. Mystery users and system messages without a valid identity have no user-management actions.

Click the audience count to open the viewer list. Audience and Fleet each show the top 20 members and support refresh. Moderators, Blacklist, and Muted users let you view existing lists, search by name or UID, and add or remove entries. Lists, profiles, and management forms open in dialogs. Mutes accept positive whole hours or a permanent duration. Changes require confirmation. Blocking removes the relationship with that user and restricts messaging, gifts, and other interactions.

Confirmation dialogs show only Cancel and the named action. Before submitting, Cancel or Esc returns to the user profile, list, or duration selection. Back discards unsubmitted search and duration input. Outside confirmation, Close or Esc exits management and returns focus to the action entry point.

Use Settings › Chat to adjust listening, the message limit, and additional events. Studio › Block words hides messages containing chosen words: global words are neither shown nor read aloud, and speech words are only skipped by speech. Messages missed while the application was offline are not fetched later. History search remains in the terminal interface. The interface language does not translate audience messages."),
    },
    Topic {
        id: "overlay",
        title: crate::tr("浮层", "Overlay"),
        summary: crate::tr("开启浮层、选择显示器、调整外观和显示事件。", "Enable the overlay, choose displays, and configure appearance and events."),
        body: crate::tr("在「浮层」中选择样式并开启「桌面浮层」。浮层显示在运行 Arcana World 的电脑上，半透明、不抢焦点，鼠标可穿透。

选择显示器，再调整位置、字体、颜色和透明度；在该电脑上查看实际效果。精美浮层可显示观众头像，昵称右侧的粉丝牌显示简称和等级。还可开启「无新消息时自动隐藏」并设置等待秒数：超时后面板约 0.8 秒内渐隐，新消息到达时立即渐显。

开启「弹幕逐条渐隐」后，每条消息从收到时单独计时，默认 8 秒后消失。可调整「单条显示时长」，房间状态保持显示。

在「弹幕姬事件」中勾选需要显示的事件。用「示例预览」查看效果，离开浮层页时会恢复真实内容。切换页面不会停止监听。

为什么看不到浮层或弹幕？
检查浮层开关、选中的显示器和外观设置；开启了自动隐藏时，面板会在无新消息时隐藏。确认弹幕监听已开启，当前直播间正在接收事件，检查对应事件是否已勾选，以及消息是否被屏蔽词隐藏。

完整浮层说明：https://github.com/TarocchiLive/arcana-world/blob/main/cmd/arcana-world-overlay/README.md", "Under Overlay, choose a style and turn on Desktop overlay. The overlay appears on the computer running Arcana World. It is semi-transparent, focus-free, and click-through.

Choose displays, then adjust position, typography, colors, and opacity. Check the result on that computer. The Elegant overlay shows viewer avatars and a badge with the fan club’s short name and level next to the nickname. It can hide itself when no new messages arrive: turn on Hide when no new messages and set the wait in seconds. The panel fades out over about 0.8 seconds and fades back in when a new message arrives.

Turn on Fade out each message to time each message separately from the moment it arrives. Message lifetime defaults to 8 seconds. Room status stays visible.

Choose what to display under Overlay events. Use Sample preview to check the result. Leaving Overlay restores live content without stopping chat listening.

Why is the overlay or chat not visible?
Check the overlay switch, selected displays, and appearance settings; with automatic hiding on, the panel hides while there are no new messages. Make sure chat listening is enabled, the active room is receiving events, the relevant events are selected, and the messages are not hidden by block words.

Full overlay guide: https://github.com/TarocchiLive/arcana-world/blob/main/cmd/arcana-world-overlay/README.en.md"),
    },
    Topic {
        id: "tts",
        title: crate::tr("语音播报", "Speech"),
        summary: crate::tr("选语音、配置云端密钥和本地模型、排查没有声音。", "Pick a voice, set up cloud keys and local models, and fix missing sound."),
        body: crate::tr("选哪种语音？
Edge：免费，不用注册，选好音色就能用，偶尔会暂时连不上。
千问、豆包：付费的云端语音，更稳定，需要自己的 API Key。
MeloTTS、Kokoro、Piper：本地语音，第一次要下载模型，之后不联网也能用。合成会占用电脑性能，玩游戏直播时留意。

怎样开始？
1. 在「语音播报」中选择语音供应商。
2. 选择音色；云端语音填写 API Key，本地语音安装模型。
3. 点「试听语音」，确认能听到声音。
4. 在「语音事件」里勾选要读的内容，再打开语音播报。默认不播报点赞。
声音从运行 Arcana World 的电脑播放。每个供应商的设置单独保存，换回来不用重新填写。

千问
在阿里云百炼开通语音合成，创建 API Key 后填入设置。默认服务地址对应中国内地，国际站账号请改成所在地域的地址。
说明：https://www.alibabacloud.com/help/en/model-studio/qwen-tts-api

豆包
在火山引擎开通语音合成，获取 API Key 后填入设置。默认音色是 Vivi 2.0；要换音色，填写已开通的资源 ID 和音色 ID。
音色列表：https://www.volcengine.com/docs/6561/1257544

API Key 保存后不再显示，需要更换时直接重新填写。

本地模型
MeloTTS：中英双语，一个女声，约 175 MB。
Kokoro v1.1：中英双语，103 个音色，约 405 MB。
Piper：只说英语，美式女声，约 72 MB。
选择本地模型后点「安装模型」。下载可以随时取消，下次接着下。模型放在主程序旁的 models/tts 文件夹，这个文件夹需要能写入。
网络不方便时可以手动下载，方法见：https://github.com/TarocchiLive/arcana-world/blob/main/crates/tts/README.md
MeloTTS 和 Kokoro 默认使用 GPU，Piper 默认使用 CPU；提示 GPU 无法启动时，在设置里把「运行设备」改成 CPU。

没有声音怎么办？
试听也没声音：检查这台电脑的输出设备、系统音量和 TTS 音量。
出现错误提示：按提示检查网络、代理、API Key 或模型。在线语音失败时会自动重试两次，仍不成功才提示。
试听正常但直播时不读：检查语音播报开关、弹幕监听和事件选择。语音播报只读打开后收到的新事件。

怎样停下来？
「停止播放并清空队列」会立刻停止正在读的内容；不想再读后续事件，就关闭语音播报。", "Which voice should I use?
Edge: free, no sign-up. Pick a voice and it works, though it can be unreachable for a while now and then.
Qwen and Doubao: paid cloud voices. More reliable, and you need your own API key.
MeloTTS, Kokoro, and Piper: local voices. Download the model once, then they work offline. They use some of your computer's power, so keep an eye on it while streaming games.

How do I start?
1. Open Speech and choose a speech provider.
2. Pick a voice. For a cloud voice, enter your API key; for a local voice, install the model.
3. Choose Preview voice and make sure you can hear it.
4. In Voice events, choose what should be read, then turn on Speech. Likes are off by default.
Sound plays on the computer running Arcana World. Each provider keeps its own settings, so switching back does not lose them.

Qwen
Turn on speech synthesis in Alibaba Cloud Model Studio, create an API key, and enter it in the settings. The default address is for the Chinese mainland region; for an international account, change it to your region's address.
Guide: https://www.alibabacloud.com/help/en/model-studio/qwen-tts-api

Doubao
Turn on speech synthesis in Volcano Engine, get an API key, and enter it in the settings. The default voice is Vivi 2.0. To use another voice, enter a resource ID and voice ID your account has access to.
Voice list: https://www.volcengine.com/docs/6561/1257544

A saved API key is not shown again. To change it, just enter a new one.

Local models
MeloTTS: Chinese and English, one female voice, about 175 MB.
Kokoro v1.1: Chinese and English, 103 voices, about 405 MB.
Piper: English only, an American female voice, about 72 MB.
Choose Install model in the settings. You can cancel a download at any time and it picks up where it left off next time. Models are kept in the models/tts folder next to the main program, which must be writable.
If downloading in the app is a problem, you can download a model yourself: https://github.com/TarocchiLive/arcana-world/blob/main/crates/tts/README.en.md
MeloTTS and Kokoro default to GPU, Piper to CPU. If you see an error that the GPU cannot start, change Run on to CPU in the settings.

Why is there no sound?
The preview is silent too: check this computer's output device, the system volume, and the TTS volume.
An error appears: check the network, proxy, API key, or model as the message says. Online voices retry twice on their own before showing an error.
The preview works but nothing is read during a stream: check the speech switch, chat listening, and the selected events. Only events that arrive after you turn speech on are read.

How do I stop it?
Choose Stop playback and clear queue to stop the current message immediately. To stop reading new events, turn speech off."),
    },
    Topic {
        id: "privacy",
        title: crate::tr("面板访问与账号安全", "Account security and privacy"),
        summary: crate::tr("本机访问、账号切换和退出行为。", "Local access, switching accounts and quitting."),
        body: crate::tr("桌面界面直接在本机运行，无需打开浏览器，也不需要面板访问令牌。默认启动项和临时界面的命令用法见 --help。

点窗口关闭按钮会退出程序。要保留直播和输出，请先保存修改，再点左上角 Arcana World 旁的「轻量模式」图标。主窗口关闭，未保存的编辑会丢弃。从系统托盘选择「恢复主窗口」可返回直播台。托盘不可用时，主窗口会保持打开。

托盘菜单还可以打开直播间网页、连接 OBS、开关桌面浮层和语音播报，以及停止播放并清空队列。

在「账号」中用哔哩哔哩手机客户端扫码并确认登录。核对昵称与 UID 后再使用该账号。二维码过期时重新发起登录；不要分享二维码、验证链接、登录凭据或推流密钥。登录失效时请重新扫码。

界面不会显示已保存的登录 Cookie 或 OBS 密码。推流密钥只在主动查看时显示。切换或删除当前账号前，程序会检查并清理旧账号的直播状态，确认提示会说明影响。不要在身份切换进行中重复提交操作。移除只会删除本机登录信息，不会注销 B 站账号。

启动参数中的临时覆盖仅本次运行生效，相关字段会禁用。在「设置 › 直播与退出」中可分别控制退出时是否停止 OBS 推流、是否关闭直播间。停止推流不会关闭 OBS 程序。

「设置 › WebSocket 广播」与控制 OBS 的 WebSocket 服务器不同。广播把弹幕、礼物等只读事件发给浏览器源或脚本。默认监听 127.0.0.1:7391，客户端使用 /ws 路径。建议先设置随机长令牌，不要在直播画面中展示带令牌的地址。

备份前请完全退出程序，复制用户目录下的 .arcana/world 文件夹。使用 --config-dir 时请备份实际指定的目录。系统密码库中的登录信息不会随目录迁移，更换电脑后需重新扫码。请勿公开备份文件。", "The native window runs locally and needs no browser or panel access token. See --help for startup options.

Closing the window quits the app. To keep the broadcast and outputs running, save your changes and select the Lite Mode icon next to Arcana World at the top left. This closes the window and discards unsaved edits. Choose Restore Main Window from the system tray to return to Studio. If the tray is unavailable, the window stays open.

The tray menu can also open your live room page, connect OBS, turn the overlay and speech on or off, and stop playback and clear the queue.

Scan with the Bilibili app under Accounts. Check the name and UID before signing in. If the QR code or session expires, scan again. Never share QR codes, verification links, credentials or stream keys.

Saved cookies and OBS passwords are hidden. Stream keys are only displayed on request. Switching or removing the active account may stop its broadcast and OBS stream. Check the confirmation carefully. Removing an account only deletes its local sign-in data.

Command-line overrides disable the corresponding fields for this session. Settings › Streaming & exit controls whether quitting stops OBS streaming and ends a broadcast started here. Stopping the stream does not quit OBS.

Settings › WebSocket broadcast forwards read-only events to browser sources and scripts, separate from OBS control. The default address is 127.0.0.1:7391, path /ws. Set a long random token. Keep URLs containing tokens off stream.

Quit before backing up .arcana/world in your home directory or the path set by --config-dir. Credentials in the system keyring do not migrate with the directory. Sign in again on the new computer and keep backups private."),
    },
    Topic {
        id: "troubleshooting",
        title: crate::tr("排查连接与操作失败", "Troubleshoot connections and operations"),
        summary: crate::tr("连接异常、OBS 失败、弹幕无消息和辅助程序错误。", "Connection problems, OBS errors, missing chat and helper failures."),
        body: crate::tr("操作失败时，请查看通知和「操作记录」。请求已提交不代表执行成功，请根据操作结果核对直播间状态，避免连点开播或重复发送。

无法登录或加载房间：检查当前账号、网络和「设置 › 连接」中的网络代理。代理留空使用系统环境变量，输入 direct 直连。请勿在地址中填写账号、密码或查询参数。修改代理会重新连接并加载直播间。

OBS 连接失败：检查 WebSocket 服务器是否开启，以及地址、端口和密码是否一致。修改连接设置后需要重新连接。

开播失败或黑屏：B 站要求身份验证时，在手机上按提示完成验证后重试。错误码 60045 表示平台限制，请按 B 站提示处理。房间显示「直播中」不代表 OBS 已推流。若关闭了自动推流，请手动开始。已推流但黑屏或无声时，检查 OBS 预览、场景来源和混音器。

没有弹幕或语音：确认当前账号与房间、监听开关、屏蔽词，以及「浮层」和「语音播报」的事件选择。在线语音合成需要网络，音频和浮层还需要对应辅助程序。

设置无法修改：查看字段是否被启动参数覆盖，或是否有操作正在进行。

需要详细原因时，查看数据目录下的 logs/arcana-world.log；以 --log-level debug 启动可记录更多细节。分享记录前请隐去房间隐私和推流密钥。清除应用数据会删除账号、配置、历史和日志并退出，不应作为第一步排障操作。", "Check notifications and Activity for the result before repeating a command.

Sign-in or room loading: check your account, network and proxy under Settings › Connections. Leave it blank for system settings or enter direct to bypass proxies. Omit credentials and query parameters. Changing proxy reloads the room.

OBS: enable the WebSocket server and check the address, port and password. Reconnect after editing settings.

Stream failed or blank: complete any Bilibili identity check on your phone. Error 60045 indicates a platform restriction. Follow Bilibili's instructions. A live room does not mean OBS is streaming. Start streaming manually if necessary. Check the OBS preview, sources and mixer for missing video or audio.

Missing chat or speech: verify account, room, listening, block words, and selected events in Overlay and Speech. Online speech requires a network connection. Voice and overlay require their respective helpers.

Unavailable settings: check for startup overrides or pending operations.

See logs/arcana-world.log in the data directory or launch with --log-level debug for details. Remove private information and stream keys before sharing. Erasing application data deletes accounts, preferences, history and logs and quits the app."),
    },
]
});
