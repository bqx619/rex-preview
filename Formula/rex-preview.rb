class RexPreview < Formula
  desc "Read-only floating file preview custom block for Rex"
  homepage "https://github.com/bqx619/rex-preview"
  url "https://github.com/bqx619/rex-preview.git", branch: "main"
  version "0.2.0"
  license "MIT"
  head "https://github.com/bqx619/rex-preview.git", branch: "main"

  depends_on "rust" => :build
  depends_on "bat"
  depends_on "git-delta"
  depends_on "glow"
  depends_on "jq"
  depends_on "xan"

  def install
    system "cargo", "install", *std_cargo_args
    (pkgshare/"lua").install Dir["lua/*.lua"]
  end

  def caveats
    <<~EOS
      Configure Rex Preview in Rex with one command:
        rex-preview setup

      Enable or disable specific file types (disabled types fall back to Rex default):
        rex-preview config list
        rex-preview config disable html csv
        rex-preview config enable html

      Remove Rex Preview from Rex configuration with one command:
        rex-preview uninstall

      Inspect Rex integration and detected CLI renderers:
        rex-preview doctor
    EOS
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/rex-preview --version")
    assert_match "glow", shell_output("#{bin}/rex-preview tools")
    assert_match "xan", shell_output("#{bin}/rex-preview tools")
    (testpath/"sample.md").write("# Hello Rex\n")
    out = shell_output("#{bin}/rex-preview render #{testpath}/sample.md 80")
    assert_match "Hello Rex", out
  end
end
