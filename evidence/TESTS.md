# Test Receipt

## 2026-12-29 (v0.2.1, macOS Apple Silicon, Rex Server 1.1.0-preview.4)

- All eight Rust tests passed, including shortcut preservation across setup and configuration changes. The locked release build passed.
- Renderer integration passed using all five installed CLI renderers. Both CSV and TSV rendered with xan 0.61.0, including a test with custom `XAN_VIEW_ARGS`.
- The Lua 5.1 contract suite verified selection and cancellation with a simulated picker, duplicate suppression, CJK punctuation, Git prefixes, OSC 8 targets, disabled extensions, and remote host rejection.
- The isolated real server registered Cmd+Shift+Y. Tests opened a single visible OSC 8 target with a space and a line range, skipped scrollback, reopened from the focused preview, and jumped to an ANSI-colored relative path. A separate preview created by `rex block new` kept its original file.
- The server test invokes the actions directly. It does not simulate the Mac client's physical keyboard or native picker.

## 2026-12-29 (v0.2.0 — macOS Apple Silicon + live isolated Rex 1.1.0-preview.4)

Environment: macOS arm64, Rust 1.101.0, Rex Server 1.1.0-preview.4 (API revision 69),
git 2.98.0, jq 1.7.1. All file rendering is delegated strictly to external CLI renderers
(`glow`, `git-delta`, `bat`, `jq`, and `xan`), installed automatically via Homebrew
formula dependencies. Where `glow`, `delta`, `bat`, or `xan` are absent on the test host,
tests exercise both explicit missing-tool error reporting and PATH-injected ANSI CLI shims.

- `cargo test --locked --offline`: 7 passed (CJK wrapping + line tracking, ANSI SGR
  modifiers incl. reverse/strikethrough, control/bidi sanitization, file kind detection,
  missing-tool install hints, idempotent `init.lua` registration upsert/strip, and
  `rex-preview config` parse/disable/enable/reset roundtrip).
- `cargo build --locked --offline --release`: passed cleanly with zero warnings.
- `sh -n install.sh` & `ruby -c` on `bqx619/homebrew-tap` `Formula/rex-preview.rb`: passed cleanly.
- `python3 tests/renderers.py`: passed (`tools` subcommand, strict missing-tool error
  reporting with empty PATH, `glow` with v2 flag retry, `delta`, `bat`, `jq`, `xan`,
  HTML source preview with no-browser notice, `.env` via `bat` DotENV, Git HEAD diff
  for clean/modified/untracked files incl. macOS `/var` -> `/private/var` canonicalization
  & CJK+space names, and binary rejection).
- `python3 tests/rex_e2e.py`: **all real Rex Server 1.1.0-preview.4 E2E checks passed**:
  0. `rex-preview setup`, `config` (`disable`/`enable`/`list`/`reset`), `doctor`, and
     `uninstall` CLI verified end-to-end (idempotent re-setup, preserves existing `init.lua`
     bindings, validates via `rex config check`, clean removal).
  1. `rex config check --json`: 0 errors, 0 warnings.
  2. `rex block types --json`: `org.rexpreview.file` registered with `options_schema` and all
     rebindable default keys (`j/k/pgdown/pgup/d/m/w/#/t///n/N/y/?/esc/q`).
  3. Automatic server-managed plugin subscription (`session.attach_all` in `block.lua`) verified
     without any external `watch.lua` process.
  4. `rex do rex_preview_open` created floating layer (`kind == "floating"`) and accepted local
     `host_id`.
  5. `rex capture` verified real rendered header bar (`renderer=glow`), Markdown body, and footer hints.
  6. Real `rex send-key` dispatch verified: `m` (raw via `bat`), `shift+3` (`#` line numbers),
     `shift+/` (`?` help), `search` method, and layered `esc` dismissal.
  7. Floating layer reuse verified when switching to CSV (`xan`) and `src/main.rs:40` line jump.
  8. `.env` preview verified via `bat` DotENV.
  9. Real Git diff toggle (`d`, `renderer=delta`) verified on a modified tracked file.
  10. `rex config reload` + `server.plugin_restart` verified: plugin restarted cleanly and block
      survived with its latest file restored from persisted `self.state`.
  11. `file://localhost/...%20...#L5` routing and local-vs-remote `host_id` check verified in Rex Lua 5.1.
  12. Live `rex-preview config disable csv` / `enable csv -S <server>` verified: reloading
      the live server immediately stopped `rex-preview` from handling CSV (falling back to Rex
      default) and re-enabled it cleanly.
  13. `esc` closed the floating preview block cleanly via native `self:close()`, with 0 plugin warnings/errors.
- Remaining client-side note: `terminal.url_clicked` is server-observable; whether macOS Rex.app
  also invokes the OS default opener on Cmd+Click depends on Rex client behavior/settings.

## 2026-12-28 (v0.1.0 baseline)

- Prior Linux x86_64 receipt retained: Blitsen 0.2.8 native headless HTML experiment verified
  module `addEventListener` pointer click (`evidence/html-before.png`, `evidence/html-after.png`,
  `evidence/html-positive-events.json`, `evidence/html-inline-result.json`).
