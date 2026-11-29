#!/bin/sh
# Claude Code の PreToolUse のフック（docs/spec/mcp.md の「Claude Code のフック」）。
#
# 標準入力（フックの入力の JSON）をそのまま with-editor の本体に問い合わせ、HTTP 200 の応答の本文を
# 標準出力に書く。止めるかどうかと理由の文は本体が決める。アプリが起動していない・つながらない・
# 設定ファイルが読めないときは何も書かずに終了コード 0（止めない）。終了コード 2 は使わない。
#
# 使うのは POSIX sh と macOS に標準で入っている cat・curl・sed だけ。トークンはコマンドの引数に置かず（ps でほかのプロセスから
# 見えないように）、curl の --config に fd 3 のヒアドキュメントで渡す。トークンは出力にも書かない。
#
# 問い合わせずに終わるときも、標準入力を最後まで読み捨ててから終了コード 0 で終わる。読まずに終わると、
# フックの入力を書いている側（Claude Code）の書き込みが閉じた管（EPIPE）に当たることがあるため。
# 問い合わせたあとは curl が --data-binary @- で標準入力を読み終えている。

# 設定ファイルの場所は、WITH_EDITOR_SETTINGS があればそれ。なければアプリのデータのフォルダ
# （local.with-editor.desktop）の settings.json で、それがないときは以前のデータのフォルダ
# （local.with-editor.app）の settings.json（引き継げなかった起動の間、アプリはそちらを使う。docs/spec/app.md）。
if [ -n "${WITH_EDITOR_SETTINGS-}" ]; then
	settings=$WITH_EDITOR_SETTINGS
else
	settings="$HOME/Library/Application Support/local.with-editor.desktop/settings.json"
	legacy="$HOME/Library/Application Support/local.with-editor.app/settings.json"
	[ -f "$settings" ] || [ ! -f "$legacy" ] || settings=$legacy
fi

# 標準入力を読み捨てて、止めずに終わる。
pass() {
	cat >/dev/null 2>&1
	exit 0
}

[ -f "$settings" ] && [ -r "$settings" ] || pass
command -v curl >/dev/null 2>&1 || pass

# 改行を空白にして 1 行にしてから取り出す（キーと値の間の空白・改行の有無に依らない）。
flat=$(sed -n 'H;${x;s/\n/ /g;p;}' "$settings" 2>/dev/null) || pass
port=$(printf '%s\n' "$flat" | sed -n 's/.*"port"[[:space:]]*:[[:space:]]*\([0-9][0-9]*\).*/\1/p')
token=$(printf '%s\n' "$flat" | sed -n 's/.*"token"[[:space:]]*:[[:space:]]*"\([0-9A-Fa-f]\{64\}\)".*/\1/p')
unset flat
[ -n "$port" ] && [ -n "$token" ] || pass

# 応答の本文の後ろに状態のコード（3 桁）を付けて受け取る。
ask() {
	curl -q --silent --noproxy '*' \
		--connect-timeout 1 --max-time 2 \
		--config /dev/fd/3 \
		--request POST \
		--header 'Content-Type: application/json' \
		--data-binary @- \
		--write-out '%{http_code}' \
		"http://127.0.0.1:$port/hooks/claude-code/pre-tool-use" 3<<CONFIG 2>/dev/null
header = "Authorization: Bearer $token"
CONFIG
}

response=$(ask) || pass
unset token
body=${response%???}
code=${response#"$body"}
[ "$code" = 200 ] || exit 0
printf '%s' "$body"
exit 0
