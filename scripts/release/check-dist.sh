#!/bin/sh
# 配る物（ディスクイメージ）を確かめる（docs/spec/app.md の「配る物」「リリース」）。
#
#   scripts/release/check-dist.sh <ディスクイメージ>
#
# 1. APP-128: ディスクイメージの中身（with-editor.app・Applications の別名・版・フックのスクリプト）
# 2. MCP-096: ディスクイメージの中のアプリに同梱したフックのスクリプト（権限・中身・動くこと）
# 3. APP-127: ディスクイメージの中のアプリを起動して落ちないこと（ウィンドウを出す。GUI のセッションが要る）
#
# `npx tauri build --bundles app,dmg` のあとに、リポジトリのルートで流す（`make check-dist`、
# リリースのワークフロー `.github/workflows/release.yml`）。macOS だけ。
set -eu

if [ $# -ne 1 ]; then
  echo "使い方: $0 <ディスクイメージ>" >&2
  exit 2
fi
dmg=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
if [ ! -f "$dmg" ]; then
  echo "ディスクイメージがない: $dmg" >&2
  exit 1
fi

echo "== APP-128: ディスクイメージの中身"
WITH_EDITOR_DMG="$dmg" cargo test -p with-editor-core --test acceptance distribution::app_128

# 2 と 3 は、ディスクイメージを読み取りだけでつないで、その中のアプリで確かめる。
mount=$(mktemp -d)
cleanup() {
  hdiutil detach -force "$mount" >/dev/null 2>&1 || true
  rmdir "$mount" 2>/dev/null || true
}
trap cleanup EXIT
hdiutil attach -nobrowse -readonly -noautoopen -mountpoint "$mount" "$dmg" >/dev/null
app="$mount/with-editor.app"

echo "== MCP-096: 同梱したフックのスクリプト（${app}）"
WITH_EDITOR_APP_BUNDLE="$app" cargo test -p with-editor-core --test acceptance mcp_096

echo "== APP-127: 起動して落ちないこと（${app}）"
WITH_EDITOR_LAUNCH_APP="$app" cargo test -p with-editor --test launch -- --ignored --test-threads=1 --nocapture
