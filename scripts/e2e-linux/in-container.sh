#!/bin/sh
# Docker のイメージ（リポジトリの Dockerfile）の中で流す。scripts/e2e-linux/run.sh から呼ぶ。
#
# /src（読み取りだけのリポジトリ）を /cache/src に写し、そこで画面をビルドして（Linux の node_modules）、
# Tauri のクレートを含めて確かめる。/cache は target/linux-e2e/ で、写したソース・target・node_modules・
# Cargo と npm の取り置きを次の回に使う。
set -eu

mode=$1
export CARGO_HOME=/cache/cargo-home
export npm_config_cache=/cache/npm
export CARGO_TERM_COLOR=${CARGO_TERM_COLOR:-always}
mkdir -p "$HOME" /cache/src

# 写すのはソースだけ（ホストの target・node_modules・dist は macOS のもの）。写した側の target・node_modules・dist は
# 除外にしているので --delete でも消えない。
rsync -a --delete \
  --exclude /.git --exclude /target --exclude /node_modules --exclude /dist \
  --exclude /src-tauri/target --exclude /src-tauri/gen/schemas \
  /src/ /cache/src/
cd /cache/src

echo "== 画面の依存を入れてビルドする（アプリに dist/ を埋め込む）"
if ! cmp -s package-lock.json node_modules/.package-lock.json 2>/dev/null; then
  npm ci --no-audit --no-fund
fi
npm run build

case "$mode" in
  check)
    echo "== Tauri のクレートを含めた lint（Linux）"
    cargo clippy --workspace --all-targets -- -D warnings
    cargo clippy -p with-editor --all-targets --features webdriver -- -D warnings
    echo "== Tauri のクレートの単体テスト（Linux）"
    cargo test -p with-editor --features webdriver
    ;;
  e2e)
    echo "== 開発用のビルドの E2E（xvfb の仮想の画面の中。src-tauri/tests/webdriver.rs）"
    cargo build -p with-editor --features webdriver,tauri/custom-protocol --tests
    # WebKitGTK はセッションの D-Bus を使うので dbus-run-session で立てる。仮想の画面には GPU がないので、
    # ソフトウェアの描画にする。ウィンドウマネージャ（openbox）を動かし、出たウィンドウを前面にしてキーを受けさせる
    # （xdotool の windowactivate も使う）。-noreset は、最初のクライアント（openbox より先に繋がることのある xmodmap）が
    # 切れたときに Xvfb が初期化してキーの配置（下の Meta_L を Mod3 に置く変更）を戻すのを止める。
    LIBGL_ALWAYS_SOFTWARE=1 WEBKIT_DISABLE_COMPOSITING_MODE=1 \
      dbus-run-session -- xvfb-run --auto-servernum --server-args="-screen 0 1920x1080x24 -noreset" \
      sh -c 'openbox >/dev/null 2>&1 &
        # メニューの Cmd（muda の META）を GTK の META_MASK だけにするため、Meta_L を Alt から外して Mod3 に置く
        # （既定のキーの配置では Meta_L は Alt と同じ Mod1 で、Ctrl+Cmd+I が Ctrl+Alt+I になる。tests/support/xdo.rs）。
        xmodmap -e "keycode 64 = Alt_L" -e "keycode 205 = Meta_L" -e "clear mod1" -e "add mod1 = Alt_L Alt_R" \
          -e "clear mod3" -e "add mod3 = Meta_L"
        exec cargo test -p with-editor --features webdriver,tauri/custom-protocol --test webdriver \
          -- --ignored --test-threads=1 --nocapture'
    ;;
  shell)
    # 手で確かめる（scripts/e2e-linux/run.sh shell）。
    exec bash
    ;;
esac
