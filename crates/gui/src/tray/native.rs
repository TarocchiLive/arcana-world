use super::{MenuState, Sender, TrayEvent, tr};
use std::sync::Arc;
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{self, ContextMenu, MenuEvent, MenuEventHandler, MenuItem},
};

pub(crate) struct Tray {
    icon: TrayIcon,
    items: Items,
    previous: Option<MenuEventHandler>,
}

struct Items {
    status: MenuItem,
    action: MenuItem,
    lite: bool,
}

impl Items {
    fn build(state: MenuState) -> Result<(Self, Box<dyn ContextMenu>), String> {
        let status = MenuItem::with_id("arcana.status", state.status(), false, None);
        let id = if state.lite {
            "arcana.restore"
        } else {
            "arcana.enter"
        };
        let action = MenuItem::with_id(id, state.action(), state.enabled, None);
        let quit = MenuItem::with_id(
            "arcana.quit",
            tr("退出 Arcana World", "Quit Arcana World"),
            true,
            None,
        );
        let items: [&dyn menu::IsMenuItem; 3] = [&status, &action, &quit];
        // macOS 顶层菜单只接受子菜单，直接用子菜单本身作为弹出上下文。
        #[cfg(target_os = "macos")]
        let menu = menu::Submenu::with_items("Arcana World", true, &items);
        #[cfg(target_os = "windows")]
        let menu = menu::Menu::with_items(&items);
        let menu = menu.map_err(|err| err.to_string())?;
        Ok((
            Self {
                status,
                action,
                lite: state.lite,
            },
            Box::new(menu),
        ))
    }
}

impl Tray {
    pub(super) fn new(
        icon: Vec<u8>,
        events: Sender<TrayEvent>,
        state: MenuState,
    ) -> Result<Self, String> {
        let (items, menu) = Items::build(state)?;
        let icon = TrayIconBuilder::new()
            .with_icon(Icon::from_rgba(icon, 32, 32).map_err(|err| err.to_string())?)
            .with_tooltip("Arcana World")
            .with_menu(menu)
            .build()
            .map_err(|err| err.to_string())?;
        TrayIconEvent::set_event_handler(Some(|_| {}));
        let sender = events.clone();
        let previous = MenuEvent::set_event_handler(Some(Arc::new(move |event| {
            let event = match event.id.as_ref() {
                "arcana.enter" => TrayEvent::Enter,
                "arcana.restore" => TrayEvent::Restore,
                "arcana.quit" => TrayEvent::Quit,
                _ => return,
            };
            let _ = sender.try_send(event);
        })));
        let tray = Self {
            icon,
            items,
            previous,
        };
        let _ = events.try_send(TrayEvent::Availability(tray.registered()));
        Ok(tray)
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn registered(&self) -> bool {
        self.icon
            .ns_status_item()
            .is_some_and(|item| item.isVisible())
    }

    #[cfg(target_os = "windows")]
    pub(crate) fn registered(&self) -> bool {
        self.icon.set_tooltip(Some("Arcana World")).is_ok()
    }

    pub(crate) fn update(&mut self, state: MenuState) -> bool {
        if state.lite == self.items.lite {
            self.items.status.set_text(state.status());
            self.items.action.set_enabled(state.enabled);
        } else {
            match Items::build(state) {
                Ok((items, menu)) => {
                    self.icon.set_menu(Some(menu));
                    self.items = items;
                }
                Err(err) => {
                    eprintln!("Arcana World: {err}");
                    return false;
                }
            }
        }
        true
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        MenuEvent::set_event_handler(self.previous.take());
    }
}
