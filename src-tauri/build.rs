//! Tauri のビルドの準備。デバッグのビルド（開発用のビルド）のときだけ、`tauri.dev.conf.json`（アプリの ID と名前）を
//! `tauri.conf.json` に重ねる（`docs/spec/app.md` の「開発用のビルドと配るビルドの分け方」、
//! `docs/adr/2026-12-01-dev-build-separate-identifier.md`）。
//!
//! 重ねるのは Tauri の CLI の `--config` と同じ環境変数 `TAURI_CONFIG`（JSON の merge patch）で、`tauri_build` と
//! `tauri::generate_context!`（このクレートのコンパイルの `rustc-env`）の両方に渡す。`npx tauri dev` だけでなく
//! `cargo build`・`cargo test`（`make e2e-app`）でも同じに効く。リリースのビルド（`npx tauri build`）は何も重ねない。

use std::{env, fs};

const DEV_CONFIG: &str = "tauri.dev.conf.json";

fn main() {
    println!("cargo:rerun-if-changed={DEV_CONFIG}");
    if env::var_os("CARGO_CFG_DEBUG_ASSERTIONS").is_some() {
        let dev: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(DEV_CONFIG).expect("tauri.dev.conf.json を読めない"),
        )
        .expect("tauri.dev.conf.json が JSON でない");
        // CLI の `--config` で渡された値があれば、その上に重ねる。
        let mut config = env::var("TAURI_CONFIG")
            .ok()
            .and_then(|value| serde_json::from_str(&value).ok())
            .unwrap_or_else(|| serde_json::json!({}));
        merge(&mut config, dev);
        let config = config.to_string();
        // SAFETY: ビルドスクリプトはここまで 1 つのスレッドで動き、ほかに環境変数を読むスレッドはない。
        unsafe { env::set_var("TAURI_CONFIG", &config) };
        println!("cargo:rustc-env=TAURI_CONFIG={config}");
    }
    tauri_build::build()
}

/// JSON の merge patch（RFC 7396）を `target` に当てる。
fn merge(target: &mut serde_json::Value, patch: serde_json::Value) {
    match patch {
        serde_json::Value::Object(patch) => {
            if !target.is_object() {
                *target = serde_json::json!({});
            }
            let target = target.as_object_mut().expect("オブジェクトにした");
            for (key, value) in patch {
                if value.is_null() {
                    target.remove(&key);
                } else {
                    merge(target.entry(key).or_insert(serde_json::Value::Null), value);
                }
            }
        }
        patch => *target = patch,
    }
}
