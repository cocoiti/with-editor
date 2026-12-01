# Install

with-editor runs on Macs with Apple silicon (M1 or later). There is no version for Intel Macs.

with-editor isn’t signed or notarized by Apple. As is, macOS (Gatekeeper) blocks the downloaded app when you open it. After installing, and before opening it for the first time, run the following in Terminal to remove the quarantine attribute (the mark macOS puts on downloaded files). Removing it lets the app open without Gatekeeper blocking it (the same for both ways of installing).

```sh
xattr -dr com.apple.quarantine /Applications/with-editor.app
```

## Homebrew cask

If you use [Homebrew](https://brew.sh/), this is the easiest way.

```sh
brew tap cocoiti/with-editor https://github.com/cocoiti/with-editor
brew install --cask with-editor
xattr -dr com.apple.quarantine /Applications/with-editor.app
```

When the install finishes, the step to remove the quarantine attribute also appears in the `brew` output. To update to a new version, run `brew upgrade --cask with-editor`, and then run the `xattr` line again.

## GitHub Releases

1. On the [releases page](https://github.com/cocoiti/with-editor/releases), open the version you want and download `with-editor_{version}_aarch64.dmg`
2. Open the downloaded DMG and drag `with-editor.app` to the `Applications` folder next to it
3. Eject the DMG (the eject button in the Finder sidebar)
4. In Terminal, run `xattr -dr com.apple.quarantine /Applications/with-editor.app`
5. Open `/Applications/with-editor.app`. If the start window appears with the MCP connection info (URL and token), the app is installed

To check that the downloaded file isn’t corrupted, compare the value in `with-editor_{version}_aarch64.dmg.sha256` from the same release with the result of `shasum -a 256 with-editor_{version}_aarch64.dmg`.

To update to a new version, quit the app and reinstall it with the same steps (your settings and data are kept).

Either way, put the app at `/Applications/with-editor.app`. The example settings in [Claude Code hook](claude-code-hook.md) assume this location.

## Uninstall

1. Quit the app
2. Move `/Applications/with-editor.app` to the Trash
3. To also delete your settings and data, delete `~/Library/Application Support/local.with-editor.desktop/` (and `~/Library/Application Support/local.with-editor.app/` if you used an earlier version)
4. Remove the Claude Code registration and hook: run `claude mcp remove with-editor`, and delete the hook settings you wrote in `.claude/settings.json`

---

[Manual contents](README.md)
