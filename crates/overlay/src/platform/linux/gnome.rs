use super::Screen;
use anyhow::{Context, Result, ensure};
use futures_lite::{Stream, future::block_on};
use gpui_kit::gpui::{DisplayId, Pixels, Point};
use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    rc::Rc,
    task::{Context as TaskContext, Poll, Waker},
    time::Duration,
};
use uuid::Uuid;
use zbus::{
    Proxy,
    connection::Builder,
    fdo::{DBusProxy, NameOwnerChangedStream},
};

const SERVICE: &str = "org.arcana.World.ElegantOverlay";
const PATH: &str = "/org/arcana/World/ElegantOverlay";

type Call = Pin<Box<dyn Future<Output = zbus::Result<()>>>>;
type Position = (i32, i32, bool);

pub(super) struct Session {
    shell: Proxy<'static>,
    changes: NameOwnerChangedStream,
    windows: HashMap<DisplayId, Placement>,
    removals: Vec<Call>,
}

struct Placement {
    token: Rc<str>,
    connector: Rc<str>,
    pending: Option<Call>,
    sent: Option<Position>,
    desired: Option<Position>,
}

impl Session {
    pub(super) fn begin() -> Result<Self> {
        block_on(async {
            let bus = Builder::session()?
                .method_timeout(Duration::from_secs(5))
                .build()
                .await
                .context("GNOME requires a connected session D-Bus")?;
            // 先订阅再查询，之后只向这个唯一所有者发消息，绝不把会话转交给新进程。
            let dbus = DBusProxy::new(&bus).await?;
            let changes = dbus
                .receive_name_owner_changed_with_args(&[(0, SERVICE)])
                .await?;
            let owner = dbus
                .get_name_owner(SERVICE.try_into()?)
                .await
                .context("enable the Arcana Elegant GNOME Shell extension (protocol 1)")?;
            let shell = Proxy::new_owned(bus, owner, PATH, SERVICE).await?;
            shell
                .call::<_, _, ()>("Begin", &(1u32,))
                .await
                .context("GNOME Begin failed")?;
            Ok(Self {
                shell,
                changes,
                windows: HashMap::new(),
                removals: Vec::new(),
            })
        })
    }

    pub(super) fn title(&mut self, screen: &Screen) -> String {
        // Shell 同时校验当前 D-Bus 调用进程和标题。重建时不能复用旧窗口的令牌。
        let token = Uuid::new_v4().to_string();
        let title = format!("Arcana Elegant {token}");
        self.windows.insert(
            screen.display_id,
            Placement {
                token: token.into(),
                connector: screen.id.as_str().into(),
                pending: None,
                sent: None,
                desired: None,
            },
        );
        title
    }

    pub(super) fn place(
        &mut self,
        screen: &Screen,
        origin: Point<Pixels>,
        locked: bool,
    ) -> Result<()> {
        let window = self
            .windows
            .get_mut(&screen.display_id)
            .context("missing GNOME window token")?;
        window.desired = Some((origin.x.to_i32(), origin.y.to_i32(), locked));
        window.advance(&self.shell)?;
        Ok(())
    }

    pub(super) fn remove(&mut self, screen: &Screen) -> Result<()> {
        // 已销毁窗口的 Place 即使被 Shell 拒绝，也不影响新令牌对应的窗口。
        if let Some(window) = self.windows.remove(&screen.display_id) {
            let shell = self.shell.clone();
            let token = window.token;
            let mut call: Call =
                Box::pin(async move { shell.call("Remove", &(token.as_ref(),)).await });
            if !complete(&mut call).context("GNOME Remove failed")? {
                self.removals.push(call);
            }
        }
        Ok(())
    }

    pub(super) fn ready(&mut self) -> Result<bool> {
        let mut cx = TaskContext::from_waker(Waker::noop());
        ensure!(
            Pin::new(&mut self.changes).poll_next(&mut cx).is_pending(),
            "GNOME window bridge: extension disabled or service owner changed"
        );
        let mut index = 0;
        while index < self.removals.len() {
            if complete(&mut self.removals[index]).context("GNOME Remove failed")? {
                drop(self.removals.swap_remove(index));
            } else {
                index += 1;
            }
        }
        let mut ready = self.removals.is_empty();
        for window in self.windows.values_mut() {
            ready &= window.advance(&self.shell)?;
        }
        Ok(ready)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // 先释放未完成调用持有的发送锁；End 会统一清理所有令牌。
        self.windows.clear();
        self.removals.clear();
        // 退出不等 Shell 应答；总线忙时断开连接也会触发扩展的所有者清理。
        let mut end = std::pin::pin!(self.shell.call_noreply("End", &()));
        let _ = end
            .as_mut()
            .poll(&mut TaskContext::from_waker(Waker::noop()));
    }
}

impl Placement {
    fn advance(&mut self, shell: &Proxy<'static>) -> Result<bool> {
        let Some((x, y, locked)) = self.desired else {
            return Ok(false);
        };
        // Shell 等待真实首帧，不能在 GPUI 线程阻塞等待。拖动时同一令牌只在
        // 上次 Place 完成后发送最新位置，不把中间坐标堆积到总线上。
        if let Some(call) = &mut self.pending {
            if !complete(call).context("GNOME Place failed")? {
                return Ok(false);
            }
            self.pending = None;
        }
        if self.sent != self.desired {
            let shell = shell.clone();
            let token = self.token.clone();
            let connector = self.connector.clone();
            let mut call: Call = Box::pin(async move {
                shell
                    .call("Place", &(token.as_ref(), connector.as_ref(), x, y, locked))
                    .await
            });
            self.sent = self.desired;
            if !complete(&mut call).context("GNOME Place failed")? {
                self.pending = Some(call);
            }
        }
        Ok(self.pending.is_none())
    }
}

// zbus 自己驱动套接字和超时；控制器在每次 ready 或拖动时推进请求。
fn complete(call: &mut Call) -> zbus::Result<bool> {
    match call
        .as_mut()
        .poll(&mut TaskContext::from_waker(Waker::noop()))
    {
        Poll::Pending => Ok(false),
        Poll::Ready(result) => result.map(|()| true),
    }
}
