class RexPreview < Formula
  desc "Read-only floating file preview custom block for Rex"
  homepage "https://github.com/bqx619/rex-preview"
  url "https://github.com/bqx619/rex-preview.git", branch: "main"
  version "0.2.0"
  license "MIT"
  head "https://github.com/bqx619/rex-preview.git", branch: "main"

  depends_on "rust" => :build

  def install
    system "cargo", "install", *std_cargo_args
    (pkgshare/"lua").install Dir["lua/*.lua"]
  end

  def caveats
    <<~EOS
      Configure Rex Preview in Rex with one command:
        rex-preview setup

      Remove Rex Preview from Rex configuration with one command:
        rex-preview uninstall

      Inspect Rex integration and detected CLI renderers:
        rex-preview doctor

      Built-in renderers work out of the box. For richer formatting, optionally install:
        brew install glow git-delta bat jq
    EOS
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/rex-preview --version")
    assert_match "glow", shell_output("#{bin}/rex-preview tools")
    (testpath/"sample.md").write("# Hello Rex\n")
    out = shell_output("#{bin}/rex-preview render #{testpath}/sample.md 80")
    assert_match "Hello Rex", out
  end
end
