class HotkeyHub < Formula
  desc "Control other PCs with global hotkeys and Lua scripts"
  homepage "https://github.com/akoidan/hotkey-hub"
  # the release workflow updates the version and the checksum
  url "https://github.com/akoidan/hotkey-hub/releases/download/v4.3.0/hotkey-hub.macos"
  sha256 "4062f59fba2a75c48c9eabd6b193d9ea5686ab0ef2ebbaccd0778ff40690bd4b"
  license "MIT"

  depends_on :macos

  def install
    bin.install "hotkey-hub.macos" => "hotkey-hub"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/hotkey-hub --version")
  end
end
