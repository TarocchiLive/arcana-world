use std::{env, io};

/// 只使用与当前程序一起分发的数据；显式设置优先。
///
/// # Safety
/// 必须在创建任何其他线程前调用，避免并发读写环境变量。
pub unsafe fn configure() -> io::Result<()> {
    let mut root = env::current_exe()?;
    root.pop();
    if env::var_os("XKB_CONFIG_ROOT").is_none() {
        let xkb = root.join("share/X11/xkb");
        if xkb.try_exists()? && xkb.is_dir() {
            unsafe { env::set_var("XKB_CONFIG_ROOT", xkb) };
        }
    }
    if env::var_os("FONTCONFIG_FILE").is_none() && env::var_os("FONTCONFIG_PATH").is_none() {
        let fonts = root.join("etc/fonts");
        let config = fonts.join("fonts.conf");
        if config.try_exists()? && config.is_file() {
            unsafe {
                env::set_var("FONTCONFIG_FILE", config);
                env::set_var("FONTCONFIG_PATH", fonts);
            }
        }
    }
    Ok(())
}
