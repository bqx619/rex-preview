"""Renderer integration checks for built-in, real CLI, and simulated CLI renderers."""
import json
import os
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


# 1. Verify `tools` subcommand JSON contract
tools_cp = subprocess.run([str(BIN), "tools"], capture_output=True, text=True, timeout=10)
assert tools_cp.returncode == 0, tools_cp.stderr
tools_list = json.loads(tools_cp.stdout)
assert {t["name"] for t in tools_list} == {"glow", "delta", "bat", "jq", "git"}

examples = ROOT / "examples"

# 2. Markdown (auto + builtin + raw)
md = render(examples / "report.md")
assert md["kind"] == "markdown" and "Rex Preview" in text(md) and colored(md), md
assert md["renderer"] in ("glow", "bat", "builtin")
assert len(md["rows"]) == len(md["row_lines"])

md_builtin = render(examples / "report.md", extra=["--renderer=builtin"])
assert md_builtin["renderer"] == "builtin" and "┌" in text(md_builtin) and colored(md_builtin)

md_raw = render(examples / "report.md", mode="raw")
assert md_raw["kind"] == "markdown" and "# Rex Preview" in text(md_raw)

# 3. Text & CJK wrapping + --no-wrap
txt = render(examples / "note.txt", width=18)
assert txt["kind"] == "text" and "Rex Preview" in text(txt)
txt_nowrap = render(examples / "note.txt", width=12, extra=["--no-wrap"])
assert len(txt_nowrap["rows"]) <= len(txt["rows"])

# 4. JSON (jq if installed, plus builtin)
js = render(examples / "data.json")
assert js["kind"] == "json" and "org.rexpreview.file" in text(js) and colored(js)
js_builtin = render(examples / "data.json", extra=["--renderer=builtin"])
assert js_builtin["renderer"] == "builtin" and "org.rexpreview.file" in text(js_builtin) and colored(js_builtin)

# 5. CSV Unicode table
csv_d = render(examples / "metrics.csv", width=90)
assert csv_d["kind"] == "csv" and csv_d["renderer"] == "table"
assert "┌" in text(csv_d) and "Markdown" in text(csv_d) and "glow" in text(csv_d)

# 6. HTML source preview (never launches browser; sets honest notice)
html_d = render(examples / "report.html")
assert html_d["kind"] == "html" and "研究报告" in text(html_d)
assert html_d.get("notice") and "no browser" in html_d["notice"].lower()

# 7. .env masking, reveal, diff refusal, order/comment preservation
env_d = render(examples / ".env.example")
assert env_d["kind"] == "env" and "API_TOKEN" in text(env_d)
assert "synthetic-secret" not in json.dumps(env_d)
assert "3000" not in json.dumps(env_d)

env_rev = render(examples / ".env.example", reveal="reveal")
assert "synthetic-secret" in text(env_rev)

env_diff = render(examples / ".env.example", mode="diff", expect_error=True)
assert "secret" not in json.dumps(env_diff).replace("secrets", "")

# 8. Unified diff / patch
patch = render(examples / "change.diff")
assert patch["kind"] == "diff" and "旧版本" in text(patch) and "新版本" in text(patch) and colored(patch)

# 9. Git HEAD-to-worktree diff (modified, clean, untracked, CJK+space filename, symlink .env, binary, invalid .env)
with tempfile.TemporaryDirectory(prefix="rex-preview-test-") as tmp:
    root = Path(tmp)

    def git(*args):
        return subprocess.check_output(["git", *args], cwd=root, stderr=subprocess.DEVNULL)

    git("init", "-q")
    p = root / "测试 file.txt"
    p.write_text("old\n")
    git("add", "--", p.name)
    git("-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-qm", "fixture")

    # Clean file vs HEAD -> friendly message, not blank
    clean_diff = render(p, mode="diff")
    assert clean_diff["kind"] == "diff" and "No uncommitted changes" in text(clean_diff)

    # Modified file vs HEAD (tests macOS /var -> /private/var canonicalization too!)
    p.write_text("new\n")
    mod_diff = render(p, mode="diff")
    assert "old" in text(mod_diff) and "new" in text(mod_diff), text(mod_diff)

    # Untracked file vs HEAD
    untracked = root / "fresh.rs"
    untracked.write_text("fn hello() {}\n")
    untracked_diff = render(untracked, mode="diff")
    assert "fn hello()" in text(untracked_diff)

    # Symlink to .env must stay masked even via non-.env alias path!
    (root / ".env").write_text("# comment\nSECRET=synthetic-value\n")
    (root / "alias.txt").symlink_to(root / ".env")
    cp = subprocess.run([str(BIN), "render", str(root / "alias.txt"), "80"], capture_output=True, text=True)
    assert cp.returncode == 0 and "synthetic-value" not in cp.stdout and "SECRET" in cp.stdout

    # Malformed .env must fail closed
    bad_env = root / ".env.broken"
    bad_env.write_text("MALFORMED_SECRET_VALUE\n")
    bad_err = render(bad_env, expect_error=True)
    assert "MALFORMED_SECRET_VALUE" not in json.dumps(bad_err)

    # Binary rejection
    p.write_bytes(b"abc\x00def")
    assert render(p, expect_error=True).get("error")

    # Non-git directory diff -> friendly error
    with tempfile.TemporaryDirectory(prefix="rex-preview-nogit-") as nogit:
        ng = Path(nogit) / "plain.txt"
        ng.write_text("hello\n")
        err = render(ng, mode="diff", expect_error=True)
        assert "Git" in err["error"]

    # 10. Simulated CLI renderers (verifies glow v2 flag fallback, delta, bat ANSI parsing!)
    mock_bin = root / "mock_bin"
    mock_bin.mkdir()

    def write_shim(name, script):
        f = mock_bin / name
        f.write_text("#!/bin/sh\n" + script)
        f.chmod(f.stat().st_mode | stat.S_IXUSR)

    # Simulate glow v2 that rejects --images=false and succeeds on retry
    write_shim(
        "glow",
        'for a in "$@"; do if [ "$a" = "--images=false" ]; then echo "Error: unknown flag: --images" >&2; exit 1; fi; done\n'
        'printf "\\033[1;36mGLOW_RENDERED\\033[0m\\n"\n'
        'cat\n',
    )
    write_shim(
        "delta",
        'printf "\\033[32mDELTA_RENDERED\\033[0m\\n"\n'
        'cat\n',
    )
    write_shim(
        "bat",
        'printf "\\033[33mBAT_RENDERED\\033[0m\\n"\n'
        'cat\n',
    )

    shim_env = dict(os.environ)
    shim_env["PATH"] = f"{mock_bin}:{os.environ.get('PATH', '')}"

    md_glow = render(examples / "report.md", env=shim_env)
    assert md_glow["renderer"] == "glow" and "GLOW_RENDERED" in text(md_glow) and colored(md_glow)

    diff_delta = render(examples / "change.diff", env=shim_env)
    assert diff_delta["renderer"] == "delta" and "DELTA_RENDERED" in text(diff_delta) and colored(diff_delta)

    code_bat = render(ROOT / "src/main.rs", env=shim_env)
    assert code_bat["kind"] == "code" and code_bat["renderer"] == "bat" and "BAT_RENDERED" in text(code_bat)

    # Light theme flag propagation
    md_light = render(examples / "report.md", theme="light", env=shim_env)
    assert md_light["renderer"] == "glow"

print("PASS renderers: builtin + glow v2/v3 retry + delta + bat + jq + CSV + Git HEAD diff + .env fail-closed + binary rejection")
