class HotkeyHub < Formula
  desc "Control other PCs with global hotkeys and Lua scripts"
  homepage "https://github.com/akoidan/hotkey-hub"
  # the release workflow updates the version and the checksum
  url "https://github.com/akoidan/hotkey-hub/releases/download/v4.2.0/hotkey-hub.macos"
  sha256 "0000000000000000000000000000000000000000000000000000000000000000"
  license "MIT"

  depends_on :macos

  def install
    bin.install "hotkey-hub.macos" => "hotkey-hub"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/hotkey-hub --version")
  end
end
