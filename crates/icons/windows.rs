use std::{env, path::PathBuf, process::Command};

pub fn main() {
    println!("cargo::rerun-if-changed=../icons/windows.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    // GPUI 已提供应用清单，单独传入图标的 .res，由链接器合并资源表。
    println!("cargo::rerun-if-changed=../icons/arcana-world.rc");
    println!("cargo::rerun-if-changed=../icons/arcana-world.ico");
    let icon = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("arcana-world.res");
    let status = Command::new("windres")
        .current_dir("../icons")
        .args(["-O", "res", "-i", "arcana-world.rc", "-o"])
        .arg(&icon)
        .status()
        .expect("Windows icon resources require windres from llvm-mingw");
    assert!(status.success(), "windres failed: {status}");
    println!("cargo::rustc-link-arg-bins={}", icon.display());
}
