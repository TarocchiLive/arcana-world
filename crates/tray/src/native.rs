use super::{Commands, Events, Language, Mailbox, MenuState, Service, TrayEvent};
use std::sync::Arc;
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{
        self, CheckMenuItem, ContextMenu, MenuEvent, MenuEventHandler, MenuItem, PredefinedMenuItem,
    },
};

pub(super) struct Tray {
    pub(super) icon: TrayIcon,
    language: Language,
    events: Arc<Mailbox<Events>>,
    commands: Arc<Mailbox<Commands>>,
    items: Items,
    previous: Option<MenuEventHandler>,
}

struct Items {
    status: MenuItem,
    obs: MenuItem,
    overlay: CheckMenuItem,
    voice: CheckMenuItem,
    silence: MenuItem,
    action: MenuItem,
    state: MenuState,
}

const ROOM: &str = "arcana.room.";

impl Items {
    fn build(state: MenuState, language: Language) -> Result<(Self, Box<dyn ContextMenu>), String> {
        let status = MenuItem::with_id("arcana.status", language.status(state.live), false, None);
        let id = if state.lite {
            "arcana.restore"
        } else {
            "arcana.enter"
        };
        let action = MenuItem::with_id(id, language.action(state.lite), state.switchable, None);
        // 房间号随菜单标识传给回调，换房时重建菜单。
        let room = MenuItem::with_id(
            format!("{ROOM}{}", state.room),
            language.room(),
            state.room != 0,
            None,
        );
        let obs = MenuItem::with_id("arcana.obs", language.obs(), state.can_connect(), None);
        let overlay = CheckMenuItem::with_id(
            "arcana.overlay",
            language.overlay(),
            state.can_toggle_overlay(),
            state.overlay,
            None,
        );
        let voice = CheckMenuItem::with_id(
            "arcana.voice",
            language.voice(),
            state.can_toggle_voice(),
            state.voice,
            None,
        );
        let silence = MenuItem::with_id("arcana.silence", language.silence(), state.voice, None);
        let quit = MenuItem::with_id("arcana.quit", language.quit(), true, None);
        let (outputs, session) = (
            PredefinedMenuItem::separator(),
            PredefinedMenuItem::separator(),
        );
        let items: [&dyn menu::IsMenuItem; 10] = [
            &status, &room, &obs, &outputs, &overlay, &voice, &silence, &session, &action, &quit,
        ];
        // macOS 顶层菜单只接受子菜单，直接用子菜单本身作为弹出上下文。
        #[cfg(target_os = "macos")]
        let menu = menu::Submenu::with_items("Arcana World", true, &items);
        #[cfg(target_os = "windows")]
        let menu = menu::Menu::with_items(&items);
        let menu = menu.map_err(|err| err.to_string())?;
        Ok((
            Self {
                status,
                obs,
                overlay,
                voice,
                silence,
                action,
                state,
            },
            Box::new(menu),
        ))
    }
}

impl Tray {
    pub(super) fn new(service: &Service, language: Language) -> Result<Self, String> {
        let (items, menu) = Items::build(MenuState::default(), language)?;
        let (image, width, height) = crate::tray_icon()?;
        // 不使用默认的无界鼠标事件通道。必须在创建图标前设置，首次分发就会锁定处理器。
        TrayIconEvent::set_event_handler(Some(|_| {}));
        let builder = TrayIconBuilder::new();
        // 菜单栏模板按 20×18 点显示，前景色由系统决定。
        #[cfg(target_os = "macos")]
        let builder = builder.with_icon_templated(
            Icon::from_rgba_with_scale(image, width, height, 2.0).map_err(|err| err.to_string())?,
        );
        #[cfg(target_os = "windows")]
        let builder = builder
            .with_icon(Icon::from_rgba(image, width, height).map_err(|err| err.to_string())?);
        let icon = builder
            .with_tooltip("Arcana World")
            .with_menu(menu)
            .build()
            .map_err(|err| err.to_string())?;
        let sender = service.events.clone();
        let previous = MenuEvent::set_event_handler(Some(Arc::new(move |event| {
            let event = match event.id.as_ref() {
                "arcana.enter" => TrayEvent::Enter,
                "arcana.restore" => TrayEvent::Restore,
                "arcana.quit" => TrayEvent::Quit,
                "arcana.obs" => TrayEvent::ConnectObs,
                "arcana.overlay" => TrayEvent::ToggleOverlay,
                "arcana.voice" => TrayEvent::ToggleVoice,
                "arcana.silence" => TrayEvent::Silence,
                id => {
                    if let Some(room) = id.strip_prefix(ROOM).and_then(|id| id.parse().ok()) {
                        crate::open_room(room);
                    }
                    return;
                }
            };
            sender.send(event);
        })));
        let tray = Self {
            icon,
            language,
            events: service.events.clone(),
            commands: service.commands.clone(),
            items,
            previous,
        };
        tray.probe();
        Ok(tray)
    }

    fn probe(&self) {
        self.events.send(TrayEvent::Availability(self.registered()));
    }

    pub(super) fn process(&mut self) -> bool {
        let Some(commands) = self.commands.take() else {
            return false;
        };
        if let Some(state) = commands.menu
            && !self.update(state)
        {
            return false;
        }
        if commands.probe {
            self.probe();
        }
        true
    }

    #[cfg(target_os = "macos")]
    fn registered(&self) -> bool {
        self.icon
            .ns_status_item()
            .is_some_and(|item| item.isVisible())
    }

    #[cfg(target_os = "windows")]
    fn registered(&self) -> bool {
        self.icon.set_tooltip(Some("Arcana World")).is_ok()
    }

    fn update(&mut self, state: MenuState) -> bool {
        let items = &mut self.items;
        if state.lite == items.state.lite && state.room == items.state.room {
            if state.live != items.state.live {
                items.status.set_text(self.language.status(state.live));
            }
            items.action.set_enabled(state.switchable);
            items.obs.set_enabled(state.can_connect());
            items.overlay.set_enabled(state.can_toggle_overlay());
            items.voice.set_enabled(state.can_toggle_voice());
            items.silence.set_enabled(state.voice);
            // 系统会在点击时自行翻转勾选，始终以宿主状态覆盖。
            items.overlay.set_checked(state.overlay);
            items.voice.set_checked(state.voice);
            items.state = state;
        } else {
            match Items::build(state, self.language) {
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
