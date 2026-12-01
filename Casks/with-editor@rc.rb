cask "with-editor@rc" do
  version "0.1.0-rc.2"
  sha256 "d5da9f6d2998460343c017465ddc203fe33460012bd6d81042f03edf2ef7c2af"

  url "https://github.com/cocoiti/with-editor/releases/download/v#{version}/with-editor_0.1.0_aarch64.dmg"
  name "with-editor"
  desc "Markdown and text editor that AI agents can edit at the same time over MCP"
  homepage "https://github.com/cocoiti/with-editor"

  conflicts_with cask: "with-editor"
  depends_on arch: :arm64
  depends_on macos: ">= :big_sur"

  app "with-editor.app"
  binary "#{appdir}/with-editor.app/Contents/Resources/bin/wedt"

  zap trash: [
    "~/Library/Application Support/local.with-editor.app",
    "~/Library/Application Support/local.with-editor.desktop",
  ]

  caveats <<~EOS
    with-editor is not signed or notarized by Apple. Before you open it for the first time, remove the quarantine attribute:
      xattr -dr com.apple.quarantine /Applications/with-editor.app
  EOS
end
