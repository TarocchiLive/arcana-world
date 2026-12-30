#[path = "../icons/windows.rs"]
mod windows;

use std::{env, process::Command};

fn main() {
    windows::main();
    // 示例随 Go 模板、事件映射和快照协议一起更新，只将渲染结果嵌入独立程序。
    for path in [
        "build.rs",
        "preview.go",
        "../../go.mod",
        "../../go.sum",
        "../../internal/presentation",
        "../../internal/danmaku",
        "../../internal/bili/media",
        "../../internal/overlay",
        "../../internal/ipc",
    ] {
        println!("cargo::rerun-if-changed={path}");
    }
    let status = Command::new("go")
        .args(["run", "-buildvcs=false", "preview.go"])
        .arg(env::var_os("OUT_DIR").unwrap())
        .env_remove("GOOS")
        .env_remove("GOARCH")
        .env("CGO_ENABLED", "0")
        .status()
        .expect("Go is required to build overlay samples");
    assert!(
        status.success(),
        "overlay sample generation failed: {status}"
    );
}
