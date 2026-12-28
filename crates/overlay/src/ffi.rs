use crate::{Update, run};
use anyhow::anyhow;
use async_channel::{Receiver, Sender};
use std::{
    ffi::{CString, c_char},
    panic::catch_unwind,
    ptr, slice,
};

pub struct Overlay {
    tx: Sender<Update>,
    rx: Receiver<Update>,
}

unsafe extern "C" {
    fn arcana_overlay_ready(handle: usize);
    fn arcana_overlay_drop(handle: usize, id: u64, x: f64, y: f64);
}

#[unsafe(no_mangle)]
pub extern "C" fn arcana_overlay_create() -> Box<Overlay> {
    let (tx, rx) = async_channel::bounded(1);
    Box::new(Overlay { tx, rx })
}

#[unsafe(no_mangle)]
pub extern "C" fn arcana_overlay_destroy(_: Box<Overlay>) {}

#[unsafe(no_mangle)]
pub extern "C" fn arcana_overlay_stop(host: &Overlay) {
    host.tx.close();
}

/// # Safety
/// data 在调用期间包含 len 个可读字节；解码只借用本次调用的内存。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn arcana_overlay_update(host: &Overlay, data: *const u8, len: usize) {
    let cfg = serde_json::from_slice(unsafe { slice::from_raw_parts(data, len) });
    // 窗口系统繁忙时只保留最新完整快照，不能阻塞取消协程。
    let _ = host.tx.force_send(cfg.map_err(Into::into));
}

/// # Safety
/// 调用者持有 host 及 len 个有效输入字节，handle 是整个事件循环期间有效的 cgo 句柄。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn arcana_overlay_run(
    host: &Overlay,
    data: *const u8,
    len: usize,
    handle: usize,
    list: bool,
    failed: &mut bool,
) -> *mut c_char {
    let result = catch_unwind(|| {
        let cfg = serde_json::from_slice(unsafe { slice::from_raw_parts(data, len) })?;
        let ready = move || unsafe { arcana_overlay_ready(handle) };
        let moved = move |id, x: f32, y: f32| unsafe {
            arcana_overlay_drop(handle, id, x.into(), y.into())
        };
        run(cfg, host.rx.clone(), list, ready, moved)
    })
    .unwrap_or_else(|_| Err(anyhow!("GPUI initialization failed")));
    *failed = result.is_err();
    let value = match result {
        Ok(None) => return ptr::null_mut(),
        Ok(Some(data)) => data,
        Err(err) => format!("Elegant overlay: {err:#}").replace('\0', " "),
    };
    CString::new(value).unwrap().into_raw()
}

/// # Safety
/// value 是本模块返回的字符串，调用者仅释放一次。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn arcana_overlay_free(value: *mut c_char) {
    if !value.is_null() {
        drop(unsafe { CString::from_raw(value) });
    }
}
