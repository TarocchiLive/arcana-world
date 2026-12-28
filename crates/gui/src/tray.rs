use crate::tr;
use async_channel::Sender;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub(crate) use linux::Tray;
#[cfg(not(target_os = "linux"))]
mod native;
#[cfg(not(target_os = "linux"))]
pub(crate) use native::Tray;

#[derive(Clone, Copy, Debug)]
pub(crate) enum TrayEvent {
    Enter,
    Restore,
    Quit,
    Availability(bool),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct MenuState {
    pub(crate) live: Option<bool>,
    pub(crate) lite: bool,
    pub(crate) enabled: bool,
}

impl MenuState {
    fn status(self) -> &'static str {
        match self.live {
            Some(true) => tr("直播中", "LIVE"),
            Some(false) => tr("未开播", "Off air"),
            None => tr("直播状态未知", "Live status unknown"),
        }
    }

    fn action(self) -> &'static str {
        if self.lite {
            tr("恢复主窗口", "Restore Main Window")
        } else {
            tr("进入轻量模式", "Enter Lite Mode")
        }
    }
}

pub(crate) fn create(events: Sender<TrayEvent>, state: MenuState) -> Result<Tray, String> {
    let icon = image::load_from_memory_with_format(
        include_bytes!("../../../assets/arcana-world-icon.webp"),
        image::ImageFormat::WebP,
    )
    .map_err(|err| err.to_string())?
    .resize_exact(32, 32, image::imageops::FilterType::Lanczos3)
    .into_rgba8()
    .into_raw();
    Tray::new(icon, events, state)
}
