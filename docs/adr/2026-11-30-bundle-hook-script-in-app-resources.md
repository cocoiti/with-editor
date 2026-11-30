---
status: accepted
domain: mcp
summary: Claude Code のフックのスクリプトは、Tauri の bundle.resources でアプリのバンドルの Contents/Resources/scripts/claude-code/pre-tool-use.sh にリポジトリと同じ中身で同梱し、利用者の設定例はその /Applications のパスを指す（リポジトリを取ってくる・起動のときにデータのフォルダや ~/.local/bin に書き出す・Homebrew で別に入れる・アプリの実行ファイルにフックの口を持たせるは却下）
related: [docs/spec/mcp.md, docs/manual/ja/claude-code-hook.md, src-tauri/tauri.conf.json, scripts/claude-code/pre-tool-use.sh, crates/with-editor-core/tests/acceptance/mcp.rs]
---

# フックのスクリプトはアプリのバンドルの Resources に同梱し、設定例はそのパスを指す

## 背景
- 0.1 版からアプリを Homebrew cask・GitHub Releases で配る。それまでフックの設定例は、リポジトリを手元に置いた人だけが使える `/path/to/with-editor/scripts/claude-code/pre-tool-use.sh` を指していた
- 利用者が `.claude/settings.json` に書いたパスは外との境界になり、後から変えると全員の設定が壊れる（止めない側に倒れるので、壊れたことに気づきにくい）
- スクリプトの判定は本体がする（[フックの ADR](2026-11-29-claude-code-pre-tool-use-hook.md)）ので、スクリプトはアプリの版と一緒に変わればよい

## 決定
- `src-tauri/tauri.conf.json` の `bundle.resources` で `../scripts/claude-code/pre-tool-use.sh` を `scripts/claude-code/pre-tool-use.sh` に写す。バンドルの中の場所は `Contents/Resources/scripts/claude-code/pre-tool-use.sh` で、実行できる権限はリポジトリのファイルのものを引き継ぐ
- 利用者向けの設定例（マニュアルの `docs/manual/ja/claude-code-hook.md`）は `/Applications/with-editor.app/Contents/Resources/scripts/claude-code/pre-tool-use.sh` を指す。ほかの場所に置いたときは読み替える
- 正本はリポジトリのスクリプト 1 つ。同梱は写すだけで、中身を変えない
- バンドルの中身の確かめ（MCP-096）は、ビルドしたバンドルのパスを `WITH_EDITOR_APP_BUNDLE` で渡したときだけ行う。CI（Linux）は Tauri のクレートをビルドしない（[CI の ADR](2026-11-28-ci-excludes-tauri-crate.md)）ので、CI では設定とマニュアルのフックのページだけを確かめる

## 却下した案
- リポジトリを取ってきてそのパスを使う: アプリだけを入れた人が使えない。アプリとスクリプトの版がずれる
- 起動のときにアプリのデータのフォルダや `~/.local/bin` に書き出す: アプリを消してもファイルが残り、版を上げたときの書き換え・権限の扱いが要る。アプリのバンドルは署名の対象で、中身が版と一緒に替わる方が簡単
- Homebrew で別の formula として入れる: GitHub Releases から入れた人には届かず、配る物が 2 つになる
- アプリの実行ファイルにフックの口（`with-editor --hook` など）を持たせる: フックのたびに Tauri のアプリを起動することになり重い。POSIX sh と curl だけのスクリプトの方が速く、アプリが落ちていても止めない側にすぐ倒れる

## 影響
- MCP-096。`docs/spec/mcp.md` の「フックのスクリプト」、マニュアルの `docs/manual/ja/claude-code-hook.md`
- アプリの名前（`productName`）やバンドルの中の場所を変えると、利用者の設定が壊れる。変えるときは古いパスにも置くか、CHANGELOG とマニュアルで知らせる
