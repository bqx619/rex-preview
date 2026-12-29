# Rex Preview

A read-only floating file previewer built on the native **Rex Server 1.1.0-preview.4+** Lua Custom Block SDK.

No PTY, shell wrapper, file manager, or embedded browser: a fast Rust worker dispatches each file type to the best available CLI renderer (`glow`, `delta`, `bat`, `jq`) — with zero-dependency built-in fallbacks — and streams sanitized styled spans to a native Rex floating custom block (`org.rexpreview.file`).

## Features

- **Zero-daemon Cmd+Click file preview**: Subscribes to `terminal.url_clicked` directly inside the server-managed Lua plugin process (`session.attach_all`). Once installed and reloaded, clicking supported file links in any Rex session pops open a floating preview layer — no background watcher script needed (opt out with `watch_clicks = false`).
- **Smart path & line resolution**: Handles `file://` URLs (including `%20` percent-encoding and local hostnames), absolute paths, `~/` paths, relative paths resolved against the terminal's foreground/shell CWD or OSC 7 `pwd`, and line jump suffixes (`src/main.rs:42`, `src/main.rs:42:10`, `file:///path/doc.md#L12`). Verifies `host_id` against `server.status().host_id` so remote host blocks never open misleading local files.
- **Single-window floating reuse**: Clicking another file in the same window reuses the existing floating preview block, automatically unminimizing, raising, and focusing it via `session.set_layer_state{ state = "normal", focus = true }`.
- **Multi-tool rendering with graceful fallback**: Uses `rex.exec.login_path()` so Homebrew/mise/cargo tools are found even when Rex Server is launched by Rex.app. Automatically falls back to built-in Rust renderers when optional CLIs are not installed, and displays the active renderer in the header bar.
- **Native rebindable Rex block actions**: Every keybinding is declared as a first-class block method with `title`, `keys`, and `repeats`, supporting `rex.bind` / `rex.unbind`, `rex keymap`, `rex block call`, `/` in-preview search via `self:input`, `y` path copy via `self:copy`, and `?` shortcut help overlay.
- **One-command Rex setup & uninstall**: Built-in `rex-preview setup`, `rex-preview uninstall`, and `rex-preview doctor` commands with automatic backups, `rex config check` validation, atomic rollback on failure, and `rex config reload`.

## Supported File Types & Renderers

| File Type | Primary Tool | Fallback | Notes |
|---|---|---|---|
| `.md`, `.markdown`, `.mdx` | `glow` | `bat` -> built-in Markdown | No image downloads, no pager; supports glow v2/v3 flags; press `m` for raw source |
| `.diff`, `.patch`, or `d` mode | `delta` | `bat` -> built-in Diff | Safe read-only Git `HEAD` diff (`--no-ext-diff --no-textconv`); clean-tree notice |
| `.json`, `.jsonc` | `jq -C .` | built-in JSON / `bat` | Pretty-printed with syntax colors |
| `.csv`, `.tsv` | built-in table | raw (`m`) | Aligned Unicode box-drawing table with styled header row |
| `.env`, `.env.*` (incl. symlinks) | `bat` DotENV | built-in DotENV | Order- and comment-preserving read-only parser; **all values masked by default**, fail-closed on invalid syntax; `v` reveals, `r`/restart/file-switch re-masks; diff/raw disabled |
| Code & config (`.rs`, `.ts`, `.js`, `.py`, `.go`, `.lua`, `.sh`, `.yaml`, `.toml`, `Makefile`, `Dockerfile`, etc.) | `bat` | built-in highlighter | Language detection by filename; supports `:line` jump and `#` line numbers |
| `.html`, `.htm` | `bat` HTML | built-in text | Read-only HTML source view (explicitly does not execute JS or launch a browser) |
| `.txt`, `.log` | `bat` | built-in text / log | `.log` highlights `ERROR`, `WARN`, `INFO`, and `DEBUG` lines |

## Installation

### Requirements

- Rex Server `1.1.0-preview.4+` and a Rex client with Custom Block support
- Optional CLI renderers for enhanced output (built-in renderers work out of the box):
  ```sh
  brew install glow git-delta bat jq
  ```

### Option 1: Homebrew Tap (Recommended)

```sh
brew tap bqx619/rex-preview https://github.com/bqx619/rex-preview.git
brew install bqx619/rex-preview/rex-preview
```

Configure Rex in one command:

```sh
rex-preview setup
```

Optional setup flags:

```sh
rex-preview setup --theme light                # Default to light renderer theme
rex-preview setup --key cmd+shift+p            # Bind a shortcut to Preview File in Directory
rex-preview setup --no-watch-clicks            # Disable automatic terminal.url_clicked listener
rex-preview doctor                             # Verify Rex registration and detected renderers
```

### Option 2: Build from Source

Requires Rust (`cargo`):

```sh
git clone https://github.com/bqx619/rex-preview.git
cd rex-preview
./install.sh
```

`./install.sh` builds the release binary and runs `rex-preview setup --copy-binary`, preserving existing `~/.config/rex/init.lua` configuration and rolling back automatically if `rex config check` fails.

## Usage

### Verify & Open from CLI or Command Palette

```sh
rex block types --json | grep rexpreview
rex do rex_preview_open path="$PWD/examples/report.md"
rex do rex_preview_open path="$PWD/src/main.rs:42"
```

In the Rex Command Palette, two actions are registered under **Preview**:

- **Preview File** (`rex_preview_open`): Opens a path (or prompts via `rex.ui.input` when called with no arguments).
- **Preview File in Directory…** (`rex_preview_pick`): Lists supported files in the active terminal's working directory via `rex.ui.pick`.

### Manual `init.lua` Configuration

`rex-preview setup` writes a managed block into `~/.config/rex/init.lua` (or `$REX_CONFIG`). You can also configure options manually:

```lua
require("rex_preview").setup({
  binary = "/opt/homebrew/bin/rex-preview",
  theme = "dark",                      -- "dark" or "light" (toggle live with `t`)
  watch_clicks = true,                 -- auto-subscribe to terminal.url_clicked in plugin
  bounds = { 0.08, 0.06, 0.84, 0.88 }, -- floating layer { x, y, w, h }
  extra_extensions = { "prisma" },     -- optional additional extensions
  -- key = "cmd+shift+p",              -- optional keybinding for rex_preview_pick
})
```

### Keyboard Shortcuts

All shortcuts are rebindable via `rex.bind` / `rex.unbind` (for example, `rex.bind("ctrl+n", "org.rexpreview.scroll_down")`):

| Key | Method | Action |
|---|---|---|
| `j` / `k` / `↑` / `↓` | `scroll_down` / `scroll_up` | Scroll line by line (key-repeat & mouse wheel supported) |
| `Ctrl+d` / `Ctrl+u` | `half_page_down` / `half_page_up` | Scroll half a page |
| `PgDn` / `Space` / `PgUp` / `b` | `page_down` / `page_up` | Scroll a full page |
| `g` / `Home` / `G` / `End` | `scroll_to_top` / `scroll_to_bottom` | Jump to top or bottom |
| `/` · `n` / `N` | `search` / `next_match` / `prev_match` | Find text in preview and jump between matches |
| `d` | `toggle_diff` | Toggle Git diff against `HEAD` |
| `m` | `toggle_raw` | Toggle formatted rendering vs raw source |
| `#` / `w` / `t` | `toggle_line_numbers` / `toggle_wrap` / `toggle_theme` | Line numbers / line wrap / dark-light theme |
| `v` | `toggle_reveal` | Toggle masking of `.env` values |
| `r` / `y` | `refresh` / `copy_path` | Refresh file (re-masks `.env`) / copy file path |
| `?` | `toggle_help` | Toggle shortcut reference overlay |
| `Esc` / `q` | `dismiss` / `close` | Dismiss help/search overlay or close preview |

> **Note on Cmd+Click coexistence**: `terminal.url_clicked` is a server-observable event; Rex client apps decide independently whether to also invoke the OS default opener. If clicking a file opens both Rex Preview and a desktop app, disable click listening (`rex-preview setup --no-watch-clicks`) and open files via Command Palette or a shortcut (`--key`). A standalone debugging listener remains available in `lua/watch.lua`.

## Uninstall

Remove Rex Preview from Rex configuration with one command (preserves all other `init.lua` settings and reloads Rex):

```sh
rex-preview uninstall
```

If installed via Homebrew, remove the package afterwards:

```sh
brew uninstall rex-preview
```

If installed from source:

```sh
./install.sh --uninstall
```

## Security Model

- Accepts UTF-8 regular files only (2 MiB input cap, 8 MiB rendered stdout cap, 20,000-row cap); rejects binary files and directories.
- Parses all CLI output via `ansi-to-tui` and strips active terminal control sequences and Unicode Bidi override characters before sending styled spans to Lua.
- Isolates Git diff subprocesses (`--no-ext-diff`, `--no-textconv`, stripped `GIT_EXTERNAL_DIFF`/`GIT_PAGER`/`GIT_CONFIG_GLOBAL`).
- Parses `.env` read-only without loading or expanding shell variables, masks all values by default, fails closed on malformed syntax, and never persists `reveal` into `self.state`.

## Testing

```sh
cargo test --locked
cargo build --locked --release
python3 tests/renderers.py    # Built-in & CLI renderers, Git diff, .env fail-closed, binary checks
python3 tests/lua_contract.py # Optional Lua 5.1 mock contract tests (if lupa is installed)
python3 tests/rex_e2e.py      # Full live E2E suite against an isolated Rex Server 1.1.0-preview.4
```

See [evidence/TESTS.md](evidence/TESTS.md) for the verified test receipt and [CONTRIBUTING.md](CONTRIBUTING.md) for contribution and Conventional Commits guidelines.

## License

MIT — see [LICENSE](LICENSE).
