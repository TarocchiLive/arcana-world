//! 界面只做非阻塞提交；Go 工作协程串行消费，回执按请求号返回。

use async_channel::{Receiver, Sender, TrySendError, bounded};
use std::ffi::CStr;

pub const CAPACITY: usize = 16;

// 线上的操作名与显示文案分离，不把用户输入或凭据带入队列。
macro_rules! actions {
    ($($kind:ident => $name:literal, $label:literal;)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Action { $($kind,)+ }

        impl Action {
            pub fn name(self) -> &'static CStr {
                match self { $(Self::$kind => $name,)+ }
            }

            pub fn label(self) -> &'static str {
                match self { $(Self::$kind => $label,)+ }
            }
        }
    };
}

actions! {
    AppVersion => c"app.version", "读取版本";
    Login => c"account.login", "扫码登录";
    RefreshRoom => c"room.refresh", "刷新房间";
    SaveRoom => c"room.save", "保存房间信息";
    Cover => c"room.cover", "选择封面";
    Category => c"room.category", "选择分区";
    StreamInfo => c"room.stream_info", "推流信息";
    StartLive => c"room.start", "开始直播";
    ConnectObs => c"obs.connect", "连接 OBS";
    SendChat => c"chat.send", "发送弹幕";
    ConnectChat => c"chat.connect", "连接弹幕";
    RefreshMembers => c"members.refresh", "刷新名单";
    SearchMember => c"members.search", "查找观众";
    AddModerator => c"members.moderator", "添加房管";
    Block => c"members.block", "加入黑名单";
    Mute => c"members.mute", "禁言";
    SaveBlocklist => c"chat.blocklist", "保存屏蔽词";
    ChooseDisplays => c"overlay.displays", "选择浮层显示器";
    PreviewVoice => c"tts.preview", "试听语音";
    StopVoice => c"tts.stop", "停止试听";
    InstallVoiceModel => c"tts.install", "安装语音模型";
    VerifyVoiceModel => c"tts.verify", "校验语音模型";
    SaveSettings => c"settings.save", "保存设置";
    CheckUpdate => c"app.update", "检查更新";
    ResetSettings => c"settings.reset", "恢复默认设置";
    ClearData => c"app.clear", "清除应用数据";
}

#[derive(Clone, Copy, Debug)]
pub struct Command {
    pub id: u64,
    pub action: Action,
}

pub struct Event {
    pub id: u64,
    pub result: Outcome,
}

pub enum Outcome {
    Version(String),
    Unavailable,
}

pub struct Host {
    commands: Receiver<Command>,
    events: Sender<Event>,
}

pub struct Client {
    commands: Sender<Command>,
    events: Receiver<Event>,
    sequence: u64,
}

pub fn queues() -> (Host, Client) {
    let (send, commands) = bounded(CAPACITY);
    let (events, receive) = bounded(CAPACITY);
    (
        Host { commands, events },
        Client {
            commands: send,
            events: receive,
            sequence: 0,
        },
    )
}

impl Host {
    pub fn next_command(&self) -> Option<Command> {
        let command = self.commands.recv_blocking().ok()?;
        // 关闭时放弃尚未执行的命令，不把积压请求当成退出清理。
        (!self.commands.is_closed()).then_some(command)
    }

    pub fn reply(&self, event: Event) -> bool {
        self.events.send_blocking(event).is_ok()
    }

    pub fn close(&self) {
        self.commands.close();
        self.events.close();
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SubmitError {
    Full,
    Closed,
}

impl Client {
    pub fn close(&self) {
        self.commands.close();
        self.events.close();
    }

    pub fn submit(&mut self, action: Action) -> Result<Command, SubmitError> {
        self.sequence = self.sequence.wrapping_add(1);
        let command = Command {
            id: self.sequence,
            action,
        };
        self.commands.try_send(command).map_err(|err| match err {
            TrySendError::Full(_) => SubmitError::Full,
            TrySendError::Closed(_) => SubmitError::Closed,
        })?;
        Ok(command)
    }

    pub fn events(&self) -> Receiver<Event> {
        self.events.clone()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.close();
    }
}
