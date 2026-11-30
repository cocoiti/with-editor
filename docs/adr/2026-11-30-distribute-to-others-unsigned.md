---
status: accepted
domain: cross
summary: 0.1 から自分以外の人にも Homebrew の自前の tap と GitHub Releases で配り、署名・公証は今はしない（後で Developer ID に移れるよう署名の設定は環境変数で入れる）。同時編集の相手を 1 人の人間と同じマシンのエージェントに限り、エージェントが触れるのは開いている文書だけ、対象は macOS だけという決定は引き継ぐ
related: [docs/design/concept.md, docs/spec/README.md, docs/spec/app.md, docs/spec/mcp.md, docs/spec/sync.md, LICENSE, Cargo.toml, package.json, src-tauri/tauri.conf.json]
---

# 0.1 から署名なしで他の人にも配る（同時編集の相手の範囲は引き継ぐ）

## 背景
`2026-11-28-single-human-local-agents` は、同時編集の相手の範囲と一緒に「配布は持ち主のマシンだけ（署名・公証・自動更新なし）」を決めていた。2026-11-30 に人間が、0.1 から自分以外の人にも配ると決めた（Issue #152 の Q1・Q2・Q5）。配るにはライセンスと配る経路が要る。macOS では署名・公証のないアプリは、ダウンロードすると Gatekeeper が quarantine の属性を見て開かせない。Developer ID の署名と公証には Apple Developer Program の年会費が要り、使ってもらえるかはまだわからない。

## 決定
- 0.1 から自分以外の人にも配る。経路は Homebrew の自前の tap（cask）と GitHub Releases
- 署名・公証は今はしない。理由は費用と、まず使ってもらってから判断するため。cask の説明に quarantine を外す手順（`xattr -dr com.apple.quarantine`）を書く。自動更新も持たない
- 後で Developer ID の署名と公証に移れるよう、署名の設定はリポジトリに書かず、ビルドのときに環境変数で入れる形にする（Tauri の CLI が読む `APPLE_SIGNING_IDENTITY`・`APPLE_CERTIFICATE`・`APPLE_CERTIFICATE_PASSWORD`、公証の `APPLE_ID`・`APPLE_PASSWORD`・`APPLE_TEAM_ID` または `APPLE_API_KEY`・`APPLE_API_ISSUER`）。`src-tauri/tauri.conf.json` に `signingIdentity` を固定で書かない
- ライセンスは MIT（`LICENSE`、`package.json` と Cargo のワークスペースの `license`）
- 次は `2026-11-28-single-human-local-agents` から変えずに引き継ぐ: 同時編集の相手は 1 台のマシンの 1 人の人間と同じマシンの複数のエージェント（複数の人間・複数台は範囲外）。エージェントが読み書きできるのはアプリで開いている文書だけで、`open_document`・`create_document` は持たない。対象 OS は macOS だけで、Windows は後
- 人間の決定（2026-11-30。引き継いだ部分は 2026-11-28）

## 却下した案
- 今から Developer ID の署名と公証をする: 利用者は quarantine を外さずに開けるが、年会費がかかり、使われるかわからない段階では見合わない
- 持ち主のマシンだけで使い続ける: 人間が 0.1 から配ると決めた
- 署名の設定を `tauri.conf.json` に書く: 証明書の名前がリポジトリに残り、署名しないビルド・人ごとの証明書と両立しにくい。環境変数なら設定を変えずに署名ありのビルドへ移れる
- Mac App Store で配る: サンドボックスの制約（任意のファイル・フォルダの読み書き、127.0.0.1 の待ち受け）と審査が中心の機能と合わない

## 影響
- `APP-008`・`MCP-014`（`NOT_OPEN`）の根拠はこの ADR に移る。振る舞いと SPEC の受け入れ条件は変えない
- 配るリリースの手順（ビルド・tap の cask・Releases への上げ方）はこの決定に沿って別に作る
- 署名に移るときは環境変数を CI かリリースの手順に入れ、cask の quarantine の手順を外す。そのときこの ADR を置き換える
- 複数台へ広げるときの扱いは引き継ぐ（本体の同期の口を WebSocket で外に出し、認証・権限を決め直す。[ADR](2026-11-30-crdt-yjs-yrs.md)）
