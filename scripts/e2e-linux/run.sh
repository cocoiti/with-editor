#!/bin/sh
# Linux の開発用のビルドを Docker のイメージ（リポジトリの Dockerfile）の中で作り、確かめる
# （docs/spec/app.md の「開発用のビルドのテストの口」、docs/adr/2026-11-30-linux-e2e-docker-embedded-webdriver.md）。
#
#   scripts/e2e-linux/run.sh check   Tauri のクレートを含めて Linux でビルド・lint・単体テスト（make check-linux）
#   scripts/e2e-linux/run.sh e2e     xvfb の仮想の画面の中で本物のアプリを起動する E2E（make e2e-app-linux）
#   scripts/e2e-linux/run.sh shell   画面をビルドしたあとのコンテナで bash を開く（手で確かめる）
#
# リポジトリは読み取りだけでコンテナに渡し、ビルドの置き場（コンテナの中に写したソース・target・node_modules・
# Cargo と npm の取り置き）は target/linux-e2e/ に置く（2 回目から速い。消せば最初から作る）。CI のようにチェックアウトの
# たびに target/ が消えるところでは、WITH_EDITOR_LINUX_CACHE で別の置き場を渡す。
# DOCKER_HOST がなく docker に繋がらないときは、rootless の Docker のソケット（/run/user/<uid>/docker.sock）を使う
# （CI の Lima の VM の runner は systemd のサービスで動き、ログインのときの環境変数を持たない）。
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

if [ -z "${DOCKER_HOST:-}" ] && ! docker info >/dev/null 2>&1; then
  rootless="/run/user/$(id -u)/docker.sock"
  if [ -S "$rootless" ]; then
    export DOCKER_HOST="unix://$rootless"
  fi
fi
docker info >/dev/null

# イメージはソースを入れないので、Dockerfile だけを渡して作る（中身が変わらなければ取り置きを使う）。
docker build --quiet --tag "$image" - <"$root/Dockerfile" >/dev/null

mkdir -p "$cache"
# Linux の rootful の Docker では、コンテナの中をホストのユーザーで動かす（target/linux-e2e/ を root のものにしない）。
# rootless の Docker（CI の VM）と Docker Desktop（macOS）は、コンテナの root がホストのユーザーに当たるので付けない。
user=
if [ "$(uname -s)" = Linux ] && ! docker info --format '{{.SecurityOptions}}' | grep -q rootless; then
  user="--user $(id -u):$(id -g)"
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
