use super::Screen;
use crate::platform::policy::WindowPolicy;
use anyhow::{Context, Result, bail, ensure};
use gpui_kit::gpui::{self, App, Bounds, Pixels, Window, WindowOptions, point, px, size};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::collections::HashMap;
use x11rb::{
    connection::Connection,
    errors::ReplyError,
    properties::WmHints,
    protocol::{
        ErrorKind, Event,
        randr::{self, ConnectionExt as _},
        shape::{ConnectionExt as _, SK, SO},
        xproto::{
            ChangeWindowAttributesAux, ClipOrdering, ConfigureWindowAux, ConnectionExt as _,
            EventMask, StackMode, Window as XWindow,
        },
    },
    rust_connection::RustConnection,
};

pub(super) struct Platform {
    // 单独订阅根窗口事件，避免和 GPUI 的 XCB 事件循环争抢输入或改写事件掩码。
    conn: RustConnection,
    primary_root: usize,
    scale: f32,
    windows: HashMap<String, Surface>,
}

struct Surface {
    xid: XWindow,
    locked: bool,
}

impl Platform {
    pub(super) fn new(cx: &mut App, list_only: bool) -> Result<Self> {
        let (conn, primary_root) = x11rb::connect(None).context("cannot connect to X11")?;
        ensure!(
            !conn.query_extension(b"XWAYLAND")?.reply()?.present,
            "a native Wayland connection is required; XWayland fallback is disabled"
        );
        let randr = conn.randr_query_version(1, 3)?.reply()?;
        ensure!(
            (randr.major_version, randr.minor_version) >= (1, 3),
            "the X11 overlay requires RandR 1.3"
        );
        if !list_only {
            let shape = conn.shape_query_version()?.reply()?;
            ensure!(
                (shape.major_version, shape.minor_version) >= (1, 1),
                "X11 click-through requires SHAPE 1.1"
            );
            let events =
                ChangeWindowAttributesAux::new().event_mask(EventMask::SUBSTRUCTURE_NOTIFY);
            for root in &conn.setup().roots {
                conn.change_window_attributes(root.root, &events)?.check()?;
            }
        }

        // GPUI 在 X11 下以整个 X screen 为显示器，所有输出共用启动时的缩放。
        // 两端的 setup 都是连接时的快照，不能拿热插拔后的桌面尺寸反推缩放。
        let display = cx.primary_display().context("no primary X11 screen")?;
        let width = conn.setup().roots[primary_root].width_in_pixels;
        let scale = f32::from(width) / f32::from(display.bounds().size.width);
        Ok(Self {
            conn,
            primary_root,
            scale,
            windows: HashMap::new(),
        })
    }

    pub(super) fn screens(&mut self, _cx: &App) -> Result<Vec<Screen>> {
        let mut screens = Vec::new();
        for (index, root) in self.conn.setup().roots.iter().enumerate() {
            let resources = self.conn.randr_get_screen_resources_current(root.root)?;
            let primary = self.conn.randr_get_output_primary(root.root)?;
            let resources = resources.reply()?;
            let primary = primary.reply()?.output;
            let start = screens.len();
            for output in resources.outputs {
                let info = self
                    .conn
                    .randr_get_output_info(output, resources.config_timestamp)?;
                let Some(info) = current_resource(info.reply())? else {
                    continue;
                };
                if info.status != randr::SetConfig::SUCCESS
                    || info.connection == randr::Connection::DISCONNECTED
                    || info.crtc == x11rb::NONE
                {
                    continue;
                }
                let crtc = self
                    .conn
                    .randr_get_crtc_info(info.crtc, resources.config_timestamp)?;
                let Some(crtc) = current_resource(crtc.reply())? else {
                    continue;
                };
                if crtc.status != randr::SetConfig::SUCCESS || crtc.mode == x11rb::NONE {
                    continue;
                }
                // 沿用原浮层的连接器名；独立 X screen 的连接器可能同名。
                let name = String::from_utf8(info.name).context("invalid RandR output name")?;
                let id = if index == self.primary_root {
                    name.clone()
                } else {
                    format!("{index}:{name}")
                };
                let scale = self.scale;
                screens.push(Screen {
                    id,
                    name,
                    display_id: gpui::DisplayId::new(index as u64),
                    bounds: Bounds::new(
                        point(px(f32::from(crtc.x) / scale), px(f32::from(crtc.y) / scale)),
                        size(
                            px(f32::from(crtc.width) / scale),
                            px(f32::from(crtc.height) / scale),
                        ),
                    ),
                    primary: index == self.primary_root && output == primary,
                    native_id: output,
                    scale,
                });
            }
            // 未显式指定 RandR 主输出时，沿用默认 X screen 的第一个启用输出。
            if index == self.primary_root
                && !screens[start..].iter().any(|s| s.primary)
                && let Some(first) = screens.get_mut(start)
            {
                first.primary = true;
            }
        }
        Ok(screens)
    }

    pub(super) fn options(
        &mut self,
        policy: WindowPolicy,
        mut options: WindowOptions,
    ) -> Result<WindowOptions> {
        // GPUI 的 PopUp 从创建起就是 override-redirect 通知窗口，不会由窗口管理器
        // 重新定位、加边框或激活。GPUI 会在返回句柄前映射，先放在屏幕外，
        // 等 apply 设置好输入区域后再移入桌面，避免启动瞬间拦截点击。
        options.kind = gpui::WindowKind::PopUp;
        let mut frame = policy.frame;
        frame.origin.x = px(-f32::from(frame.size.width) - 4.0 / self.scale);
        options.window_bounds = Some(gpui::WindowBounds::Windowed(frame));
        Ok(options)
    }

    pub(super) fn apply(
        &mut self,
        window: &mut Window,
        screen: &Screen,
        policy: WindowPolicy,
    ) -> Result<()> {
        let RawWindowHandle::Xcb(handle) = HasWindowHandle::window_handle(window)?.as_raw() else {
            bail!("expected an XCB window for the X11 overlay");
        };
        let xid = handle.window.get();
        let locked = policy.locked();
        let previous = self.windows.get_mut(&screen.id).filter(|s| s.xid == xid);
        if previous.is_none() {
            let geometry = self.conn.get_geometry(xid)?.reply()?;
            ensure!(geometry.depth == 32, "X11 overlay requires an ARGB visual");
            let mut hints = WmHints::new();
            hints.input = Some(false);
            hints.set(&self.conn, xid)?.check()?;
        }
        if previous.as_ref().is_none_or(|s| s.locked != locked) {
            // 只改输入形状，不裁切绘制；解锁时恢复默认形状，随窗口缩放并保留拖动抓取。
            if locked {
                self.conn
                    .shape_rectangles(SO::SET, SK::INPUT, ClipOrdering::UNSORTED, xid, 0, 0, &[])?
                    .check()?;
            } else {
                self.conn
                    .shape_mask(SO::SET, SK::INPUT, xid, 0, 0, x11rb::NONE)?
                    .check()?;
            }
        }
        let frame = policy.frame.to_device_pixels(screen.scale);
        let placement = ConfigureWindowAux::new()
            .x(frame.origin.x.0)
            .y(frame.origin.y.0)
            .width(frame.size.width.0 as u32)
            .height(frame.size.height.0 as u32)
            .stack_mode(StackMode::ABOVE);
        self.conn.configure_window(xid, &placement)?.check()?;
        if let Some(surface) = previous {
            surface.locked = locked;
        } else {
            self.windows
                .insert(screen.id.clone(), Surface { xid, locked });
        }
        Ok(())
    }

    pub(super) fn drag_pointer(&self, screen: &Screen) -> Result<gpui::Point<Pixels>> {
        // 积压的移动事件可能仍以窗口原位置为基准，反复叠加局部偏移会让面板跳过指针。
        let pointer = self
            .conn
            .query_pointer(self.windows[&screen.id].xid)?
            .reply()?;
        Ok(point(
            px(f32::from(pointer.root_x) / self.scale),
            px(f32::from(pointer.root_y) / self.scale),
        ))
    }

    pub(super) fn remove(&mut self, screen: &Screen) -> Result<()> {
        // X 窗口和输入形状由 GPUI 销毁，这里只停止对其置顶。
        self.windows.remove(&screen.id);
        Ok(())
    }

    pub(super) fn taskbar(&mut self, _visible: bool) -> Result<()> {
        // X11 通知窗口不由任务栏管理；此选项只适用于 Windows 和 macOS。
        Ok(())
    }

    pub(super) fn ready(&mut self) -> Result<bool> {
        // 合成桌面不一定发送遮挡通知。只在普通顶层窗口映射或重排之后恢复置顶，
        // 忽略浮层自身和菜单等 override-redirect 窗口，避免相互反复抢占层级。
        let mut restack = false;
        while let Some(event) = self.conn.poll_for_event()? {
            match event {
                Event::MapNotify(e) => restack |= !e.override_redirect,
                Event::ConfigureNotify(e) => restack |= !e.override_redirect,
                Event::CirculateNotify(_) => restack = true,
                Event::Error(e) => bail!("X11 overlay: {e:?}"),
                _ => {}
            }
        }
        if restack {
            let raise = ConfigureWindowAux::new().stack_mode(StackMode::TOP_IF);
            for surface in self.windows.values() {
                self.conn.configure_window(surface.xid, &raise)?.check()?;
            }
        }
        Ok(true)
    }
}

// 在读取资源列表和查询详情之间可能正好发生拔屏。只忽略已消失的资源，
// 下一轮枚举使用新的拓扑，不能把连接断开等其他错误当成显示器消失。
fn current_resource<T>(reply: Result<T, ReplyError>) -> Result<Option<T>> {
    match reply {
        Ok(resource) => Ok(Some(resource)),
        Err(ReplyError::X11Error(e))
            if matches!(
                e.error_kind,
                ErrorKind::RandrBadOutput | ErrorKind::RandrBadCrtc
            ) =>
        {
            Ok(None)
        }
        Err(e) => Err(e.into()),
    }
}
