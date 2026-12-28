pub(crate) mod panel;
pub(crate) mod unlock;

use crate::{platform::Platform, render::avatar::Images};
use gpui_kit::gpui::PlatformTextSystem;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};
use unlock::Unlock;

#[derive(Clone)]
pub(crate) struct Resources {
    pub platform: Rc<RefCell<Platform>>,
    pub fonts: Arc<dyn PlatformTextSystem>,
    pub images: Rc<RefCell<Images>>,
    pub error: Rc<Cell<Option<anyhow::Error>>>,
    pub unlock: Rc<Cell<Unlock>>,
    pub released: async_channel::Sender<()>,
}
