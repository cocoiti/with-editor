# Install

with-editor runs on Macs with Apple silicon (M1 or later) that run macOS 11 (Big Sur) or later. There is no version for Intel Macs. macOS 11 is the minimum version set in the app (`minimumSystemVersion`); we have tested on macOS 15 and 26.

with-editor isn’t signed or notarized by Apple. As is, macOS (Gatekeeper) blocks the downloaded app when you open it. After installing, and before opening it for the first time, run the following in Terminal to remove the quarantine attribute (the mark macOS puts on downloaded files). Removing it lets the app open without Gatekeeper blocking it (the same for both ways of installing).

```sh
xattr -dr com.apple.quarantine /Applications/with-editor.app
```

## Homebrew cask

If you use [Homebrew](https://brew.sh/), this is the easiest way.

```sh
brew tap cocoiti/with-editor https://github.com/cocoiti/with-editor
brew trust --cask cocoiti/with-editor/with-editor
brew install --cask with-editor
xattr -dr com.apple.quarantine /Applications/with-editor.app
```

Before Homebrew loads a cask from a tap that isn’t its own, recent versions check that you trust the tap; without `brew trust`, `brew install` stops with `Refusing to load cask ... from untrusted tap`. The line above trusts only this one cask. To trust every cask in the tap, run `brew trust cocoiti/with-editor` instead. If your Homebrew has no `brew trust` command (an older version), skip that line. We checked this with Homebrew 7.0.18.

When the install finishes, the step to remove the quarantine attribute also appears in the `brew` output. To update to a new version, run `brew upgrade --cask with-editor`, and then run the `xattr` line again.

Installing with the cask also puts the `wedt` command for opening files from Terminal ([Introduction](introduction.md)) on your PATH (Homebrew’s `bin`). To check, run `wedt --version` in a new Terminal window.

### Try a release candidate

Release candidates (tags such as `v0.1.0-rc.1`) are published as pre-releases and installed with a separate cask, `with-editor@rc`. The default `with-editor` cask stays on the latest stable version. Both casks install the same app and `wedt`, so only one can be installed at a time.

```sh
brew uninstall --cask with-editor   # only if the stable version is installed
brew trust --cask cocoiti/with-editor/with-editor@rc   # skip if you ran `brew trust cocoiti/with-editor`
brew install --cask with-editor@rc
xattr -dr com.apple.quarantine /Applications/with-editor.app
```

To go back to the stable version:

```sh
brew uninstall --cask with-editor@rc
brew install --cask with-editor
xattr -dr com.apple.quarantine /Applications/with-editor.app
```

## GitHub Releases

1. On the [releases page](https://github.com/cocoiti/with-editor/releases), open the version you want and download `with-editor_{version}_aarch64.dmg`
2. Open the downloaded DMG and drag `with-editor.app` to the `Applications` folder next to it
3. Eject the DMG (the eject button in the Finder sidebar)
4. In Terminal, run `xattr -dr com.apple.quarantine /Applications/with-editor.app`
5. Open `/Applications/with-editor.app`. If the start window appears with the MCP connection info (URL and token), the app is installed

To check that the downloaded file isn’t corrupted, compare the value in `with-editor_{version}_aarch64.dmg.sha256` from the same release with the result of `shasum -a 256 with-editor_{version}_aarch64.dmg`.

To update to a new version, quit the app and reinstall it with the same steps (your settings and data are kept).

### Put `wedt` on your PATH

If you installed from the DMG, the `wedt` command for opening files from Terminal ([Introduction](introduction.md)) isn’t on your PATH. To use it, create a symbolic link to the `wedt` bundled in the app in a folder on your PATH (`<folder on PATH>` is a folder listed by `echo $PATH`, such as `/usr/local/bin` or `~/.local/bin`).

```sh
ln -s /Applications/with-editor.app/Contents/Resources/bin/wedt <folder on PATH>/wedt
```

To check, run `wedt --version` in a new Terminal window. Because it’s a link, you don’t need to recreate it when you update the app. The app has no menu item that installs the command.

Either way, put the app at `/Applications/with-editor.app`. The example settings in [Claude Code hook](claude-code-hook.md) assume this location.

## Uninstall

1. Quit the app
2. Move `/Applications/with-editor.app` to the Trash
3. To also delete your settings and data, delete `~/Library/Application Support/local.with-editor.desktop/` (and `~/Library/Application Support/local.with-editor.app/` if you used an earlier version)
4. If you installed from the DMG and created the `wedt` symbolic link, delete the link (with the Homebrew cask, `brew uninstall --cask with-editor`, or `brew uninstall --cask with-editor@rc` for a release candidate, removes it)
5. Remove the Claude Code registration and hook: run `claude mcp remove with-editor`, and delete the hook settings you wrote in `.claude/settings.json`

---

[Manual contents](README.md)
