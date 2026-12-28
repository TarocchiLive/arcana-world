//! 仅在这里解引用调用方指针。Go 持有会话，停止所有调用后才释放。

use arcana_bridge::{Client, Host, MAX_FRAME, queues};
use std::{panic::catch_unwind, ptr, slice, sync::Mutex};

pub struct ArcanaHost {
    host: Host,
    client: Mutex<Option<Client>>,
}

#[repr(C)]
pub struct ArcanaFrame {
    data: *const u8,
    len: usize,
}

#[unsafe(no_mangle)]
pub extern "C" fn arcana_create() -> Box<ArcanaHost> {
    let (host, client) = queues();
    Box::new(ArcanaHost {
        host,
        client: Mutex::new(Some(client)),
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn arcana_run(session: &ArcanaHost, english: bool) -> i32 {
    let Some(client) = session
        .client
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
    else {
        return 1;
    };
    let result = catch_unwind(|| arcana_gui::run(client, english));
    session.host.close();
    match result {
        Ok(Ok(())) => 0,
        Ok(Err(error)) => {
            eprintln!("Arcana World: {error}");
            1
        }
        Err(_) => 1,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn arcana_next(session: &ArcanaHost, out: &mut ArcanaFrame) -> bool {
    let Some(request) = session.host.next_command() else {
        return false;
    };
    let len = request.len();
    *out = ArcanaFrame {
        data: Box::into_raw(request.into_boxed_slice()).cast(),
        len,
    };
    true
}

/// # Safety
/// 仅接受 arcana_next 返回且尚未释放的完整帧。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn arcana_release(frame: ArcanaFrame) {
    let data = ptr::slice_from_raw_parts_mut(frame.data.cast_mut(), frame.len);
    // SAFETY: 调用方原样交回上面移交的 Box<[u8]>。
    drop(unsafe { Box::from_raw(data) });
}

/// # Safety
/// data 指向至少 len 个可读字节，在本次调用结束前有效。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn arcana_reply(session: &ArcanaHost, data: *const u8, len: usize) -> bool {
    if data.is_null() || len == 0 || len > MAX_FRAME {
        return false;
    }
    // SAFETY: 只在同步解码期间借用 Go 提供的内存。
    session
        .host
        .reply(unsafe { slice::from_raw_parts(data, len) })
}

#[unsafe(no_mangle)]
pub extern "C" fn arcana_close(session: &ArcanaHost) {
    session.host.close();
}

#[unsafe(no_mangle)]
pub extern "C" fn arcana_destroy(session: Box<ArcanaHost>) {
    drop(session);
}
