use super::{MenuState, Sender, TrayEvent, tr};
use ksni::{blocking::TrayMethods, menu::StandardItem};
use std::sync::mpsc;

pub(crate) struct Tray(mpsc::Sender<MenuState>);

struct Item {
    icon: Vec<u8>,
    events: Sender<TrayEvent>,
    state: MenuState,
    available: std::cell::Cell<bool>,
}

impl Item {
    fn report(&self, available: bool) {
        self.available.set(available);
        let _ = self.events.try_send(TrayEvent::Availability(available));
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
        vec![ksni::Icon {
            width: 32,
            height: 32,
            data: self.icon.clone(),
        }]
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        let action = if self.state.lite {
            TrayEvent::Restore
        } else {
            TrayEvent::Enter
        };
        vec![
            StandardItem {
                label: self.state.status().into(),
                enabled: false,
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: self.state.action().into(),
                enabled: self.state.enabled,
                activate: Box::new(move |item: &mut Self, _| {
                    let _ = item.events.try_send(action);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: tr("退出 Arcana World", "Quit Arcana World").into(),
                activate: Box::new(|item: &mut Self, _| {
                    let _ = item.events.try_send(TrayEvent::Quit);
                }),
                ..Default::default()
            }
            .into(),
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

impl Tray {
    pub(super) fn new(
        mut icon: Vec<u8>,
        events: Sender<TrayEvent>,
        state: MenuState,
    ) -> Result<Self, String> {
        for pixel in icon.chunks_exact_mut(4) {
            pixel.rotate_right(1);
        }
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("arcana-tray".into())
            .spawn(move || {
                let item = Item {
                    icon,
                    events: events.clone(),
                    state,
                    available: true.into(),
                };
                let handle = match item.spawn() {
                    Ok(handle) => handle,
                    Err(err) => {
                        eprintln!("Arcana World: {err}");
                        let _ = events.try_send(TrayEvent::Availability(false));
                        return;
                    }
                };
                // 在服务锁内报告注册结果，避免覆盖同时到达的宿主断开事件。
                if handle
                    .update(|item| item.report(item.available.get()))
                    .is_some()
                {
                    while !handle.is_stopped() {
                        let mut state = match rx.recv_timeout(std::time::Duration::from_secs(5)) {
                            Ok(state) => state,
                            Err(mpsc::RecvTimeoutError::Timeout) => continue,
                            Err(mpsc::RecvTimeoutError::Disconnected) => {
                                handle.shutdown().wait();
                                return;
                            }
                        };
                        for next in rx.try_iter() {
                            state = next;
                        }
                        if handle.update(|item| item.state = state).is_none() {
                            break;
                        }
                    }
                }
                let _ = events.try_send(TrayEvent::Availability(false));
            })
            .map_err(|err| err.to_string())?;
        Ok(Self(tx))
    }

    pub(crate) fn update(&mut self, state: MenuState) -> bool {
        self.0.send(state).is_ok()
    }
}
