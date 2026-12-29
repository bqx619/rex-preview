# Rex Preview

A read-only floating file previewer built on the native **Rex Server 1.1.0-preview.4+** Lua Custom Block SDK.

No PTY, shell wrapper, file manager, or embedded browser: a lightweight Rust worker delegates every file format to battle-tested open-source CLI renderers (`glow`, `git-delta`, `bat`, `jq`, and `xan`) and streams sanitized styled spans to a native Rex floating custom block (`org.rexpreview.file`).

<p align="center">
  <img src="assets/demo.gif" alt="Rex Preview demo showing Cmd+Click floating previews for Markdown, CSV, Git diff, code line jump, search, and per-type config" width="820" />
</p>

<p align="center">
  <em>Watch the <a href="assets/demo.mp4">full HD demo video (MP4)</a></em>
</p>

## Features

- **Zero-daemon Cmd+Click file preview**: Subscribes to `terminal.url_clicked` directly inside the server-managed Lua plugin process (`session.attach_all`). Once installed and reloaded, clicking supported file links in any Rex session pops open a floating preview layer — no background watcher script needed (opt out with `watch_clicks = false`).
- **Smart path & line resolution**: Handles `file://` URLs (including `%20` percent-encoding and local hostnames), absolute paths, `~/` paths, relative paths resolved against the terminal's foreground/shell CWD or OSC 7 `pwd`, and line jump suffixes (`src/main.rs:42`, `src/main.rs:42:10`, `file:///path/doc.md#L12`). Verifies `host_id` against `server.status().host_id` so remote host blocks never open misleading local files.
- **Single-window floating reuse**: Clicking another file in the same window reuses the existing floating preview block, automatically unminimizing, raising, and focusing it via `session.set_layer_state{ state = "normal", focus = true }`.
- **Dedicated CLI rendering per file type**: Automatically merges `rex.exec.login_path()` so Homebrew/mise/cargo tools (`glow`, `delta`, `bat`, `jq`, `xan`) are always found even when Rex Server is launched by Rex.app.
- **Native rebindable Rex block actions**: Every keybinding is declared as a first-class block method with `title`, `keys`, and `repeats`, supporting `rex.bind` / `rex.unbind`, `rex keymap`, `rex block call`, `/` in-preview search via `self:input`, `y` path copy via `self:copy`, and `?` shortcut help overlay.
- **One-command Rex setup, config & uninstall**: Built-in `rex-preview setup`, `rex-preview config`, `rex-preview uninstall`, and `rex-preview doctor` commands with automatic backups, `rex config check` validation, atomic rollback on failure, and `rex config reload`. Toggle individual file categories or extensions on/off at any time so disabled types fall back to Rex's default handling.

## Supported File Types & Renderers

| File Type | Renderer | Notes |
|---|---|---|
| `.md`, `.markdown`, `.mdx` | `glow` | No image downloads, no pager; compatible with glow v2/v3 flags; press `m` for raw source (`bat`) |
| `.diff`, `.patch`, or `d` mode | `git-delta` (`delta`) | Safe read-only Git `HEAD` diff (`--no-ext-diff --no-textconv`); clean-tree notice |
| `.json` | `jq -C .` | Pretty-printed with ANSI syntax colors (`.jsonc` uses `bat --language=JSON`) |
| `.csv`, `.tsv` | `xan` (`xan view`) | Colorized aligned Unicode tables with automatic type highlighting; press `m` for raw source (`bat`) |
| `.env`, `.env.*` | `bat` (`DotENV`) | Syntax-highlighted dotenv preview (read-only; never loads or executes variables) |
| Code, configs, logs & text (`.rs`, `.ts`, `.js`, `.py`, `.go`, `.lua`, `.sh`, `.yaml`, `.toml`, `.log`, `.txt`, `Makefile`, `Dockerfile`, etc.) | `bat` | Automatic syntax highlighting by filename; supports `:line` jump and `#` line numbers |
| `.html`, `.htm` | `bat` (`HTML`) | Read-only HTML source view (explicitly does not execute JS or launch a browser) |

## Installation

### Requirements

- Rex Server `1.1.0-preview.4+` and a Rex client with Custom Block support
- CLI renderers: `glow`, `git-delta`, `bat`, `jq`, `xan` (installed **automatically** by the Homebrew formula)

### Option 1: Homebrew Tap (Recommended)

Installs `rex-preview` together with `glow`, `git-delta`, `bat`, `jq`, and `xan` (hosted at [`bqx619/homebrew-tap`](https://github.com/bqx619/homebrew-tap)):

```sh
brew tap bqx619/tap
brew install bqx619/tap/rex-preview
```

> On Homebrew 7+, run `brew trust bqx619/tap` if prompted to trust the third-party tap.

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

Requires Rust (`cargo`) and the CLI renderers (`glow`, `git-delta`, `bat`, `jq`, `xan`):

```sh
brew install glow git-delta bat jq xan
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

### Enable / Disable Specific File Types

Any file category (`markdown`, `diff`, `json`, `csv`, `env`, `html`, `yaml`, `toml`, `log`, `text`, `code`) or individual extension (e.g. `.md`, `.rs`, `.tsv`) can be disabled so Rex handles those files with its own default behavior instead of opening Rex Preview:

```sh
rex-preview config list                  # Inspect all categories and enabled/disabled state
rex-preview config list --json           # Machine-readable configuration output
rex-preview config disable html csv      # Disable HTML & CSV (fall back to Rex default)
rex-preview config disable .rs           # Disable only .rs files
rex-preview config enable html           # Re-enable HTML preview
rex-preview config enable prisma         # Add a custom extension (rendered via bat)
rex-preview config reset                 # Re-enable all built-in file types
```

Every `rex-preview config` change updates the managed block in `~/.config/rex/init.lua`, verifies it with `rex config check` (rolling back on error), and runs `rex config reload` automatically.

### Manual `init.lua` Configuration

`rex-preview setup` writes a managed block into `~/.config/rex/init.lua` (or `$REX_CONFIG`). You can also configure options manually:

```lua
require("rex_preview").setup({
  binary = "/opt/homebrew/opt/rex-preview/bin/rex-preview",
  theme = "dark",                      -- "dark" or "light" (toggle live with `t`)
  watch_clicks = true,                 -- auto-subscribe to terminal.url_clicked in plugin
  bounds = { 0.08, 0.06, 0.84, 0.88 }, -- floating layer { x, y, w, h }
  disabled = { "html", "csv" },        -- categories or extensions handled by Rex default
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
| `m` | `toggle_raw` | Toggle formatted rendering vs raw source (`bat`) |
| `#` / `w` / `t` | `toggle_line_numbers` / `toggle_wrap` / `toggle_theme` | Line numbers / line wrap / dark-light theme |
| `r` / `y` | `refresh` / `copy_path` | Refresh file / copy file path |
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
- Never executes shell scripts, loads environment variables, or launches a browser/WebView.

## Testing

```sh
cargo test --locked
cargo build --locked --release
python3 tests/renderers.py    # CLI renderers (glow, delta, bat, jq, xan), missing-tool errors, Git diff, binary rejection
python3 tests/lua_contract.py # Optional Lua 5.1 mock contract tests (if lupa is installed)
python3 tests/rex_e2e.py      # Full live E2E suite against an isolated Rex Server 1.1.0-preview.4
```

See [evidence/TESTS.md](evidence/TESTS.md) for the verified test receipt and [CONTRIBUTING.md](CONTRIBUTING.md) for contribution and Conventional Commits guidelines.

## License

MIT — see [LICENSE](LICENSE).
