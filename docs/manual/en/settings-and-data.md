# Settings and data

## Data folder

The app’s data is in `~/Library/Application Support/local.with-editor.desktop/`.

| File | Contents |
|---|---|
| `settings.json` | Port, token, editor font, text size, and line wrapping. The token is stored in plain text, so don’t give this file to anyone |
| `session.json` | The windows and tabs open when you quit (to reopen them at the next launch). Document contents aren’t stored |
| `recent.json` | The list in File > Open Recent |
| `recovery/` | Copies of unsaved changes. Used to offer restoring them at the next launch after the app didn’t quit properly |

If you used an earlier version (app ID `local.with-editor.app`), the contents of `~/Library/Application Support/local.with-editor.app/` are copied into this folder at the first launch. The original folder isn’t deleted or changed.

## Logs

The app writes its log to standard error. When you open the app from the Finder or the Dock, the log isn’t kept, so to check it, launch the app from Terminal.

```sh
/Applications/with-editor.app/Contents/MacOS/with-editor
```

---

[Manual contents](README.md)
