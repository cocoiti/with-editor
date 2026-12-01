#!/bin/sh
# Linux の開発用のビルドを Docker のイメージ（リポジトリの Dockerfile）の中で作り、確かめる
# （docs/spec/app.md の「開発用のビルドのテストの口」、docs/adr/2026-11-30-linux-e2e-docker-embedded-webdriver.md）。
#
#   scripts/e2e-linux/run.sh check   Tauri のクレートを含めて Linux でビルド・lint・単体テスト（make check-linux）
#   scripts/e2e-linux/run.sh e2e     xvfb の仮想の画面の中で本物のアプリを起動する E2E（make e2e-app-linux）
#   scripts/e2e-linux/run.sh shell   画面をビルドしたあとのコンテナで bash を開く（手で確かめる）
#
# リポジトリは読み取りだけでコンテナに渡し、ビルドの置き場（コンテナの中に写したソース・target・node_modules・
# Cargo と npm の取り置き）は target/linux-e2e/ に置く（2 回目から速い。消せば最初から作る）。別の置き場を使うときは
# WITH_EDITOR_LINUX_CACHE で渡す。CI（.github/workflows/ci.yml の linux-app）は、このうち Cargo と npm の取り置きだけを
# Actions のキャッシュに置く。
set -eu

mode=${1:-}
case "$mode" in
  check | e2e | shell) ;;
  *)
    echo "使い方: $0 <check|e2e|shell>" >&2
    exit 2
    ;;
esac

root=$(cd "$(dirname "$0")/../.." && pwd)
image=${WITH_EDITOR_LINUX_IMAGE:-with-editor-linux-e2e}
cache=${WITH_EDITOR_LINUX_CACHE:-$root/target/linux-e2e}

docker info >/dev/null

# イメージはソースを入れないので、Dockerfile だけを渡して作る（中身が変わらなければ取り置きを使う）。
# 出力は取っておき、失敗のときだけ見せる（--quiet だと apt のエラーが CI のログに残らず、原因が読めない。#205）。
build_log=$(mktemp)
trap 'rm -f "$build_log"' EXIT
if ! docker build --progress=plain --tag "$image" - <"$root/Dockerfile" >"$build_log" 2>&1; then
  cat "$build_log" >&2
  echo "docker build が失敗した（上のログを見る）" >&2
  exit 1
fi

# 写したソースの置き場（/cache/src）もホストで先に作る。Dockerfile の WORKDIR が /cache/src なので、ないまま起動すると
# Docker が root の持ち物として作り、--user で動くコンテナの中から書けなくなる（新しい runner の最初の回）。
mkdir -p "$cache/src"
# Linux の rootful の Docker では、コンテナの中をホストのユーザーで動かす（target/linux-e2e/ を root のものにしない）。
# rootless の Docker と Docker Desktop（macOS）は、コンテナの root がホストのユーザーに当たるので付けない。
# そのユーザーはイメージの /etc/passwd にないので、イメージのものに足した写しを渡す（dbus-run-session などは
# 自分のユーザーを引けないと起動しない）。
user=
if [ "$(uname -s)" = Linux ] && ! docker info --format '{{.SecurityOptions}}' | grep -q rootless; then
  uid=$(id -u)
  gid=$(id -g)
  docker run --rm "$image" cat /etc/passwd >"$cache/passwd"
  docker run --rm "$image" cat /etc/group >"$cache/group"
  grep -q "^[^:]*:[^:]*:$uid:" "$cache/passwd" ||
    echo "with-editor:x:$uid:$gid::/cache/home:/bin/sh" >>"$cache/passwd"
  grep -q "^[^:]*:[^:]*:$gid:" "$cache/group" || echo "with-editor:x:$gid:" >>"$cache/group"
  user="--user $uid:$gid --volume $cache/passwd:/etc/passwd:ro --volume $cache/group:/etc/group:ro"
fi

tty=
if [ -t 0 ] && [ -t 1 ]; then
  tty=-it
fi

# WebKitGTK は共有メモリを使うので、既定（64MB）より大きくする。
# shellcheck disable=SC2086
exec docker run --rm --init $tty $user \
  --shm-size=1g \
  --env CI="${CI:-}" \
  --env HOME=/cache/home \
  --volume "$root:/src:ro" \
  --volume "$cache:/cache" \
  "$image" \
  sh /src/scripts/e2e-linux/in-container.sh "$mode"
