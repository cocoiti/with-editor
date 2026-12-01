# Linux の開発用のビルドの E2E（make e2e-app-linux）のイメージ。docs/spec/app.md の「開発用のビルドのテストの口」、
# docs/adr/2026-11-30-linux-e2e-docker-embedded-webdriver.md。
#
# 中身は道具だけ（Rust・Node・WebKitGTK の開発用のライブラリ・仮想の画面 xvfb とウィンドウマネージャ openbox・
# キーを送る xdotool と xmodmap・待ち受けを見る lsof と iproute2・日本語のフォント）。ソースはイメージに入れず、scripts/e2e-linux/run.sh がリポジトリを
# /src に読み取りだけで渡し、コンテナの中の scripts/e2e-linux/in-container.sh がビルドとテストを流す。
# テストを流すユーザーはホストのユーザー（docker run --user）なので、道具はどのユーザーからも使えるように入れる。

FROM node:24-bookworm-slim AS node

FROM ubuntu:24.04

ENV DEBIAN_FRONTEND=noninteractive \
    LANG=C.UTF-8

# Tauri の Linux の依存（https://v2.tauri.app/start/prerequisites/#linux）と、E2E で使う道具。
# webkit2gtk-driver・tauri-driver は入れない（WebDriver の口はアプリに埋め込んだ tauri-plugin-webdriver）。
# ミラーの一時的な失敗や取りこぼしで落ちないよう、取得を再試行し、止まったままにならないよう待ちの時間を区切る（#205）。
RUN printf 'Acquire::Retries "5";\nAcquire::http::Timeout "30";\nAcquire::https::Timeout "30";\n' >/etc/apt/apt.conf.d/80-retries \
    && apt-get update \
    && apt-get install -y --no-install-recommends \
        build-essential \
        ca-certificates \
        curl \
        dbus \
        dbus-x11 \
        file \
        fonts-ipafont-gothic \
        git \
        iproute2 \
        libayatana-appindicator3-dev \
        libgl1-mesa-dri \
        librsvg2-dev \
        libssl-dev \
        libwebkit2gtk-4.1-dev \
        libxdo-dev \
        lsof \
        openbox \
        pkg-config \
        rsync \
        x11-xserver-utils \
        xauth \
        xdotool \
        xvfb \
    && rm -rf /var/lib/apt/lists/*

# Node（package.json の engines と CI の setup-node にそろえて 24）。
COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=node /usr/local/lib/node_modules /usr/local/lib/node_modules
RUN ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm \
    && ln -s ../lib/node_modules/npm/bin/npx-cli.js /usr/local/bin/npx \
    && node --version && npm --version

# Rust（rust-toolchain.toml の stable と rustfmt・clippy）。どのユーザーからも使えるように /usr/local に入れる。
ENV RUSTUP_HOME=/usr/local/rustup \
    PATH=/usr/local/cargo/bin:$PATH
RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
        | CARGO_HOME=/usr/local/cargo sh -s -- -y --no-modify-path --profile minimal \
            --default-toolchain stable --component rustfmt,clippy \
    && chmod -R a+rwX /usr/local/rustup /usr/local/cargo \
    && rustc --version

WORKDIR /cache/src
