mod ansi;
mod setup;
mod tools;

use ansi::{Ink, Span, ansi_to_rows, sanitize};
use serde::Serialize;
use setup::{
    ConfigAction, ConfigOptions, SetupOptions, UninstallOptions, run_config, run_doctor,
    run_setup, run_uninstall,
};
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
};
use tools::{LIMIT, git_diff, probe_tools, run_bat, run_delta, run_glow, run_jq, run_xan};

#[derive(Debug, Serialize)]
struct Preview {
    title: String,
    kind: &'static str,
    renderer: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    notice: Option<String>,
    byte_size: usize,
    source_lines: usize,
    rows: Vec<Vec<Span>>,
    row_lines: Vec<usize>,
    truncated: bool,
}

struct RenderOpts<'a> {
    width: usize,
    mode: &'a str,
    light: bool,
    wrap: bool,
    line_numbers: bool,
}

fn read_limit(path: &Path) -> Result<Vec<u8>, String> {
    let m = fs::metadata(path).map_err(|_| "Cannot read file".to_owned())?;
    if !m.is_file() {
        return Err("Not a regular file".into());
    }
    if m.len() > LIMIT as u64 {
        return Err("File too large (2 MiB limit)".into());
    }
    let mut file = fs::File::open(path).map_err(|_| "Cannot open file".to_owned())?;
    let mut b = Vec::new();
    std::io::Read::by_ref(&mut file)
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut b)
        .map_err(|_| "Cannot read file".to_owned())?;
    if b.len() > LIMIT || b.contains(&0) {
        return Err("File is too large or binary".into());
    }
    Ok(b)
}

fn is_env_file(path: &Path) -> bool {
    let name = path.file_name().and_then(|x| x.to_str()).unwrap_or("");
    name == ".env" || name.starts_with(".env.")
}

fn file_kind(path: &Path) -> (&'static str, String) {
    if is_env_file(path) {
        return ("env", "env".to_owned());
    }
    let name = path
        .file_name()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_lowercase();
    let ext = path
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_lowercase();

    let kind = match ext.as_str() {
        "md" | "markdown" | "mdx" => "markdown",
        "diff" | "patch" => "diff",
        "json" | "jsonc" => "json",
        "csv" => "csv",
        "tsv" => "tsv",
        "html" | "htm" => "html",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "log" => "log",
        "txt" | "text" => "text",
        "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "py" | "go" | "lua" | "sh"
        | "bash" | "zsh" | "fish" | "c" | "h" | "cpp" | "cc" | "hpp" | "java" | "kt" | "swift"
        | "rb" | "php" | "sql" | "css" | "scss" | "xml" | "svg" | "vue" | "svelte" | "zig"
        | "nix" | "tf" | "proto" | "graphql" | "ini" | "conf" | "cfg" => "code",
        _ => match name.as_str() {
            "makefile" | "dockerfile" | "justfile" | "rakefile" | "gemfile" | "podfile"
            | "vagrantfile" | ".gitignore" | ".gitattributes" | ".editorconfig" => "code",
            "readme" | "changelog" | "license" | "copying" | "authors" | "notice" => "text",
            _ => "text",
        },
    };
    let effective_ext = if ext.is_empty() { name } else { ext };
    (kind, effective_ext)
}

fn render(path: &Path, opts: &RenderOpts<'_>) -> Result<Preview, String> {
    let canonical = fs::canonicalize(path).map_err(|_| "File not found".to_owned())?;
    let raw = read_limit(&canonical)?;
    let byte_size = raw.len();
    let utf = std::str::from_utf8(&raw).map_err(|_| "File is not UTF-8")?;
    let source_lines = utf.lines().count().max(1);
    let width = opts.width.clamp(12, 500);
    let file_name = path
        .file_name()
        .map(|n| sanitize(&n.to_string_lossy()))
        .unwrap_or_default();
    let (detected_kind, ext) = file_kind(path);

    // Explicit Git Diff mode or .diff/.patch files -> delta
    if opts.mode == "diff" || (opts.mode != "raw" && detected_kind == "diff") {
        let input = if opts.mode == "diff" {
            git_diff(&canonical, &raw)?
        } else {
            raw.clone()
        };

        if opts.mode == "diff" && input.is_empty() {
            let accent = if opts.light { "#0f766e" } else { "#5eead4" };
            let rows = vec![vec![Span::styled(
                "No uncommitted changes compared to HEAD.",
                Ink::fg(accent).bold(),
            )]];
            return Ok(Preview {
                title: file_name,
                kind: "diff",
                renderer: "git",
                notice: Some("Clean working tree vs HEAD".into()),
                byte_size,
                source_lines,
                rows,
                row_lines: vec![1],
                truncated: false,
            });
        }

        let bytes = run_delta(&input, width, opts.light, opts.line_numbers)
            .map_err(|e| e.message())?;
        let rendered = String::from_utf8_lossy(&bytes);
        let (rows, row_lines, truncated) = ansi_to_rows(&rendered, width, opts.wrap);
        return Ok(Preview {
            title: file_name,
            kind: "diff",
            renderer: "delta",
            notice: None,
            byte_size,
            source_lines,
            rows,
            row_lines,
            truncated,
        });
    }

    // Raw source mode (`m`) -> bat
    if opts.mode == "raw" {
        let lang = if detected_kind == "env" {
            Some("DotENV")
        } else {
            None
        };
        let bytes = run_bat(&raw, width, opts.light, lang, Some(&file_name), opts.wrap)
            .map_err(|e| e.message())?;
        let rendered = String::from_utf8_lossy(&bytes);
        let (rows, row_lines, truncated) = ansi_to_rows(&rendered, width, opts.wrap);
        return Ok(Preview {
            title: file_name,
            kind: detected_kind,
            renderer: "bat",
            notice: Some("Raw source view (press m for rendered view)".into()),
            byte_size,
            source_lines,
            rows,
            row_lines,
            truncated,
        });
    }

    // Auto mode: delegate every file type directly to its dedicated external CLI renderer.
    let (renderer, notice, bytes) = match detected_kind {
        "markdown" => ("glow", None, run_glow(&raw, width, opts.light).map_err(|e| e.message())?),
        "json" if ext == "json" => ("jq", None, run_jq(&raw).map_err(|e| e.message())?),
        "json" => (
            "bat",
            None,
            run_bat(&raw, width, opts.light, Some("JSON"), None, opts.wrap)
                .map_err(|e| e.message())?,
        ),
        "csv" | "tsv" => (
            "xan",
            None,
            run_xan(&raw, width, detected_kind == "tsv").map_err(|e| e.message())?,
        ),
        "env" => (
            "bat",
            None,
            run_bat(&raw, width, opts.light, Some("DotENV"), None, opts.wrap)
                .map_err(|e| e.message())?,
        ),
        "html" => (
            "bat",
            Some("HTML source preview (no browser/JS execution)".into()),
            run_bat(&raw, width, opts.light, Some("HTML"), None, opts.wrap)
                .map_err(|e| e.message())?,
        ),
        "log" => (
            "bat",
            None,
            run_bat(&raw, width, opts.light, Some("log"), None, opts.wrap)
                .map_err(|e| e.message())?,
        ),
        "code" | "yaml" | "toml" => (
            "bat",
            None,
            run_bat(&raw, width, opts.light, None, Some(&file_name), opts.wrap)
                .map_err(|e| e.message())?,
        ),
        _ => (
            "bat",
            None,
            run_bat(&raw, width, opts.light, Some("txt"), None, opts.wrap)
                .map_err(|e| e.message())?,
        ),
    };

    let rendered = String::from_utf8_lossy(&bytes);
    let (rows, row_lines, truncated) = ansi_to_rows(&rendered, width, opts.wrap);

    Ok(Preview {
        title: file_name,
        kind: detected_kind,
        renderer,
        notice,
        byte_size,
        source_lines,
        rows,
        row_lines,
        truncated,
    })
}

fn print_usage() {
    eprintln!(
        "rex-preview {} — Read-only floating file previews for Rex custom blocks\n\n\
Usage:\n  \
rex-preview setup [OPTIONS]         Configure Rex Preview in Rex and reload\n  \
rex-preview config <SUBCMD>         Enable, disable, or inspect supported file types\n  \
rex-preview uninstall [OPTIONS]     Remove Rex Preview from Rex and reload\n  \
rex-preview doctor [OPTIONS]        Inspect Rex config and available renderers\n  \
rex-preview tools                   Print detected CLI renderers as JSON\n  \
rex-preview render ABSOLUTE_FILE WIDTH [auto|diff|raw] [dark|light] [--line-numbers] [--no-wrap]\n\n\
Config subcommands:\n  \
rex-preview config list [--json]            Show categories, disabled types, and settings\n  \
rex-preview config disable <TYPE|EXT>...    Disable preview (fall back to Rex default)\n  \
rex-preview config enable <TYPE|EXT>...     Enable a category/extension or add a custom one\n  \
rex-preview config reset                    Restore all default file types\n\n\
Setup options:\n  \
--config PATH          Target Rex init.lua path (default: $REX_CONFIG or ~/.config/rex/init.lua)\n  \
--lua-dir DIR          Source directory containing Lua plugin files\n  \
--binary PATH          Explicit rex-preview binary path recorded in init.lua\n  \
--copy-binary          Copy the rex-preview binary into rex_preview/bin/\n  \
--theme dark|light     Default preview theme (default: dark)\n  \
--no-watch-clicks      Disable automatic terminal.url_clicked listener\n  \
--watch-clicks         Re-enable the terminal.url_clicked listener\n  \
--key SHORTCUT         Bind a shortcut to the directory picker\n  \
--screen-key SHORTCUT  Bind Preview Link on Screen (default: cmd+shift+y)\n  \
--no-screen-key        Leave Preview Link on Screen unbound\n  \
--no-reload            Do not run 'rex config reload' after saving\n  \
-S, --server ENDPOINT  Pass -S ENDPOINT to 'rex config reload'\n\n\
Uninstall options:\n  \
--config PATH          Target Rex init.lua path\n  \
--no-reload            Do not run 'rex config reload' after removing\n  \
-S, --server ENDPOINT  Pass -S ENDPOINT to 'rex config reload'",
        env!("CARGO_PKG_VERSION")
    );
}

fn next_flag_value(args: &[String], idx: &mut usize, flag: &str) -> Result<String, String> {
    if let Some(val) = args.get(*idx + 1) {
        *idx += 1;
        Ok(val.clone())
    } else {
        Err(format!("Missing value for {flag}"))
    }
}

fn run_setup_cli(args: &[String]) -> i32 {
    let mut opts = SetupOptions::default();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let res: Result<(), String> = match a {
            "-h" | "--help" => {
                print_usage();
                return 0;
            }
            "--upgrade" | "--force" | "-u" => Ok(()),
            "--copy-binary" => {
                opts.copy_binary = true;
                Ok(())
            }
            "--watch-clicks" | "--no-watch-clicks" => {
                opts.watch_clicks = Some(a == "--watch-clicks");
                Ok(())
            }
            "--no-reload" => {
                opts.reload = false;
                Ok(())
            }
            "--config" => {
                next_flag_value(args, &mut i, a).map(|v| opts.config = Some(PathBuf::from(v)))
            }
            "--lua-dir" => {
                next_flag_value(args, &mut i, a).map(|v| opts.lua_dir = Some(PathBuf::from(v)))
            }
            "--binary" => {
                next_flag_value(args, &mut i, a).map(|v| opts.binary = Some(PathBuf::from(v)))
            }
            "--theme" => next_flag_value(args, &mut i, a).and_then(|v| {
                if v == "dark" || v == "light" {
                    opts.theme = Some(v);
                    Ok(())
                } else {
                    Err("--theme must be 'dark' or 'light'".to_owned())
                }
            }),
            "--screen-key" => next_flag_value(args, &mut i, a).map(|v| opts.screen_key = Some(v)),
            "--no-screen-key" => {
                opts.screen_key = Some(String::new());
                Ok(())
            }
            "--key" => next_flag_value(args, &mut i, a).map(|v| opts.key = Some(v)),
            "-S" | "--server" => next_flag_value(args, &mut i, a).map(|v| opts.server = Some(v)),
            _ => Err(format!("Unknown setup option: {a}")),
        };
        if let Err(e) = res {
            eprintln!("Error: {e}");
            return 2;
        }
        i += 1;
    }
    match run_setup(&opts) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("Error: {e}");
            1
        }
    }
}

fn run_uninstall_cli(args: &[String]) -> i32 {
    let mut opts = UninstallOptions::default();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let res: Result<(), String> = match a {
            "-h" | "--help" => {
                print_usage();
                return 0;
            }
            "--no-reload" => {
                opts.reload = false;
                Ok(())
            }
            "--config" => {
                next_flag_value(args, &mut i, a).map(|v| opts.config = Some(PathBuf::from(v)))
            }
            "-S" | "--server" => next_flag_value(args, &mut i, a).map(|v| opts.server = Some(v)),
            _ => Err(format!("Unknown uninstall option: {a}")),
        };
        if let Err(e) = res {
            eprintln!("Error: {e}");
            return 2;
        }
        i += 1;
    }
    match run_uninstall(&opts) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("Error: {e}");
            1
        }
    }
}

fn run_doctor_cli(args: &[String]) -> i32 {
    let mut config: Option<PathBuf> = None;
    let mut server: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let res: Result<(), String> = match a {
            "-h" | "--help" => {
                print_usage();
                return 0;
            }
            "--config" => {
                next_flag_value(args, &mut i, a).map(|v| config = Some(PathBuf::from(v)))
            }
            "-S" | "--server" => next_flag_value(args, &mut i, a).map(|v| server = Some(v)),
            _ => Err(format!("Unknown doctor option: {a}")),
        };
        if let Err(e) = res {
            eprintln!("Error: {e}");
            return 2;
        }
        i += 1;
    }
    match run_doctor(config.as_deref(), server.as_deref()) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("Error: {e}");
            1
        }
    }
}

fn run_config_cli(args: &[String]) -> i32 {
    let mut config: Option<PathBuf> = None;
    let mut server: Option<String> = None;
    let mut reload = true;
    let mut json = false;
    let mut positional: Vec<String> = Vec::new();
    let mut i = 0;

    while i < args.len() {
        let a = args[i].as_str();
        let res: Result<(), String> = match a {
            "-h" | "--help" => {
                print_usage();
                return 0;
            }
            "--json" => {
                json = true;
                Ok(())
            }
            "--no-reload" => {
                reload = false;
                Ok(())
            }
            "--config" => {
                next_flag_value(args, &mut i, a).map(|v| config = Some(PathBuf::from(v)))
            }
            "-S" | "--server" => next_flag_value(args, &mut i, a).map(|v| server = Some(v)),
            s if s.starts_with('-') => Err(format!("Unknown config option: {s}")),
            _ => {
                positional.push(a.to_owned());
                Ok(())
            }
        };
        if let Err(e) = res {
            eprintln!("Error: {e}");
            return 2;
        }
        i += 1;
    }

    let action = match positional.first().map(String::as_str) {
        None | Some("list" | "ls" | "show" | "status") => ConfigAction::List { json },
        Some("disable" | "off" | "ignore") => ConfigAction::Disable(positional[1..].to_vec()),
        Some("enable" | "on" | "allow") => ConfigAction::Enable(positional[1..].to_vec()),
        Some("reset") => ConfigAction::Reset,
        Some(other) => {
            eprintln!("Unknown config subcommand: {other} (expected: list, disable, enable, reset)");
            return 2;
        }
    };

    let opts = ConfigOptions {
        action,
        config,
        reload,
        server,
    };
    match run_config(&opts) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("Error: {e}");
            1
        }
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("-V" | "--version" | "version") => {
            println!("rex-preview {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Some("-h" | "--help" | "help") | None => {
            print_usage();
            if args.len() <= 1 {
                std::process::exit(2);
            }
            return;
        }
        Some("tools") => {
            println!("{}", serde_json::to_string_pretty(&probe_tools()).unwrap());
            return;
        }
        Some("setup") => std::process::exit(run_setup_cli(&args[2..])),
        Some("config") => std::process::exit(run_config_cli(&args[2..])),
        Some("uninstall") => std::process::exit(run_uninstall_cli(&args[2..])),
        Some("doctor") => std::process::exit(run_doctor_cli(&args[2..])),
        Some("render") => {}
        Some(other) => {
            eprintln!("Unknown command: {other}\n");
            print_usage();
            std::process::exit(2);
        }
    }

    if args.len() < 4 {
        print_usage();
        std::process::exit(2);
    }

    let path = Path::new(&args[2]);
    let width = args[3].parse().unwrap_or(80);
    let mut mode = "auto";
    let mut light = false;
    let mut wrap = true;
    let mut line_numbers = false;

    for arg in &args[4..] {
        match arg.as_str() {
            "--no-wrap" => wrap = false,
            "--wrap" => wrap = true,
            "--line-numbers" => line_numbers = true,
            "auto" | "diff" | "raw" => mode = arg.as_str(),
            "light" => light = true,
            "dark" => light = false,
            _ => {}
        }
    }

    let opts = RenderOpts {
        width,
        mode,
        light,
        wrap,
        line_numbers,
    };

    let result = if !path.is_absolute() {
        Err("Expected an absolute file path".into())
    } else {
        render(path, &opts)
    };

    match result {
        Ok(p) => println!("{}", serde_json::to_string(&p).unwrap()),
        Err(e) => {
            println!("{}", serde_json::json!({ "error": e }));
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_cjk_and_tracks_lines() {
        let (r, rl, _) = ansi_to_rows("甲乙丙\n丁", 4, true);
        assert_eq!(r.len(), 3);
        assert_eq!(rl, vec![1, 1, 2]);
    }

    #[test]
    fn style_preserves_all_modifiers() {
        let (r, _, _) = ansi_to_rows("\x1b[1;3;4;7;9;31mstyled\x1b[0m", 80, true);
        let st = &r[0][0].style;
        assert_eq!(r[0][0].text, "styled");
        assert!(st.fg.is_some());
        assert!(st.bold && st.italic && st.underline && st.reverse && st.strikethrough);
    }

    #[test]
    fn sanitizes_control_and_bidi() {
        let s = sanitize("a\x1b[2J\u{202e}b");
        assert!(!s.contains('\x1b'));
        assert!(!s.contains('\u{202e}'));
    }

    #[test]
    fn file_kind_detection() {
        assert_eq!(file_kind(Path::new("/a/README.md")).0, "markdown");
        assert_eq!(file_kind(Path::new("/a/main.rs")).0, "code");
        assert_eq!(file_kind(Path::new("/a/data.json")).0, "json");
        assert_eq!(file_kind(Path::new("/a/table.csv")).0, "csv");
        assert_eq!(file_kind(Path::new("/a/.env.local")).0, "env");
        assert_eq!(file_kind(Path::new("/a/Makefile")).0, "code");
        assert_eq!(file_kind(Path::new("/a/app.log")).0, "log");
    }

    #[test]
    fn missing_tool_message_suggests_brew_install() {
        assert!(tools::ExecError::NotFound("delta".to_owned())
            .message()
            .contains("brew install git-delta"));
        assert!(tools::ExecError::NotFound("glow".to_owned())
            .message()
            .contains("brew install glow"));
        assert!(tools::ExecError::NotFound("xan".to_owned())
            .message()
            .contains("brew install xan"));
    }

    #[test]
    fn setup_registration_upsert_and_strip_preserves_user_config() {
        let user_cfg = "rex.bind(\"cmd+d\", \"pane.split\", { direction = \"right\" })\n";
        let opts = SetupOptions {
            theme: Some("light".to_owned()),
            watch_clicks: Some(false),
            key: Some("cmd+shift+p".to_owned()),
            ..SetupOptions::default()
        };
        let cfg = setup::setup_config(&opts, user_cfg);
        let block = setup::render_managed_block(&cfg, Path::new("/opt/homebrew/bin/rex-preview"));
        assert!(block.contains("binary = \"/opt/homebrew/bin/rex-preview\""));
        assert!(block.contains("theme = \"light\""));
        assert!(block.contains("watch_clicks = false"));
        assert!(block.contains("key = \"cmd+shift+p\""));

        let added = setup::upsert_registration(user_cfg, &block);
        assert!(added.contains("pane.split"));
        assert_eq!(added.matches("require(\"rex_preview\")").count(), 1);

        let updated = setup::upsert_registration(&added, &block);
        assert_eq!(updated.matches("require(\"rex_preview\")").count(), 1);
        assert_eq!(updated, added);

        let (stripped, removed) = setup::strip_registration(&updated);
        assert!(removed);
        assert_eq!(stripped, user_cfg);

        let legacy = format!(
            "{user_cfg}\n-- rex-preview managed registration\nrequire(\"rex_preview\").setup()\n"
        );
        let (stripped_legacy, removed_legacy) = setup::strip_registration(&legacy);
        assert!(removed_legacy);
        assert_eq!(stripped_legacy, user_cfg);
    }

    #[test]
    fn screen_key_survives_setup_and_config_changes() {
        let bin = Path::new("/opt/homebrew/bin/rex-preview");
        for key in ["cmd+alt+y", ""] {
            let opts = SetupOptions {
                screen_key: Some(key.to_owned()),
                key: Some("cmd+shift+o".to_owned()),
                watch_clicks: Some(false),
                ..SetupOptions::default()
            };
            let block = setup::render_managed_block(&setup::setup_config(&opts, ""), bin);
            let mut cfg = setup::setup_config(&SetupOptions::default(), &block);
            setup::apply_config_mutation(&mut cfg, &ConfigAction::Reset).unwrap();
            let updated = setup::render_managed_block(&cfg, bin);
            assert_eq!(updated, block);
            assert_eq!(cfg.screen_key.as_deref(), Some(key));
            assert_eq!(cfg.key.as_deref(), Some("cmd+shift+o"));
            assert!(!cfg.watch_clicks);
        }
    }

    #[test]
    fn config_parse_disable_enable_and_reset_roundtrip() {
        let initial = "-- user line\n-- rex-preview:start\nrequire(\"rex_preview\").setup({\n  binary = \"/opt/homebrew/bin/rex-preview\",\n  theme = \"light\",\n  watch_clicks = false,\n  key = \"cmd+shift+p\",\n})\n-- rex-preview:end\n";
        let mut cfg = setup::parse_managed_config(initial).expect("parsed");
        assert_eq!(cfg.theme, "light");
        assert!(!cfg.watch_clicks);
        assert_eq!(cfg.key.as_deref(), Some("cmd+shift+p"));

        setup::apply_config_mutation(
            &mut cfg,
            &ConfigAction::Disable(vec!["HTML".into(), "csv".into(), ".rs".into()]),
        )
        .unwrap();
        assert!(cfg.disabled.contains("html"));
        assert!(cfg.disabled.contains("csv"));
        assert!(cfg.disabled.contains("rs"));

        setup::apply_config_mutation(
            &mut cfg,
            &ConfigAction::Enable(vec!["html".into(), "prisma".into()]),
        )
        .unwrap();
        assert!(!cfg.disabled.contains("html"));
        assert!(cfg.extra_extensions.contains("prisma"));

        let rendered = setup::render_managed_block(&cfg, Path::new("/opt/homebrew/bin/rex-preview"));
        let reparsed = setup::parse_managed_config(&rendered).expect("reparsed");
        assert_eq!(reparsed.theme, "light");
        assert!(!reparsed.watch_clicks);
        assert_eq!(reparsed.key.as_deref(), Some("cmd+shift+p"));
        assert!(reparsed.disabled.contains("csv") && reparsed.disabled.contains("rs"));
        assert!(reparsed.extra_extensions.contains("prisma"));

        let mut cfg2 = reparsed;
        setup::apply_config_mutation(&mut cfg2, &ConfigAction::Reset).unwrap();
        assert!(cfg2.disabled.is_empty() && cfg2.extra_extensions.is_empty());
    }
}
