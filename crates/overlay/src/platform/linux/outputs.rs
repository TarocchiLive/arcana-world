use super::Screen;
use anyhow::{Context, Result, ensure};
use gpui_kit::gpui::{App, Bounds, DevicePixels, Pixels, Point, Size, point, px, size};
use std::{collections::BTreeMap, io::ErrorKind};
use uuid::Uuid;
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum,
    backend::WaylandError,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_output, wl_registry},
};
use wayland_protocols::xdg::xdg_output::zv1::client::{
    zxdg_output_manager_v1::ZxdgOutputManagerV1, zxdg_output_v1,
};

// GPUI 只公开当前连接内的 DisplayId 和从 wl_output.name 生成的 UUID，
// 不公开连接器或分数缩放下的桌面坐标。独立连接只订阅输出，不创建表面。
pub(super) struct Outputs {
    queue: EventQueue<Registry>,
    state: Registry,
}

struct Registry {
    manager: Option<ZxdgOutputManagerV1>,
    outputs: BTreeMap<u32, Output>,
}

struct Output {
    wl: wl_output::WlOutput,
    xdg: Option<zxdg_output_v1::ZxdgOutputV1>,
    name: Option<String>,
    initialized: bool,
    physical: Bounds<DevicePixels>,
    rotated: bool,
    scale: f32,
    origin: Option<Point<Pixels>>,
    logical: Option<Size<Pixels>>,
}

impl Outputs {
    pub(super) fn connect() -> Result<(Self, bool)> {
        let conn = Connection::connect_to_env().context("cannot access the Wayland display")?;
        let (globals, mut queue) = registry_queue_init::<Registry>(&conn)
            .context("cannot inspect the Wayland compositor registry")?;
        let qh = queue.handle();
        let mut state = Registry {
            manager: globals.bind(&qh, 1..=3, ()).ok(),
            outputs: BTreeMap::new(),
        };
        let layer_shell = globals.contents().with_list(|list| {
            for global in list.iter().filter(|g| g.interface == "wl_output") {
                state.bind(globals.registry(), global.name, global.version, &qh);
            }
            list.iter().any(|g| g.interface == "zwlr_layer_shell_v1")
        });
        queue
            .roundtrip(&mut state)
            .context("cannot read Wayland outputs")?;
        Ok((Self { queue, state }, layer_shell))
    }

    pub(super) fn screens(&mut self, cx: &App) -> Result<Vec<Screen>> {
        // 初始化后只读取已经到达的热插拔和几何事件，避免周期性同步往返。
        if let Some(guard) = self.queue.prepare_read() {
            match guard.read() {
                Ok(_) => {}
                Err(WaylandError::Io(err)) if err.kind() == ErrorKind::WouldBlock => {}
                Err(err) => return Err(err.into()),
            }
        }
        if self.queue.dispatch_pending(&mut self.state)? != 0 {
            self.queue.flush()?;
        }
        let displays = cx.displays();
        let mut screens = Vec::with_capacity(displays.len());
        for output in self.state.outputs.values() {
            // 新绑定的 wl_output 和 xdg-output 可能分两批送达。
            if !output.initialized || (output.xdg.is_some() && output.logical.is_none()) {
                continue;
            }
            let name = output
                .name
                .as_deref()
                .context("Wayland output has no connector name")?;
            let display = if output.wl.version() >= wl_output::EVT_NAME_SINCE {
                let uuid = Uuid::new_v5(&Uuid::NAMESPACE_DNS, name.as_bytes());
                displays
                    .iter()
                    .find(|display| display.uuid().ok() == Some(uuid))
            } else {
                // 旧版 wl_output 只有 xdg-output 提供连接器，按 GPUI 自己的原始
                // bounds 匹配；不猜测镜像显示器，也不混用两个连接中的对象编号。
                let bounds = output.physical.to_pixels(output.scale);
                let mut matches = displays
                    .iter()
                    .filter(|d| d.uuid().is_err() && d.bounds() == bounds);
                let display = matches.next();
                ensure!(matches.next().is_none(), "ambiguous Wayland output: {name}");
                display
            };
            let Some(display) = display else {
                // 两个队列可能尚未同时收到新增或移除事件。
                continue;
            };
            let mut physical = output.physical.size;
            if output.rotated {
                std::mem::swap(&mut physical.width, &mut physical.height);
            }
            let logical = output
                .logical
                .unwrap_or_else(|| physical.to_pixels(output.scale));
            let origin = output
                .origin
                .unwrap_or_else(|| output.physical.origin.map(|axis| px(axis.0 as f32)));
            screens.push(Screen {
                id: name.to_owned(),
                name: name.to_owned(),
                display_id: display.id(),
                bounds: Bounds::new(origin, logical),
                primary: false,
                native_id: 0,
                scale: physical.width.0 as f32 / f32::from(logical.width),
            });
        }
        // Wayland 没有通用的“主屏”协议。优先桌面原点，否则按注册顺序选择。
        let primary = screens
            .iter()
            .position(|s| s.bounds.origin == Point::default())
            .unwrap_or(0);
        if let Some(screen) = screens.get_mut(primary) {
            screen.primary = true;
        }
        Ok(screens)
    }
}

impl Registry {
    fn bind(
        &mut self,
        registry: &wl_registry::WlRegistry,
        name: u32,
        version: u32,
        qh: &QueueHandle<Self>,
    ) {
        let wl = registry.bind(name, version.min(4), qh, name);
        let xdg = self
            .manager
            .as_ref()
            .map(|manager| manager.get_xdg_output(&wl, qh, name));
        self.outputs.insert(
            name,
            Output {
                wl,
                xdg,
                name: None,
                initialized: false,
                physical: Bounds::default(),
                rotated: false,
                scale: 1.,
                origin: None,
                logical: None,
            },
        );
    }
}

wayland_client::delegate_noop!(Registry: ignore ZxdgOutputManagerV1);

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Registry {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } if interface == "wl_output" => {
                state.bind(registry, name, version, qh);
            }
            wl_registry::Event::GlobalRemove { name } => {
                if let Some(output) = state.outputs.remove(&name) {
                    if let Some(xdg) = output.xdg {
                        xdg.destroy();
                    }
                    if output.wl.version() >= wl_output::REQ_RELEASE_SINCE {
                        output.wl.release();
                    }
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_output::WlOutput, u32> for Registry {
    fn event(
        state: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        global: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(output) = state.outputs.get_mut(global) else {
            return;
        };
        match event {
            wl_output::Event::Done => output.initialized = true,
            wl_output::Event::Name { name } => output.name = Some(name),
            wl_output::Event::Scale { factor } => output.scale = factor as f32,
            wl_output::Event::Geometry {
                x, y, transform, ..
            } => {
                output.physical.origin = point(DevicePixels(x), DevicePixels(y));
                // wl_output 的奇数变换为 90°/270°，包括镜像后的旋转。
                output.rotated = u32::from(transform) & 1 != 0;
            }
            wl_output::Event::Mode {
                flags: WEnum::Value(flags),
                width,
                height,
                ..
            } if flags.contains(wl_output::Mode::Current) => {
                output.physical.size = size(DevicePixels(width), DevicePixels(height));
            }
            _ => {}
        }
    }
}

impl Dispatch<zxdg_output_v1::ZxdgOutputV1, u32> for Registry {
    fn event(
        state: &mut Self,
        _: &zxdg_output_v1::ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        global: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(output) = state.outputs.get_mut(global) else {
            return;
        };
        match event {
            zxdg_output_v1::Event::Name { name } if output.name.is_none() => {
                output.name = Some(name)
            }
            zxdg_output_v1::Event::LogicalPosition { x, y } => {
                output.origin = Some(point(px(x as f32), px(y as f32)));
            }
            zxdg_output_v1::Event::LogicalSize { width, height } => {
                output.logical = Some(size(px(width as f32), px(height as f32)));
            }
            _ => {}
        }
    }
}
