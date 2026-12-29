"""Renderer integration checks for CLI delegation (glow, delta, bat, jq), CSV table,
Git HEAD diff, .env fail-closed masking, and missing-tool error reporting.
"""
import json
import os
import shutil
import stat
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BIN = Path(os.environ.get("REX_PREVIEW_BIN", ROOT / "target/release/rex-preview"))


def render(path, width=80, mode="auto", reveal="masked", theme="dark", extra=None, expect_error=False, env=None):
    cmd = [str(BIN), "render", str(Path(path).resolve()), str(width), mode, reveal, theme]
    if extra:
        cmd.extend(extra)
    cp = subprocess.run(cmd, capture_output=True, text=True, timeout=10, env=env)
    d = json.loads(cp.stdout)
    if expect_error:
        assert cp.returncode != 0 and d.get("error"), f"expected error, got: {d}"
        return d
    assert cp.returncode == 0, f"render failed: {d} stderr={cp.stderr}"
    return d


def text(d):
    return "\n".join("".join(s["text"] for s in row) for row in d["rows"])


def colored(d):
    return any(
        (s.get("style") or {}).get("fg") or (s.get("style") or {}).get("bold")
        for row in d["rows"]
        for s in row
    )


def build_cli_env(shim_dir):
    """Ensure glow, delta, bat, and jq exist on PATH (using real binaries when installed,
    or faithful ANSI shims when absent in minimal dev/CI environments)."""
    shim_dir.mkdir(parents=True, exist_ok=True)
    needed = {
        "glow": (
            'for a in "$@"; do if [ "$a" = "--images=false" ]; then echo "Error: unknown flag: --images" >&2; exit 1; fi; done\n'
            'printf "\\033[1;36m" && cat && printf "\\033[0m"\n'
        ),
        "delta": 'printf "\\033[32m" && cat && printf "\\033[0m"\n',
        "bat": 'printf "\\033[33m" && cat && printf "\\033[0m"\n',
        "jq": 'printf "\\033[36m" && cat && printf "\\033[0m"\n',
    }
    used_shims = []
    for name, body in needed.items():
        if not shutil.which(name):
            p = shim_dir / name
            p.write_text("#!/bin/sh\n" + body)
            p.chmod(p.stat().st_mode | stat.S_IXUSR)
            used_shims.append(name)
    env = dict(os.environ)
    env["PATH"] = f"{shim_dir}:{os.environ.get('PATH', '')}"
    return env, used_shims


# 1. Verify `tools` subcommand JSON contract
tools_cp = subprocess.run([str(BIN), "tools"], capture_output=True, text=True, timeout=10)
assert tools_cp.returncode == 0, tools_cp.stderr
tools_list = json.loads(tools_cp.stdout)
assert {t["name"] for t in tools_list} == {"glow", "delta", "bat", "jq", "git"}

examples = ROOT / "examples"

with tempfile.TemporaryDirectory(prefix="rex-preview-test-") as tmp:
    root = Path(tmp)
    cli_env, shimmed = build_cli_env(root / "shims")

    # 2. Missing CLI tools must return an explicit, actionable install error (no silent fallback!)
    empty_env = {"PATH": str(root / "empty_path")}
    (root / "empty_path").mkdir()
    missing_md = render(examples / "report.md", expect_error=True, env=empty_env)
    assert "glow is not installed" in missing_md["error"] and "brew install glow" in missing_md["error"], missing_md
    missing_diff = render(examples / "change.diff", expect_error=True, env=empty_env)
    assert "delta is not installed" in missing_diff["error"] and "brew install git-delta" in missing_diff["error"], missing_diff
    missing_code = render(ROOT / "src/main.rs", expect_error=True, env=empty_env)
    assert "bat is not installed" in missing_code["error"] and "brew install bat" in missing_code["error"], missing_code
    missing_json = render(examples / "data.json", expect_error=True, env=empty_env)
    assert "jq is not installed" in missing_json["error"] and "brew install jq" in missing_json["error"], missing_json

    # 3. Markdown -> glow (auto) & bat (raw)
    md = render(examples / "report.md", env=cli_env)
    assert md["kind"] == "markdown" and md["renderer"] == "glow"
    assert "Rex Preview" in text(md) and colored(md)
    assert len(md["rows"]) == len(md["row_lines"])

    md_raw = render(examples / "report.md", mode="raw", env=cli_env)
    assert md_raw["kind"] == "markdown" and md_raw["renderer"] == "bat" and "# Rex Preview" in text(md_raw)

    # 4. Text & CJK wrapping + --no-wrap -> bat
    txt = render(examples / "note.txt", width=18, env=cli_env)
    assert txt["kind"] == "text" and txt["renderer"] == "bat" and "Rex Preview" in text(txt)
    txt_nowrap = render(examples / "note.txt", width=12, extra=["--no-wrap"], env=cli_env)
    assert len(txt_nowrap["rows"]) <= len(txt["rows"])

    # 5. JSON -> jq
    js = render(examples / "data.json", env=cli_env)
    assert js["kind"] == "json" and js["renderer"] == "jq" and "org.rexpreview.file" in text(js) and colored(js)

    # 6. CSV -> built-in Unicode table (works even with empty PATH!)
    csv_d = render(examples / "metrics.csv", width=90, env=empty_env)
    assert csv_d["kind"] == "csv" and csv_d["renderer"] == "table"
    assert "┌" in text(csv_d) and "Markdown" in text(csv_d) and "glow" in text(csv_d)

    # 7. HTML source preview -> bat with honest no-browser notice
    html_d = render(examples / "report.html", env=cli_env)
    assert html_d["kind"] == "html" and html_d["renderer"] == "bat" and "研究报告" in text(html_d)
    assert html_d.get("notice") and "no browser" in html_d["notice"].lower()

    # 8. .env masking, reveal, diff refusal -> Rust redactor + bat DotENV
    env_d = render(examples / ".env.example", env=cli_env)
    assert env_d["kind"] == "env" and env_d["renderer"] == "bat" and "API_TOKEN" in text(env_d)
    assert "synthetic-secret" not in json.dumps(env_d)
    assert "3000" not in json.dumps(env_d)

    env_rev = render(examples / ".env.example", reveal="reveal", env=cli_env)
    assert "synthetic-secret" in text(env_rev)

    env_diff = render(examples / ".env.example", mode="diff", expect_error=True, env=cli_env)
    assert "secret" not in json.dumps(env_diff).replace("secrets", "")

    # 9. Unified diff / patch -> delta
    patch = render(examples / "change.diff", env=cli_env)
    assert patch["kind"] == "diff" and patch["renderer"] == "delta"
    assert "旧版本" in text(patch) and "新版本" in text(patch) and colored(patch)

    # 10. Source code -> bat
    code = render(ROOT / "src/main.rs", env=cli_env)
    assert code["kind"] == "code" and code["renderer"] == "bat" and "fn main()" in text(code)

    # 11. Git HEAD-to-worktree diff (clean, modified, untracked, CJK+space, symlink .env, fail-closed, binary)
    repo = root / "gitrepo"
    repo.mkdir()

    def git(*args):
        return subprocess.check_output(["git", *args], cwd=repo, stderr=subprocess.DEVNULL)

    git("init", "-q")
    p = repo / "测试 file.txt"
    p.write_text("old\n")
    git("add", "--", p.name)
    git("-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-qm", "fixture")

    clean_diff = render(p, mode="diff", env=cli_env)
    assert clean_diff["kind"] == "diff" and clean_diff["renderer"] == "git"
    assert "No uncommitted changes" in text(clean_diff)

    p.write_text("new\n")
    mod_diff = render(p, mode="diff", env=cli_env)
    assert mod_diff["renderer"] == "delta" and "old" in text(mod_diff) and "new" in text(mod_diff)

    untracked = repo / "fresh.rs"
    untracked.write_text("fn hello() {}\n")
    untracked_diff = render(untracked, mode="diff", env=cli_env)
    assert untracked_diff["renderer"] == "delta" and "fn hello()" in text(untracked_diff)

    # Symlink resolving to .env must stay masked
    (repo / ".env").write_text("# comment\nSECRET=synthetic-value\n")
    (repo / "alias.txt").symlink_to(repo / ".env")
    cp = subprocess.run([str(BIN), "render", str(repo / "alias.txt"), "80"], capture_output=True, text=True, env=cli_env)
    assert cp.returncode == 0 and "synthetic-value" not in cp.stdout and "SECRET" in cp.stdout

    # Malformed .env must fail closed
    bad_env = repo / ".env.broken"
    bad_env.write_text("MALFORMED_SECRET_VALUE\n")
    bad_err = render(bad_env, expect_error=True, env=cli_env)
    assert "MALFORMED_SECRET_VALUE" not in json.dumps(bad_err)

    # Binary rejection
    p.write_bytes(b"abc\x00def")
    assert render(p, expect_error=True, env=cli_env).get("error")

    # Non-git directory diff -> friendly error
    nogit = root / "nogit"
    nogit.mkdir()
    ng = nogit / "plain.txt"
    ng.write_text("hello\n")
    err = render(ng, mode="diff", expect_error=True, env=cli_env)
    assert "Git" in err["error"]

mode_note = f"shimmed={shimmed}" if shimmed else "all real CLI tools"
print(f"PASS renderers ({mode_note}): glow + delta + bat + jq + CSV table + Git HEAD diff + .env fail-closed + missing-tool errors")
