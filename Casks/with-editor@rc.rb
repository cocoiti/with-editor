cask "with-editor@rc" do
  version "0.1.0-rc.3"
  sha256 "306c88cc4fa66cb8e9d30f5b73e49d9afdd3d4874e4d1ff193e4d436fcadf04e"

  url "https://github.com/cocoiti/with-editor/releases/download/v#{version}/with-editor_0.1.0_aarch64.dmg"
  name "with-editor"
  desc "Markdown and text editor that AI agents can edit at the same time over MCP"
  homepage "https://github.com/cocoiti/with-editor"

  conflicts_with cask: "with-editor"
  depends_on arch: :arm64
  depends_on macos: :big_sur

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
