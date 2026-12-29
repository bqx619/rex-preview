"""End-to-end verification against an isolated real Rex Server 1.1.0-preview.4 instance.

Tests real plugin loading, rex config check, rex block types, floating layer
creation/reuse/raising, live frame rendering via rex capture, real keyboard
dispatch via rex send-key, .env highlighting, Git diff, :line jump,
plugin reload survival, and automatic plugin-level terminal.url_clicked attachment.
"""
import json
import os
import shutil
import stat
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BIN = Path(os.environ.get("REX_PREVIEW_BIN", ROOT / "target/release/rex-preview"))


def run_cmd(args, check=True, timeout=15):
    cp = subprocess.run(args, capture_output=True, text=True, timeout=timeout)
    if check and cp.returncode != 0:
        raise AssertionError(f"Command failed ({cp.returncode}): {args}\nSTDOUT:\n{cp.stdout}\nSTDERR:\n{cp.stderr}")
    return cp


def main():
    if not shutil.which("rex"):
        raise SystemExit("Missing 'rex' binary on PATH")
    if not BIN.exists():
        raise SystemExit(f"Missing release binary: {BIN} (run cargo build --release first)")

    with tempfile.TemporaryDirectory(prefix="rex-preview-e2e-") as tmp_str:
        tmp = Path(tmp_str)
        cfg_dir = tmp / "cfg"
        mod_dir = cfg_dir / "rex_preview"
        (mod_dir / "bin").mkdir(parents=True)
        for lua_file in (ROOT / "lua").glob("*.lua"):
            shutil.copy2(lua_file, mod_dir / lua_file.name)
        shutil.copy2(BIN, mod_dir / "bin" / "rex-preview")

        init_lua = cfg_dir / "init.lua"
        init_lua.write_text(
            '-- rex-preview:start\n'
            'require("rex_preview").setup({\n'
            f'  binary = "{(mod_dir / "bin" / "rex-preview").as_posix()}",\n'
            '})\n'
            '-- rex-preview:end\n'
        )

        # 0. Verify `rex-preview setup`, `doctor`, and `uninstall` CLI end-to-end!
        cli_cfg_dir = tmp / "cli_cfg"
        cli_init = cli_cfg_dir / "init.lua"
        cli_cfg_dir.mkdir()
        cli_init.write_text('-- user config\nrex.bind("cmd+d", "pane.split", { direction = "right" })\n')
        run_cmd([
            str(BIN), "setup",
            "--config", str(cli_init),
            "--lua-dir", str(ROOT / "lua"),
            "--no-reload",
        ])
        assert (cli_cfg_dir / "rex_preview" / "block.lua").is_file()
        assert (cli_cfg_dir / "rex_preview" / "router.lua").is_file()
        assert 'require("rex_preview").setup(' in cli_init.read_text()
        assert 'pane.split' in cli_init.read_text()
        # Idempotent re-setup must not duplicate registration
        run_cmd([
            str(BIN), "setup",
            "--config", str(cli_init),
            "--lua-dir", str(ROOT / "lua"),
            "--theme", "light", "--screen-key", "cmd+alt+y", "--key", "cmd+shift+o",
            "--no-reload",
        ])
        assert cli_init.read_text().count('require("rex_preview")') == 1
        assert 'theme = "light"' in cli_init.read_text()
        # Verify `rex-preview config disable / list / enable / reset`
        run_cmd([str(BIN), "config", "disable", "html", "csv", ".rs", "--config", str(cli_init), "--no-reload"])
        cfg_json = json.loads(run_cmd([str(BIN), "config", "list", "--json", "--config", str(cli_init)]).stdout)
        assert cfg_json["screen_key"] == "cmd+alt+y" and cfg_json["key"] == "cmd+shift+o"
        assert cfg_json["disabled"] == ["csv", "html", "rs"], cfg_json
        cat_map = {c["name"]: c["enabled"] for c in cfg_json["categories"]}
        assert cat_map["html"] is False and cat_map["csv"] is False and cat_map["markdown"] is True
        run_cmd([str(BIN), "config", "enable", "html", "prisma", "--config", str(cli_init), "--no-reload"])
        cfg_json2 = json.loads(run_cmd([str(BIN), "config", "list", "--json", "--config", str(cli_init)]).stdout)
        assert "html" not in cfg_json2["disabled"] and "prisma" in cfg_json2["extra_extensions"], cfg_json2
        run_cmd([str(BIN), "config", "reset", "--config", str(cli_init), "--no-reload"])
        cfg_json3 = json.loads(run_cmd([str(BIN), "config", "list", "--json", "--config", str(cli_init)]).stdout)
        assert cfg_json3["disabled"] == [] and cfg_json3["extra_extensions"] == []
        run_cmd([str(BIN), "setup", "--no-screen-key", "--config", str(cli_init),
                 "--lua-dir", str(ROOT / "lua"), "--no-reload"])
        disabled_key = json.loads(run_cmd([str(BIN), "config", "list", "--json", "--config", str(cli_init)]).stdout)
        assert disabled_key["screen_key"] is None and disabled_key["key"] == "cmd+shift+o"
        assert disabled_key["theme"] == "light"
        doc_out = run_cmd([str(BIN), "doctor", "--config", str(cli_init)]).stdout
        assert "Registered:   yes" in doc_out and "complete" in doc_out, doc_out
        # One-command uninstall preserves user config and removes rex_preview cleanly
        run_cmd([str(BIN), "uninstall", "--config", str(cli_init), "--no-reload"])
        assert not (cli_cfg_dir / "rex_preview").exists()
        assert 'require("rex_preview")' not in cli_init.read_text()
        assert 'pane.split' in cli_init.read_text()
        # Idempotent second uninstall succeeds cleanly
        run_cmd([str(BIN), "uninstall", "--config", str(cli_init), "--no-reload"])
        print("OK 0/16: rex-preview setup, config (disable/enable/list/reset), doctor, and uninstall CLI verified")

        # 1. Verify `rex config check` with ZERO errors and ZERO warnings!
        check_cp = run_cmd(["rex", "config", "check", "--json", str(init_lua)])
        check_data = json.loads(check_cp.stdout)
        diags = check_data.get("diagnostics") or check_data.get("errors") or []
        warnings = check_data.get("warnings") or []
        assert not diags, f"Unexpected config diagnostics: {check_data}"
        assert not warnings, f"Unexpected config warnings: {check_data}"
        print("OK 1/16: rex config check passed with 0 errors and 0 warnings")

        # 2. Launch isolated Rex server
        sock = tmp / "server.sock"
        state_dir = tmp / "state"
        state_dir.mkdir()
        log_path = tmp / "server.log"
        endpoint = f"unix://{sock}"

        def rex(*args, parse_json=False, check=True):
            cp = run_cmd(["rex", "-S", endpoint, *args], check=check)
            return json.loads(cp.stdout) if parse_json else cp.stdout

        # Prepare CLI renderer shims ONLY for tools not installed on the test host
        # so the isolated Rex server exercises real glow/delta/bat/jq delegation.
        shim_dir = tmp / "shims"
        shim_dir.mkdir()
        shim_scripts = {
            "glow": (
                'for a in "$@"; do if [ "$a" = "--images=false" ]; then echo "Error: unknown flag: --images" >&2; exit 1; fi; done\n'
                'printf "\\033[1;36m" && cat && printf "\\033[0m"\n'
            ),
            "delta": 'printf "\\033[32m" && cat && printf "\\033[0m"\n',
            "bat": 'printf "\\033[33m" && cat && printf "\\033[0m"\n',
            "jq": 'printf "\\033[36m" && cat && printf "\\033[0m"\n',
            "xan": 'printf "\\033[1;34mXAN_TABLE\\033[0m\\n" && cat\n',
        }
        for name, body in shim_scripts.items():
            if not shutil.which(name):
                sf = shim_dir / name
                sf.write_text("#!/bin/sh\n" + body)
                sf.chmod(sf.stat().st_mode | stat.S_IXUSR)
        srv_env = dict(os.environ)
        srv_env["PATH"] = f"{shim_dir}:{os.environ.get('PATH', '')}"

        log_file = open(log_path, "w")
        server = subprocess.Popen(
            [
                "rex", "server", "run",
                "--listen", endpoint,
                "--state-dir", str(state_dir),
                "--restore=false",
                "--config", str(init_lua),
                "--log-level", "debug",
            ],
            stdout=log_file,
            stderr=subprocess.STDOUT,
            env=srv_env,
        )
        try:
            for _ in range(50):
                if sock.exists():
                    break
                time.sleep(0.1)
            assert sock.exists(), f"Isolated Rex server did not start:\n{log_path.read_text()}"

            # Wait for rex_preview plugin to finish registering
            creator = None
            for _ in range(40):
                types = rex("block", "types", "--json", parse_json=True)
                for c in types["creators"]:
                    if c["name"] == "org.rexpreview":
                        creator = c
                        break
                if creator:
                    break
                time.sleep(0.1)
            assert creator is not None, f"org.rexpreview creator not registered:\n{log_path.read_text()}"
            flavor = creator["flavors"][0]
            assert flavor["flavor"] == "org.rexpreview.file"
            assert "path" in flavor["options_schema"]["properties"]
            key_map = {k["key"]: k["action"] for k in creator["api"]["keys"]}
            for expected_key, expected_action in [
                ("j", "scroll_down"),
                ("pgdown", "page_down"),
                ("d", "toggle_diff"),
                ("m", "toggle_raw"),
                ("/", "search"),
                ("#", "toggle_line_numbers"),
                ("?", "toggle_help"),
                ("esc", "dismiss"),
                ("q", "close"),
            ]:
                assert key_map.get(expected_key) == expected_action, f"Missing key {expected_key}->{expected_action} in {key_map}"
            print("OK 2/16: org.rexpreview.file registered with options_schema & all rebindable keys")

            # Verify automatic plugin-level event attachment (no watch.lua required!)
            time.sleep(0.2)
            srv_log = log_path.read_text()
            assert "netapi_method=session.attach_all" in srv_log and "plugin=rex_preview" in srv_log, srv_log
            print("OK 3/16: rex_preview plugin auto-attached to server events (session.attach_all)")

            # 3. Create a live session with a terminal block
            sess = rex("new", "e2e", "--json", parse_json=True)
            sid = sess["session_id"]
            blocks = rex("block", "ls", "-s", sid, "--json", parse_json=True)["blocks"]
            term_id = blocks[0]["block_id"]
            # Confirm real server sets host_id on local blocks (regression test for old host_id bug!)
            assert blocks[0].get("host_id"), f"Expected host_id on local block: {blocks[0]}"

            # 4. Open Markdown report via `rex do rex_preview_open` -> floating layer!
            report_md = str((ROOT / "examples/report.md").resolve())
            open_res = rex(
                "do", "-s", sid, "-b", term_id, "rex_preview_open", f"path={report_md}", "--json",
                parse_json=True,
            )
            preview_id = open_res["block_id"]
            assert open_res["reused"] is False and preview_id
            view = rex("session", "inspect", sid, "--json", parse_json=True)
            floating_layers = [l for l in view["windows"][0]["layers"] if l["kind"] == "floating"]
            assert len(floating_layers) == 1, f"Expected 1 floating layer: {view}"
            print("OK 4/16: rex_preview_open opened floating layer (local host_id accepted!)")

            def wait_capture(bid, pred, desc, timeout=2.5):
                deadline = time.time() + timeout
                last = ""
                while time.time() < deadline:
                    last = rex("capture", "-s", sid, "-b", bid)
                    if pred(last):
                        return last
                    time.sleep(0.08)
                raise AssertionError(f"Timed out waiting for {desc}. Last capture:\n{last}")

            # 5. Resize and capture real rendered frame
            rex("block", "call", "-s", sid, "-b", preview_id, "resize", '{"columns":92,"rows":24}')
            screen = wait_capture(
                preview_id,
                lambda s: "report.md" in s and "markdown" in s and "Rex Preview" in s and "fn main()" in s,
                "initial Markdown render",
            )
            assert "Scroll" in screen and "Close" in screen, f"Footer missing:\n{screen}"
            st = rex("block", "call", "-s", sid, "-b", preview_id, "status", parse_json=True)
            assert st["kind"] == "markdown" and st["renderer"] == "glow" and st["rows"] > 5
            print(f"OK 5/16: real capture verified Markdown UI (renderer={st['renderer']}, rows={st['rows']})")

            # 6. Test interactive keyboard actions: raw mode `m`, line numbers `#`, help `?`, search, Esc dismiss
            rex("send-key", "-s", sid, "-b", preview_id, "m")
            raw_screen = wait_capture(preview_id, lambda s: "# Rex Preview" in s and "raw" in s, "raw mode")
            rex("send-key", "-s", sid, "-b", preview_id, "m")
            wait_capture(preview_id, lambda s: "raw" not in s.splitlines()[0], "back to rendered mode")

            rex("send-key", "-s", sid, "-b", preview_id, "shift+3")
            wait_capture(preview_id, lambda s: "1 │" in s, "line numbers")

            rex("send-key", "-s", sid, "-b", preview_id, "shift+/")
            wait_capture(preview_id, lambda s: "Keyboard Shortcuts" in s, "help overlay")
            # Esc dismisses help WITHOUT closing block
            rex("send-key", "-s", sid, "-b", preview_id, "esc")
            wait_capture(preview_id, lambda s: "Keyboard Shortcuts" not in s and "report.md" in s, "help dismissed")

            # Search & clear with Esc
            s_out = rex("block", "call", "-s", sid, "-b", preview_id, "search", '{"query":"Rex"}', parse_json=True)
            assert s_out["matches"] >= 1
            wait_capture(preview_id, lambda s: "Find: Rex" in s, "search banner")
            rex("send-key", "-s", sid, "-b", preview_id, "esc")
            wait_capture(preview_id, lambda s: "Find: Rex" not in s, "search cleared")
            print("OK 6/16: real key dispatch verified (m raw, # line numbers, ? help, / search, Esc layered dismiss)")

            # 7. Reuse existing floating block when opening CSV (via xan) & code:line
            csv_path = str((ROOT / "examples/metrics.csv").resolve())
            reuse_res = rex(
                "do", "-s", sid, "-b", term_id, "rex_preview_open", f"path={csv_path}", "--json",
                parse_json=True,
            )
            assert reuse_res["reused"] is True and reuse_res["block_id"] == preview_id
            view2 = rex("session", "inspect", sid, "--json", parse_json=True)
            assert len([l for l in view2["windows"][0]["layers"] if l["kind"] == "floating"]) == 1
            wait_capture(preview_id, lambda s: "metrics.csv" in s and "xan" in s and "Markdown" in s, "CSV xan view")

            # Jump to line 40 of src/main.rs via `:40` syntax
            main_rs = str((ROOT / "src/main.rs").resolve()) + ":40"
            jump_res = rex(
                "do", "-s", sid, "-b", term_id, "rex_preview_open", f"path={main_rs}", "--json",
                parse_json=True,
            )
            assert jump_res["reused"] is True and jump_res["line"] == 40
            wait_capture(preview_id, lambda s: "main.rs" in s, "main.rs loaded")
            st_jump = rex("block", "call", "-s", sid, "-b", preview_id, "status", parse_json=True)
            assert st_jump["offset"] > 0, f"Expected scrolled offset for :40 jump: {st_jump}"
            print(f"OK 7/16: floating layer reused for CSV (xan) & :40 line jump (offset={st_jump['offset']})")

            # 8. .env rendered via bat DotENV
            env_path = str((ROOT / "examples/.env.example").resolve())
            rex("do", "-s", sid, "-b", term_id, "rex_preview_open", f"path={env_path}", "--json", parse_json=True)
            env_screen = wait_capture(
                preview_id,
                lambda s: ".env.example" in s and "bat" in s and "API_TOKEN" in s,
                ".env bat DotENV view",
            )
            assert "PORT=3000" in env_screen, env_screen
            print("OK 8/16: .env preview verified via bat DotENV")

            # 9. Git diff toggle (`d`) on real modified repo file -> delta
            repo = tmp / "gitrepo"
            repo.mkdir()
            run_cmd(["git", "init", "-q", str(repo)])
            gf = repo / "demo.txt"
            gf.write_text("alpha\nbeta\n")
            run_cmd(["git", "-C", str(repo), "add", "demo.txt"])
            run_cmd(["git", "-C", str(repo), "-c", "user.name=T", "-c", "user.email=t@e.invalid", "commit", "-qm", "init"])
            gf.write_text("alpha\ngamma\n")
            rex("do", "-s", sid, "-b", term_id, "rex_preview_open", f"path={gf}", "--json", parse_json=True)
            wait_capture(preview_id, lambda s: "demo.txt" in s and "gamma" in s, "demo.txt loaded")
            rex("send-key", "-s", sid, "-b", preview_id, "d")
            wait_capture(preview_id, lambda s: "beta" in s and "gamma" in s and "delta" in s, "git diff view")
            print("OK 9/16: Git diff toggle (d) verified via delta on real modified file")

            # 10. Plugin restart survival via persisted self.state (takes precedence over initial options)
            rex("do", "-s", sid, "-b", term_id, "rex_preview_open", f"path={env_path}", "--json", parse_json=True)
            wait_capture(preview_id, lambda s: ".env.example" in s and "API_TOKEN" in s, ".env before restart")
            # Wait >2.1s so Rex 1.1.0-preview.3 auto-saves self.state before restart!
            time.sleep(2.3)
            rex("config", "reload")
            rex("api", "call", "server.plugin_restart", '{"name":"rex_preview"}')
            time.sleep(0.5)
            rex("block", "call", "-s", sid, "-b", preview_id, "resize", '{"columns":92,"rows":24}')
            after_reload = wait_capture(preview_id, lambda s: ".env.example" in s and "API_TOKEN" in s, ".env restored after plugin restart", timeout=3.5)
            assert "PORT=3000" in after_reload, after_reload
            print("OK 10/16: server.plugin_restart survived with latest file restored from self.state")

            # 11. file:// URL with %20 & #L fragment + relative path + remote host_id rejection in real Rex Lua 5.1
            url_file = tmp / "space report.md"
            url_file.write_text("# Space Heading\n\nLine 3\nLine 4\nLine 5\nLine 6\n")
            file_url = f"file://localhost{url_file.resolve().as_posix().replace(' ', '%20')}#L5"
            url_res = rex(
                "do", "-s", sid, "-b", term_id, "rex_preview_open", f"path={file_url}", "--json",
                parse_json=True,
            )
            assert url_res["reused"] is True and url_res["line"] == 5
            wait_capture(preview_id, lambda s: "space report.md" in s and "Space Heading" in s, "file:// URL with %20 and #L5")

            # Verify router rejects mismatched remote host_id in real Rex Lua 5.1 runtime
            lua_check = (
                f'local r = assert(dofile("{ (mod_dir / "router.lua").as_posix() }")); '
                'assert(r.is_remote_block({ host_id = "different-remote-host" }) == true); '
                'local st = rex.call("server.status", {}); '
                'assert(r.is_remote_block({ host_id = st.host_id, placement = "placed" }) == false); '
                'return { ok = true }'
            )
            chk = rex("do", "-s", sid, "-e", lua_check, "--json", parse_json=True)
            assert chk.get("ok") is True
            print("OK 11/16: file://%20#L5 routing & local-vs-remote host_id verification passed in real Rex Lua 5.1")

            # 12. Live `rex-preview config disable / enable` reloads server and toggles CSV support!
            run_cmd([str(BIN), "config", "disable", "csv", "--config", str(init_lua), "-S", endpoint])
            time.sleep(0.3)
            disabled_cp = run_cmd(
                ["rex", "-S", endpoint, "do", "-s", sid, "-b", term_id, "rex_preview_open", f"path={csv_path}", "--json"],
                check=False,
            )
            assert disabled_cp.returncode != 0, f"Expected disabled csv to be rejected: {disabled_cp.stdout}"
            run_cmd([str(BIN), "config", "enable", "csv", "--config", str(init_lua), "-S", endpoint])
            time.sleep(0.3)
            reenabled = rex(
                "do", "-s", sid, "-b", term_id, "rex_preview_open", f"path={csv_path}", "--json",
                parse_json=True,
            )
            assert reenabled["reused"] is True
            wait_capture(preview_id, lambda s: "metrics.csv" in s and "xan" in s, "re-enabled CSV preview")
            print("OK 12/16: live rex-preview config disable/enable reloaded server & toggled CSV handling")

            # 13. Esc closes the floating preview block cleanly!
            rex("send-key", "-s", sid, "-b", preview_id, "esc")
            time.sleep(0.3)
            blocks_after = rex("block", "ls", "-s", sid, "--json", parse_json=True)["blocks"]
            assert len(blocks_after) == 1 and blocks_after[0]["block_id"] == term_id, blocks_after
            print("OK 13/16: Esc closed floating preview block cleanly, leaving terminal intact")

            # 14. Keep an independently created tiled preview while opening a float.
            bindings = rex("keymap", "--json", parse_json=True)["bindings"]
            assert any(b["action"] == "rex_preview_screen" and set(b["keys"][0].split("+")) == {"cmd", "shift", "y"}
                       for b in bindings), bindings

            def terminal_with(text):
                result = rex("run", "-s", sid, "--cwd", str(ROOT), "--shell=none", "--json", "--",
                             "/bin/sh", "-c", 'printf "%s\\n" "$1"; exec sleep 90', "test", text, parse_json=True)
                return result["block_ids"][0]

            term_id = terminal_with("examples/metrics.csv\n" + "\n" * 100 +
                                    f"\033]8;;{file_url}-L6\033\\Open report\033]8;;\033\\")
            wait_capture(term_id, lambda s: "Open report" in s, "OSC 8 terminal link")
            split_id = rex("block", "new", "-s", sid, "-b", term_id, "org.rexpreview.file",
                           json.dumps({"path": report_md})).strip()
            rex("block", "call", "-s", sid, "-b", split_id, "resize", '{"columns":92,"rows":24}')
            wait_capture(split_id, lambda s: "report.md" in s and "glow" in s, "tiled markdown")
            opened = rex("do", "-s", sid, "-b", term_id, "rex_preview_screen", "--json", parse_json=True)
            assert opened["reused"] is False and opened["block_id"] != split_id, opened
            assert opened["path"] == str(url_file.resolve()) and opened["line"] == 5, opened
            preview_id = opened["block_id"]
            rex("block", "call", "-s", sid, "-b", preview_id, "resize", '{"columns":92,"rows":24}')
            wait_capture(preview_id, lambda s: "Space Heading" in s, "screen link preview")
            print("OK 14/16: default shortcut, OSC 8 single link, scrollback exclusion, independent tiled preview")

            # 15. Repeated shortcut from a float must scan the same underlying terminal.
            again = rex("do", "-s", sid, "-b", preview_id, "rex_preview_latest", "--json", parse_json=True)
            assert again["reused"] and again["block_id"] == preview_id and again["line"] == 5, again
            split_st = rex("block", "call", "-s", sid, "-b", split_id, "status", parse_json=True)
            assert split_st["path"] == report_md, split_st
            print("OK 15/16: latest from a focused preview reuses the float and leaves the split unchanged")

            # 16. Verify newest-first ordering, CWD resolution, ANSI stripping and line ranges.
            term_id = terminal_with("examples/metrics.csv\n\033[36msrc/main.rs:42-46\033[0m\n"
                                    "missing.md https://example.com/README.md")
            wait_capture(term_id, lambda s: "missing.md" in s, "plain file paths")
            latest = rex("do", "-s", sid, "-b", term_id, "rex_preview_latest", "--json", parse_json=True)
            assert latest["path"] == str(ROOT / "src/main.rs") and latest["line"] == 42, latest
            rex("block", "call", "-s", sid, "-b", latest["block_id"], "resize", '{"columns":92,"rows":24}')
            wait_capture(latest["block_id"], lambda s: "main.rs" in s and "bat" in s, "plain path preview")
            print("OK 16/16: latest relative path with ANSI and :42-46, missing files and web URLs ignored")

            # Ensure no Lua runtime errors occurred in plugin logs
            final_log = log_path.read_text()
            for line in final_log.splitlines():
                if "plugin=rex_preview" in line and ("level=ERROR" in line or "level=WARN" in line):
                    raise AssertionError(f"Unexpected plugin warning/error: {line}")

        finally:
            server.terminate()
            try:
                server.wait(timeout=5)
            except subprocess.TimeoutExpired:
                server.kill()
                server.wait()
            log_file.close()

    print("\nALL REAL REX 1.1.0-PREVIEW.4 E2E CHECKS PASSED!")


if __name__ == "__main__":
    main()
