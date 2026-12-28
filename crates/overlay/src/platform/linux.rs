mod gnome;
mod outputs;
mod x11;

use super::Screen;
use crate::platform::policy::WindowPolicy;
use anyhow::{Result, bail, ensure};
use gpui_kit::gpui::{
    App, Bounds, DisplayId, Pixels, Point, Window, WindowBounds, WindowDecorations, WindowKind,
    WindowOptions,
    layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions},
    px,
};
use std::{cell::Cell, collections::HashMap, env, rc::Rc};

pub(crate) struct Platform(Backend);

enum Backend {
    Wayland {
        outputs: outputs::Outputs,
        role: Role,
    },
    X11(Box<x11::Platform>),
}

enum Role {
    List,
    Layer(HashMap<DisplayId, Surface>),
    Gnome(Box<gnome::Session>),
}

struct Surface {
    locked: bool,
    configured: Rc<Cell<bool>>,
}

impl Platform {
    pub fn new(cx: &mut App, list_only: bool) -> Result<Self> {
        match cx.compositor_name() {
            "Wayland" => {
                let (outputs, layer_shell) = outputs::Outputs::connect()?;
                let gnome = env::var("XDG_CURRENT_DESKTOP").is_ok_and(|s| {
                    s.split(':')
                        .any(|desktop| desktop.eq_ignore_ascii_case("GNOME"))
                });
                ensure!(
                    layer_shell || gnome,
                    "this Wayland compositor lacks layer-shell; ordinary-window fallback is disabled. GNOME requires the Arcana Elegant Shell extension."
                );
                // 枚举不占用 GNOME 的独占会话，已运行的浮层不会被设置页打断。
                let role = if list_only {
                    Role::List
                } else if layer_shell {
                    Role::Layer(HashMap::new())
                } else {
                    Role::Gnome(Box::new(gnome::Session::begin()?))
                };
                Ok(Self(Backend::Wayland { outputs, role }))
            }
            "X11" => {
                ensure!(
                    env::var_os("WAYLAND_DISPLAY").is_none_or(|s| s.is_empty())
                        && !env::var("XDG_SESSION_TYPE")
                            .is_ok_and(|s| s.eq_ignore_ascii_case("wayland")),
                    "a native Wayland connection is required; XWayland fallback is disabled"
                );
                Ok(Self(Backend::X11(Box::new(x11::Platform::new(
                    cx, list_only,
                )?))))
            }
            _ => bail!("a Wayland or X11 desktop is required"),
        }
    }

    pub fn screens(&mut self, cx: &App) -> Result<Vec<Screen>> {
        match &mut self.0 {
            Backend::X11(x11) => x11.screens(cx),
            Backend::Wayland { outputs, .. } => outputs.screens(cx),
        }
    }

    pub fn options(&mut self, screen: &Screen, policy: WindowPolicy) -> Result<WindowOptions> {
        let mut options = policy.options(screen);
        let role = match &mut self.0 {
            Backend::X11(x11) => return x11.options(policy, options),
            Backend::Wayland { role, .. } => role,
        };
        options.window_decorations = Some(WindowDecorations::Client);
        match role {
            Role::List => bail!("cannot open a window while listing displays"),
            Role::Gnome(session) => {
                options.titlebar.get_or_insert_default().title = Some(session.title(screen).into());
            }
            Role::Layer(surfaces) => {
                // 由 GPUI 在首次提交前一次性分配图层角色并绑定 wl_output。
                // 锁定时只分配面板大小的缓冲区。解锁期间原生边距不可变，
                // 改在输出内移动绘制和输入区域，保留同一表面上的指针抓取。
                let locked = policy.locked();
                let offset = if locked {
                    policy.frame.origin - screen.bounds.origin
                } else {
                    options.window_bounds = Some(WindowBounds::Windowed(screen.bounds));
                    Point::default()
                };
                options.kind = WindowKind::LayerShell(LayerShellOptions {
                    namespace: "arcana-world-overlay".into(),
                    layer: Layer::Overlay,
                    anchor: Anchor::TOP | Anchor::LEFT,
                    exclusive_zone: Some(px(-1.)),
                    exclusive_edge: None,
                    margin: Some((offset.y, px(0.), px(0.), offset.x)),
                    keyboard_interactivity: KeyboardInteractivity::None,
                });
                surfaces.insert(
                    screen.display_id,
                    Surface {
                        locked,
                        configured: Rc::new(Cell::new(false)),
                    },
                );
            }
        }
        Ok(options)
    }

    pub fn drag_pointer(&self, screen: &Screen, position: Point<Pixels>) -> Result<Point<Pixels>> {
        match &self.0 {
            Backend::X11(x11) => x11.drag_pointer(screen),
            Backend::Wayland { .. } => Ok(position),
        }
    }

    pub fn content_origin(&self, screen: &Screen, frame: Bounds<Pixels>) -> Point<Pixels> {
        if let Backend::Wayland {
            role: Role::Layer(surfaces),
            ..
        } = &self.0
            && !surfaces[&screen.display_id].locked
        {
            return frame.origin - screen.bounds.origin;
        }
        Point::default()
    }

    pub fn apply(
        &mut self,
        window: &mut Window,
        screen: &Screen,
        policy: WindowPolicy,
    ) -> Result<()> {
        let role = match &mut self.0 {
            Backend::X11(x11) => return x11.apply(window, screen, policy),
            Backend::Wayland { role, .. } => role,
        };
        let locked = policy.locked();
        let frame = policy.frame;
        match role {
            Role::List => bail!("cannot place a window while listing displays"),
            Role::Gnome(session) => {
                window.set_input_region(if locked { Some(&[]) } else { None });
                session.place(screen, frame.origin, locked)?;
            }
            Role::Layer(surfaces) => {
                let surface = &surfaces[&screen.display_id];
                if !surface.configured.get() {
                    let configured = surface.configured.clone();
                    window.on_next_frame(move |_, _| configured.set(true));
                }
                // 空 wl_region 实现跨进程穿透；解锁时也仅拦截面板内的指针。
                if locked {
                    window.set_input_region(Some(&[]));
                } else {
                    let origin = frame.origin - screen.bounds.origin;
                    window.set_input_region(Some(&[Bounds::new(origin, frame.size)]));
                }
            }
        }
        Ok(())
    }

    pub fn remove(&mut self, screen: &Screen) -> Result<()> {
        match &mut self.0 {
            Backend::X11(x11) => x11.remove(screen),
            Backend::Wayland { role, .. } => {
                match role {
                    Role::Layer(surfaces) => {
                        surfaces.remove(&screen.display_id);
                    }
                    Role::Gnome(session) => session.remove(screen)?,
                    Role::List => {}
                }
                Ok(())
            }
        }
    }

    pub fn taskbar(&mut self, _cx: &mut App, visible: bool) -> Result<()> {
        // Wayland 的窗口角色和 Shell 会话不随任务栏偏好改变。
        if let Backend::X11(x11) = &mut self.0 {
            x11.taskbar(visible)?;
        }
        Ok(())
    }

    pub fn ready(&mut self) -> Result<bool> {
        match &mut self.0 {
            Backend::X11(x11) => x11.ready(),
            Backend::Wayland { role, .. } => match role {
                Role::Layer(surfaces) => Ok(surfaces.values().all(|s| s.configured.get())),
                Role::Gnome(session) => session.ready(),
                Role::List => Ok(true),
            },
        }
    }
}
