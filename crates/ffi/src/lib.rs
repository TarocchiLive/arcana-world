//! 仅在这里解引用调用方指针。Go 持有会话，停止所有调用后才释放。

use arcana_engine::{Client, Event, Host, Outcome, queues};
use std::{ffi::c_char, panic::catch_unwind, slice, str, sync::Mutex};

pub struct ArcanaHost {
    host: Host,
    client: Mutex<Option<Client>>,
}

#[repr(C)]
pub struct ArcanaCommand {
    id: u64,
    name: *const c_char,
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
pub extern "C" fn arcana_run(session: &ArcanaHost) -> i32 {
    let Some(client) = session
        .client
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
    else {
        return 1;
    };
    let result = catch_unwind(|| arcana_gui::run(client));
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
pub extern "C" fn arcana_next(session: &ArcanaHost, out: &mut ArcanaCommand) -> bool {
    let Some(command) = session.host.next_command() else {
        return false;
    };
    *out = ArcanaCommand {
        id: command.id,
        name: command.action.name().as_ptr(),
    };
    true
}

/// # Safety
/// 非空指针必须指向本次调用期间可读的 len 个字节，不保留 Go 内存。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn arcana_reply(
    session: &ArcanaHost,
    id: u64,
    version: *const c_char,
    len: usize,
) -> bool {
    let result = if version.is_null() {
        Outcome::Unavailable
    } else {
        // SAFETY: 调用方保证缓冲区在本次调用期间有效。
        let bytes = unsafe { slice::from_raw_parts(version.cast::<u8>(), len) };
        let Ok(value) = str::from_utf8(bytes) else {
            return false;
        };
        Outcome::Version(value.to_owned())
    };
    session.host.reply(Event { id, result })
}

#[unsafe(no_mangle)]
pub extern "C" fn arcana_close(session: &ArcanaHost) {
    session.host.close();
}

#[unsafe(no_mangle)]
pub extern "C" fn arcana_destroy(session: Box<ArcanaHost>) {
    drop(session);
}
