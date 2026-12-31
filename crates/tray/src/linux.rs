use super::{Events, Language, Mailbox, MenuState, Service, TrayEvent};
use ksni::{
    MenuItem, TrayMethods,
    menu::{CheckmarkItem, StandardItem},
};
use std::{sync::Arc, time::Duration};
use tokio::{runtime::Builder, sync::Notify, time::timeout};

#[derive(Default)]
pub(super) struct Wake {
    commands: Notify,
    stopped: Notify,
}

impl Wake {
    pub(super) fn notify(&self) {
        self.commands.notify_one();
    }

    pub(super) fn stop(&self) {
        self.stopped.notify_one();
    }
}

struct Item {
    icon: ksni::Icon,
    events: Arc<Mailbox<Events>>,
    language: Language,
    state: MenuState,
    available: std::cell::Cell<Option<bool>>,
}

impl Item {
    fn action(label: &str, enabled: bool, event: TrayEvent) -> MenuItem<Self> {
        StandardItem {
            label: label.into(),
            enabled,
            activate: Box::new(move |item: &mut Self, _| item.events.send(event)),
            ..Default::default()
        }
        .into()
    }

    fn check(label: &str, enabled: bool, checked: bool, event: TrayEvent) -> MenuItem<Self> {
        CheckmarkItem {
            label: label.into(),
            enabled,
            checked,
            activate: Box::new(move |item: &mut Self, _| item.events.send(event)),
            ..Default::default()
        }
        .into()
    }

    fn report(&self, available: bool) {
        self.available.set(Some(available));
        self.events.send(TrayEvent::Availability(available));
    }
}

// D-Bus 服务意外结束时也要主动通知 Go，不能等下一次菜单修改。
impl Drop for Item {
    fn drop(&mut self) {
        if self.available.get() == Some(true) {
            self.report(false);
        }
    }
}

impl ksni::Tray for Item {
    const MENU_ON_ACTIVATE: bool = true;

    fn id(&self) -> String {
        "org.tarocchilive.arcana-world".into()
    }

    fn title(&self) -> String {
        "Arcana World".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![self.icon.clone()]
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        let (state, language) = (self.state, self.language);
        let switch = if state.lite {
            TrayEvent::Restore
        } else {
            TrayEvent::Enter
        };
        vec![
            StandardItem {
                label: language.status(state.live).into(),
                enabled: false,
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: language.room().into(),
                enabled: state.room != 0,
                activate: Box::new(|item: &mut Self, _| crate::open_room(item.state.room)),
                ..Default::default()
            }
            .into(),
            Self::action(language.obs(), state.can_connect(), TrayEvent::ConnectObs),
            MenuItem::Separator,
            Self::check(
                language.overlay(),
                state.can_toggle_overlay(),
                state.overlay,
                TrayEvent::ToggleOverlay,
            ),
            Self::check(
                language.voice(),
                state.can_toggle_voice(),
                state.voice,
                TrayEvent::ToggleVoice,
            ),
            Self::action(language.silence(), state.voice, TrayEvent::Silence),
            MenuItem::Separator,
            Self::action(language.action(state.lite), state.switchable, switch),
            Self::action(language.quit(), true, TrayEvent::Quit),
        ]
    }

    fn tray_unavailable(&self, _: ksni::Error) -> bool {
        self.report(false);
        true
    }

    fn tray_available(&self) {
        self.report(true);
    }
}

pub(super) fn run(service: &Service, language: Language) -> Result<(), String> {
    let (mut data, width, height) = crate::tray_icon()?;
    // StatusNotifierItem 使用网络字节序的 ARGB。
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.rotate_right(1);
    }
    let item = Item {
        icon: ksni::Icon {
            width: width as i32,
            height: height as i32,
            data,
        },
        events: service.events.clone(),
        language,
        state: MenuState::default(),
        available: None.into(),
    };
    // 在初始线程驱动 D-Bus；停止信号可打断注册及更新，不在宿主留下托盘线程。
    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| err.to_string())?;
    let result = runtime.block_on(async {
        let handle = tokio::select! {
            biased;
            _ = service.wake.stopped.notified() => return Ok(()),
            result = timeout(DBUS_TIMEOUT, item.assume_sni_available(true).spawn()) => {
                result.map_err(|_| "tray registration timed out")?.map_err(|err| err.to_string())?
            },
        };
        let result = tokio::select! {
            biased;
            _ = service.wake.stopped.notified() => Ok(()),
            result = process(service, &handle) => result,
        };
        // 宿主已失联时，不能无限等待 D-Bus 的退出回执。运行时随 run 返回一起释放。
        let _ = timeout(Duration::from_secs(1), handle.shutdown()).await;
        result
    });
    runtime.shutdown_timeout(Duration::from_secs(1));
    result
}

const DBUS_TIMEOUT: Duration = Duration::from_secs(5);

async fn process(service: &Service, handle: &ksni::Handle<Item>) -> Result<(), String> {
    service.probe();
    loop {
        service.wake.commands.notified().await;
        let Some(commands) = service.commands.take() else {
            return Ok(());
        };
        // 在服务锁内报告注册和探测结果，不覆盖同时到达的宿主断开事件。
        let update = handle.update(|item| {
            if let Some(state) = commands.menu {
                item.state = state;
            }
            if commands.probe {
                item.report(item.available.get().unwrap_or(true));
            }
        });
        if timeout(DBUS_TIMEOUT, update)
            .await
            .map_err(|_| "tray update timed out")?
            .is_none()
        {
            return Ok(());
        }
    }
}
