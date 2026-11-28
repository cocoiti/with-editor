// リリースのビルドで Windows のコンソールを出さない（対象は macOS だけだが、テンプレートどおり置く）。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    with_editor_lib::run()
}
