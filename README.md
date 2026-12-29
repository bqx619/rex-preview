# Rex Preview

Press **Cmd+Shift+Y** in a Rex terminal to preview a file mentioned on screen. A single match opens immediately. With several matches, pick one by name or path. Press **Esc** to return to the terminal.

Rex Preview uses a native, read-only floating block (`org.rexpreview.file`). A small Rust worker runs `glow`, `git-delta`, `bat`, `jq`, or `xan` and sends styled text to the block. The preview needs no terminal process, shell wrapper, or browser.

<p align="center">
  <img src="assets/demo.gif" alt="Animated demo of the Cmd+Shift+Y picker, floating previews, line jumps, search, and file preferences" width="820" />
</p>

<p align="center">
  <em>Watch the <a href="assets/demo.mp4">22-second demo (720p MP4)</a></em>
</p>

## How it works

- **Files on screen.** The shortcut reads the focused terminal’s live screen on demand. It finds local OSC 8 `file://` hyperlinks and plain paths, including paths in compiler diagnostics and Git diffs. The picker shows up to 50 supported matches, newest lines first. It skips missing files, directories, disabled types, remote blocks, and scrollback.
- **Line jumps.** Open `src/main.rs:42`, `src/main.rs:42:10`, `src/main.rs:42-50`, or `file:///path/to/doc.md#L12-L17` to start at the indicated line. Relative paths use the terminal’s current directory. Home-relative paths and percent-encoded file URLs work too.
- **One floating preview per window.** Open another file to bring the same preview forward. Press the shortcut again inside the preview to scan the originating terminal. A separate tiled preview stays in place.
- **Keyboard controls.** Press `/` to search, `d` to compare with Git HEAD, `m` for raw source, and `?` for help.

> **On macOS, use Cmd+Shift+Y.** In tests with Rex for Mac 1.0.3-snapshot.2531, Cmd+Click opened the system editor without sending [`terminal.url_clicked`](https://www.superlogical.com/rex/docs/reference/events.md#terminal-events). The plugin can react to that event when a client sends it. The client still controls its own link handling. Run `rex-preview setup --no-watch-clicks` to disable the listener.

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

After a Homebrew upgrade, run `rex-preview setup` again to refresh the Lua files installed in your Rex configuration. Setup keeps your managed shortcuts, theme, click preference, and file filters unless you override them.

```sh
brew upgrade bqx619/tap/rex-preview
rex-preview setup
```

#### Optional setup flags

```sh
rex-preview setup --theme light                # Default to light renderer theme
rex-preview setup --screen-key cmd+alt+y       # Change the screen shortcut
rex-preview setup --no-screen-key              # Keep the action in the palette only
rex-preview setup --key cmd+shift+o            # Bind the separate directory picker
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

### Preview from the terminal

From the repository root, run `printf 'examples/report.md\nsrc/main.rs:42\n'` in a Rex terminal. Press **Cmd+Shift+Y**, select `main.rs:42`, then press **Return**. You can also run these actions from the Rex command palette.

| Action | Name | Behavior |
|---|---|---|
| Preview Link on Screen… | `rex_preview_screen` | Open the only match or choose from the list with Cmd+Shift+Y |
| Preview Latest Link | `rex_preview_latest` | Skip the picker and open the first match on the newest matching line |
| Preview File | `rex_preview_open` | Open a supplied path or prompt for one |
| Preview File in Directory… | `rex_preview_pick` | Browse supported files in the terminal’s working directory |

### Floating previews and tiled blocks

Use `rex do` to run the plugin actions that create or reuse a floating layer. These commands work without an interactive picker.

```sh
rex do rex_preview_latest
rex do rex_preview_open path="$PWD/examples/report.md"
rex do rex_preview_open path="$PWD/src/main.rs:42"
```

Use `rex block new` for a separate split. Pass an absolute path in the block options. Use `rex block call` with the returned ID to inspect the block or load a different file.

```sh
preview=$(rex block new org.rexpreview.file "$(jq -nc --arg path "$PWD/examples/report.md" '{path:$path}')")
rex block call -b "$preview" status
rex block call -b "$preview" open_file "$(jq -nc --arg path "$PWD/src/main.rs" '{path:$path,line:42}')"
```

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
  screen_key = "cmd+shift+y",          -- set to false to leave the screen action unbound
  -- key = "cmd+shift+o",              -- optional directory picker shortcut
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
