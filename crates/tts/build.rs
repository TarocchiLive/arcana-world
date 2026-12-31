use sha2::{Digest, Sha256};
use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo::rerun-if-changed=graphs.lock.json");
    let lock: serde_json::Value = serde_json::from_str(include_str!("graphs.lock.json")).unwrap();
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for (name, expected) in lock["sha256"].as_object().unwrap() {
        let path = format!("graphs/{name}");
        println!("cargo::rerun-if-changed={path}");
        let code = fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{path}: {e}; run `make tts-graphs` first"));
        assert_eq!(
            format!("{:x}", Sha256::digest(code.as_bytes())),
            expected.as_str().unwrap(),
            "{path}: SHA256 mismatch; run `make tts-graphs`"
        );
        fs::write(out.join(name), graph(name, &code)).unwrap();
    }
}

// 宿主选择模型目录。去掉生成器中指向转换机路径的 Default 和两种重复加载入口。
fn graph(name: &str, code: &str) -> String {
    let (head, loaders) = code
        .split_once("impl Default for Model {")
        .expect("model default");
    let (_, body) = loaders
        .rsplit_once("impl Model {")
        .expect("model implementation");
    let mut result = String::with_capacity(code.len());
    result.push_str("// @generated 由 burn-onnx 0.22.0 从 ");
    result.push_str(name.trim_end_matches(".rs"));
    result.push_str(" 的规范化计算图生成。\n");
    for line in head.lines().skip(1) {
        if !matches!(
            line,
            "use burn::tensor::Bytes;"
                | "use burn_store::BurnpackStore;"
                | "use burn_store::ModuleSnapshot;"
        ) {
            result.push_str(line);
            result.push('\n');
        }
    }
    result.push_str("impl Model {");
    result.push_str(body);
    result
}
