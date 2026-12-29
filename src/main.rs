mod ansi;
mod builtin;
mod env_mask;
mod setup;
mod tools;

use ansi::{Ink, Span, ansi_to_rows, sanitize, wrap_spans};
use env_mask::{is_env, redact_env};
use serde::Serialize;
use setup::{SetupOptions, UninstallOptions, run_doctor, run_setup, run_uninstall};
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
};
use tools::{LIMIT, git_diff, probe_tools, run_bat, run_delta, run_glow, run_jq};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RendererPref {
    Auto,
    Builtin,
}

struct RenderOpts<'a> {
    width: usize,
    mode: &'a str,
    reveal: bool,
    light: bool,
    wrap: bool,
    line_numbers: bool,
    pref: RendererPref,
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

fn file_kind(path: &Path) -> (&'static str, String) {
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
    // Treat symlinks resolving to a secret .env file as secret too.
    let secret = is_env(path) || is_env(&canonical);
    let raw = read_limit(&canonical)?;
    let byte_size = raw.len();
    let utf = std::str::from_utf8(&raw).map_err(|_| "File is not UTF-8")?;
    let source_lines = utf.lines().count().max(1);
    let width = opts.width.clamp(12, 500);
    let use_cli = opts.pref == RendererPref::Auto;
    let file_name = path
        .file_name()
        .map(|n| sanitize(&n.to_string_lossy()))
        .unwrap_or_default();
    let (detected_kind, ext) = file_kind(path);

    if secret {
        if opts.mode == "diff" {
            return Err("Diff for .env is disabled to avoid exposing secrets".into());
        }
        let redacted = redact_env(utf, opts.reveal)?;
        let (renderer, rows, row_lines, truncated, notice) = if use_cli {
            match run_bat(
                redacted.as_bytes(),
                width,
                opts.light,
                Some("DotENV"),
                None,
                opts.wrap,
            ) {
                Ok(bytes) => {
                    let s = String::from_utf8_lossy(&bytes);
                    let (r, rl, t) = ansi_to_rows(&s, width, opts.wrap);
                    ("bat", r, rl, t, None)
                }
                Err(_) => {
                    let (r, rl, t) = wrap_spans(
                        builtin::render_dotenv(&redacted, opts.light),
                        width,
                        opts.wrap,
                    );
                    ("builtin", r, rl, t, None)
                }
            }
        } else {
            let (r, rl, t) = wrap_spans(
                builtin::render_dotenv(&redacted, opts.light),
                width,
                opts.wrap,
            );
            ("builtin", r, rl, t, None)
        };
        return Ok(Preview {
            title: file_name,
            kind: "env",
            renderer,
            notice,
            byte_size,
            source_lines,
            rows,
            row_lines,
            truncated,
        });
    }

    // Explicit Git Diff mode or .diff/.patch files
    if opts.mode == "diff" || (opts.mode != "raw" && detected_kind == "diff") {
        let input = if opts.mode == "diff" {
            git_diff(&canonical, &raw)?
        } else {
            raw.clone()
        };

        if opts.mode == "diff" && input.is_empty() {
            let p = builtin::palette(opts.light);
            let rows = vec![vec![Span::styled(
                "No uncommitted changes compared to HEAD.",
                Ink::fg(p.accent).bold(),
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

        let (renderer, rows, row_lines, truncated, notice) = if use_cli {
            match run_delta(&input, width, opts.light, opts.line_numbers) {
                Ok(bytes) => {
                    let s = String::from_utf8_lossy(&bytes);
                    let (r, rl, t) = ansi_to_rows(&s, width, opts.wrap);
                    ("delta", r, rl, t, None)
                }
                Err(_) => match run_bat(&input, width, opts.light, Some("Diff"), None, opts.wrap) {
                    Ok(bytes) => {
                        let s = String::from_utf8_lossy(&bytes);
                        let (r, rl, t) = ansi_to_rows(&s, width, opts.wrap);
                        ("bat", r, rl, t, Some("delta not installed; using bat".into()))
                    }
                    Err(_) => {
                        let s = String::from_utf8_lossy(&input);
                        let (r, rl, t) = wrap_spans(
                            builtin::render_diff(&s, opts.light),
                            width,
                            opts.wrap,
                        );
                        (
                            "builtin",
                            r,
                            rl,
                            t,
                            Some("Install git-delta for enhanced diffs".into()),
                        )
                    }
                },
            }
        } else {
            let s = String::from_utf8_lossy(&input);
            let (r, rl, t) = wrap_spans(builtin::render_diff(&s, opts.light), width, opts.wrap);
            ("builtin", r, rl, t, None)
        };

        return Ok(Preview {
            title: file_name,
            kind: "diff",
            renderer,
            notice,
            byte_size,
            source_lines,
            rows,
            row_lines,
            truncated,
        });
    }

    // Raw source mode (user toggled `m` to inspect raw Markdown/JSON/CSV/HTML source)
    if opts.mode == "raw" {
        let (renderer, rows, row_lines, truncated) = if use_cli {
            match run_bat(&raw, width, opts.light, None, Some(&file_name), opts.wrap) {
                Ok(bytes) => {
                    let s = String::from_utf8_lossy(&bytes);
                    let (r, rl, t) = ansi_to_rows(&s, width, opts.wrap);
                    ("bat", r, rl, t)
                }
                Err(_) => {
                    let (r, rl, t) = wrap_spans(
                        builtin::render_plain(utf, &ext, opts.light),
                        width,
                        opts.wrap,
                    );
                    ("builtin", r, rl, t)
                }
            }
        } else {
            let (r, rl, t) = wrap_spans(
                builtin::render_plain(utf, &ext, opts.light),
                width,
                opts.wrap,
            );
            ("builtin", r, rl, t)
        };
        return Ok(Preview {
            title: file_name,
            kind: detected_kind,
            renderer,
            notice: Some("Raw source view (press m for rendered view)".into()),
            byte_size,
            source_lines,
            rows,
            row_lines,
            truncated,
        });
    }

    // Auto mode: pick the best renderer per file kind with graceful fallback!
    let (renderer, rows, row_lines, truncated, notice) = match detected_kind {
        "markdown" => {
            if use_cli {
                match run_glow(&raw, width, opts.light) {
                    Ok(bytes) => {
                        let s = String::from_utf8_lossy(&bytes);
                        let (r, rl, t) = ansi_to_rows(&s, width, opts.wrap);
                        ("glow", r, rl, t, None)
                    }
                    Err(_) => match run_bat(&raw, width, opts.light, Some("Markdown"), None, opts.wrap)
                    {
                        Ok(bytes) => {
                            let s = String::from_utf8_lossy(&bytes);
                            let (r, rl, t) = ansi_to_rows(&s, width, opts.wrap);
                            ("bat", r, rl, t, Some("glow not installed; using bat".into()))
                        }
                        Err(_) => {
                            let (r, rl, t) = wrap_spans(
                                builtin::render_markdown(utf, width, opts.light),
                                width,
                                opts.wrap,
                            );
                            (
                                "builtin",
                                r,
                                rl,
                                t,
                                Some("Install glow for rich Markdown rendering".into()),
                            )
                        }
                    },
                }
            } else {
                let (r, rl, t) = wrap_spans(
                    builtin::render_markdown(utf, width, opts.light),
                    width,
                    opts.wrap,
                );
                ("builtin", r, rl, t, None)
            }
        }
        "json" => {
            if use_cli && ext == "json" {
                match run_jq(&raw) {
                    Ok(bytes) => {
                        let s = String::from_utf8_lossy(&bytes);
                        let (r, rl, t) = ansi_to_rows(&s, width, opts.wrap);
                        ("jq", r, rl, t, None)
                    }
                    Err(_) => match builtin::render_json(utf, opts.light) {
                        Ok(lines) => {
                            let (r, rl, t) = wrap_spans(lines, width, opts.wrap);
                            ("builtin", r, rl, t, None)
                        }
                        Err(_) => match run_bat(&raw, width, opts.light, Some("JSON"), None, opts.wrap)
                        {
                            Ok(bytes) => {
                                let s = String::from_utf8_lossy(&bytes);
                                let (r, rl, t) = ansi_to_rows(&s, width, opts.wrap);
                                ("bat", r, rl, t, None)
                            }
                            Err(_) => {
                                let (r, rl, t) = wrap_spans(
                                    builtin::render_plain(utf, &ext, opts.light),
                                    width,
                                    opts.wrap,
                                );
                                ("builtin", r, rl, t, None)
                            }
                        },
                    },
                }
            } else if ext == "json" {
                match builtin::render_json(utf, opts.light) {
                    Ok(lines) => {
                        let (r, rl, t) = wrap_spans(lines, width, opts.wrap);
                        ("builtin", r, rl, t, None)
                    }
                    Err(_) => {
                        let (r, rl, t) = wrap_spans(
                            builtin::render_plain(utf, &ext, opts.light),
                            width,
                            opts.wrap,
                        );
                        ("builtin", r, rl, t, None)
                    }
                }
            } else if use_cli {
                match run_bat(&raw, width, opts.light, Some("JSON"), None, opts.wrap) {
                    Ok(bytes) => {
                        let s = String::from_utf8_lossy(&bytes);
                        let (r, rl, t) = ansi_to_rows(&s, width, opts.wrap);
                        ("bat", r, rl, t, None)
                    }
                    Err(_) => {
                        let (r, rl, t) = wrap_spans(
                            builtin::render_plain(utf, &ext, opts.light),
                            width,
                            opts.wrap,
                        );
                        ("builtin", r, rl, t, None)
                    }
                }
            } else {
                let (r, rl, t) = wrap_spans(
                    builtin::render_plain(utf, &ext, opts.light),
                    width,
                    opts.wrap,
                );
                ("builtin", r, rl, t, None)
            }
        }
        "csv" | "tsv" => {
            let delim = if detected_kind == "tsv" { '\t' } else { ',' };
            let (r, rl, t) = wrap_spans(
                builtin::render_csv(utf, delim, width, opts.light),
                width,
                opts.wrap,
            );
            ("table", r, rl, t, None)
        }
        "html" => {
            let note = Some("HTML source preview (no browser/JS execution)".into());
            if use_cli {
                match run_bat(&raw, width, opts.light, Some("HTML"), None, opts.wrap) {
                    Ok(bytes) => {
                        let s = String::from_utf8_lossy(&bytes);
                        let (r, rl, t) = ansi_to_rows(&s, width, opts.wrap);
                        ("bat", r, rl, t, note)
                    }
                    Err(_) => {
                        let (r, rl, t) = wrap_spans(
                            builtin::render_plain(utf, &ext, opts.light),
                            width,
                            opts.wrap,
                        );
                        ("builtin", r, rl, t, note)
                    }
                }
            } else {
                let (r, rl, t) = wrap_spans(
                    builtin::render_plain(utf, &ext, opts.light),
                    width,
                    opts.wrap,
                );
                ("builtin", r, rl, t, note)
            }
        }
        "log" => {
            if use_cli {
                match run_bat(&raw, width, opts.light, Some("log"), None, opts.wrap) {
                    Ok(bytes) => {
                        let s = String::from_utf8_lossy(&bytes);
                        let (r, rl, t) = ansi_to_rows(&s, width, opts.wrap);
                        ("bat", r, rl, t, None)
                    }
                    Err(_) => {
                        let (r, rl, t) =
                            wrap_spans(builtin::render_log(utf, opts.light), width, opts.wrap);
                        ("builtin", r, rl, t, None)
                    }
                }
            } else {
                let (r, rl, t) = wrap_spans(builtin::render_log(utf, opts.light), width, opts.wrap);
                ("builtin", r, rl, t, None)
            }
        }
        "code" | "yaml" | "toml" => {
            if use_cli {
                match run_bat(&raw, width, opts.light, None, Some(&file_name), opts.wrap) {
                    Ok(bytes) => {
                        let s = String::from_utf8_lossy(&bytes);
                        let (r, rl, t) = ansi_to_rows(&s, width, opts.wrap);
                        ("bat", r, rl, t, None)
                    }
                    Err(_) => {
                        let (r, rl, t) = wrap_spans(
                            builtin::render_plain(utf, &ext, opts.light),
                            width,
                            opts.wrap,
                        );
                        (
                            "builtin",
                            r,
                            rl,
                            t,
                            Some("Install bat for full syntax highlighting".into()),
                        )
                    }
                }
            } else {
                let (r, rl, t) = wrap_spans(
                    builtin::render_plain(utf, &ext, opts.light),
                    width,
                    opts.wrap,
                );
                ("builtin", r, rl, t, None)
            }
        }
        _ => {
            if use_cli {
                match run_bat(&raw, width, opts.light, Some("txt"), None, opts.wrap) {
                    Ok(bytes) => {
                        let s = String::from_utf8_lossy(&bytes);
                        let (r, rl, t) = ansi_to_rows(&s, width, opts.wrap);
                        ("bat", r, rl, t, None)
                    }
                    Err(_) => {
                        let (r, rl, t) = wrap_spans(
                            builtin::render_plain(utf, &ext, opts.light),
                            width,
                            opts.wrap,
                        );
                        ("builtin", r, rl, t, None)
                    }
                }
            } else {
                let (r, rl, t) = wrap_spans(
                    builtin::render_plain(utf, &ext, opts.light),
                    width,
                    opts.wrap,
                );
                ("builtin", r, rl, t, None)
            }
        }
    };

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
rex-preview uninstall [OPTIONS]     Remove Rex Preview from Rex and reload\n  \
rex-preview doctor [OPTIONS]        Inspect Rex config and available renderers\n  \
rex-preview tools                   Print detected CLI renderers as JSON\n  \
rex-preview render ABSOLUTE_FILE WIDTH [auto|diff|raw] [masked|reveal] [dark|light] [--line-numbers] [--no-wrap] [--renderer=auto|builtin]\n\n\
Setup options:\n  \
--config PATH          Target Rex init.lua path (default: $REX_CONFIG or ~/.config/rex/init.lua)\n  \
--lua-dir DIR          Source directory containing Lua plugin files\n  \
--binary PATH          Explicit rex-preview binary path recorded in init.lua\n  \
--copy-binary          Copy the rex-preview binary into rex_preview/bin/\n  \
--theme dark|light     Default preview theme (default: dark)\n  \
--no-watch-clicks      Disable automatic terminal.url_clicked listener\n  \
--key SHORTCUT         Bind a shortcut to rex_preview_pick (e.g. cmd+shift+p)\n  \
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
            "--upgrade" | "--force" | "-u" => Ok(()), // setup is always idempotent
            "--copy-binary" => {
                opts.copy_binary = true;
                Ok(())
            }
            "--no-watch-clicks" => {
                opts.watch_clicks = false;
                Ok(())
            }
            "--no-reload" => {
                opts.reload = false;
                Ok(())
            }
            "--config" => next_flag_value(args, &mut i, a).map(|v| opts.config = Some(PathBuf::from(v))),
            "--lua-dir" => next_flag_value(args, &mut i, a).map(|v| opts.lua_dir = Some(PathBuf::from(v))),
            "--binary" => next_flag_value(args, &mut i, a).map(|v| opts.binary = Some(PathBuf::from(v))),
            "--theme" => next_flag_value(args, &mut i, a).and_then(|v| {
                if v == "dark" || v == "light" {
                    opts.theme = v;
                    Ok(())
                } else {
                    Err("--theme must be 'dark' or 'light'".to_owned())
                }
            }),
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
            "--config" => next_flag_value(args, &mut i, a).map(|v| opts.config = Some(PathBuf::from(v))),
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
            "--config" => next_flag_value(args, &mut i, a).map(|v| config = Some(PathBuf::from(v))),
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
    let mut positional: Vec<&str> = Vec::new();
    let mut wrap = true;
    let mut line_numbers = false;
    let mut pref = if env::var("REX_PREVIEW_RENDERER").as_deref() == Ok("builtin") {
        RendererPref::Builtin
    } else {
        RendererPref::Auto
    };

    for arg in &args[4..] {
        match arg.as_str() {
            "--no-wrap" => wrap = false,
            "--wrap" => wrap = true,
            "--line-numbers" => line_numbers = true,
            "--renderer=builtin" => pref = RendererPref::Builtin,
            "--renderer=auto" => pref = RendererPref::Auto,
            s if s.starts_with("--") => {}
            s => positional.push(s),
        }
    }

    let mode = positional.first().copied().unwrap_or("auto");
    let reveal = positional.get(1).copied() == Some("reveal");
    let light = positional.get(2).copied() == Some("light");

    let opts = RenderOpts {
        width,
        mode,
        reveal,
        light,
        wrap,
        line_numbers,
        pref,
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
    fn env_mask_preserves_order_and_comments() {
        let raw = "# App secrets\nTOKEN=super-secret\nexport PORT=3000 # comment\n";
        let s = redact_env(raw, false).unwrap();
        assert!(!s.contains("super-secret"));
        assert!(!s.contains("3000"));
        assert!(s.contains("# App secrets"));
        assert!(s.contains("TOKEN=••••••"));
        assert!(s.contains("export PORT=••••••"));
        assert!(s.find("TOKEN").unwrap() < s.find("PORT").unwrap());
    }

    #[test]
    fn env_reveal_and_fail_closed() {
        assert!(
            redact_env("TOKEN=\"secret value\"\n", true)
                .unwrap()
                .contains("secret value")
        );
        // Invalid syntax must fail closed without returning input
        let err = redact_env("NOT_A_VALID_LINE_SECRET\n", false).unwrap_err();
        assert!(!err.contains("NOT_A_VALID_LINE_SECRET"));
        // Unclosed quote must fail closed
        assert!(redact_env("TOKEN=\"unclosed\n", false).is_err());
    }

    #[test]
    fn env_names() {
        assert!(is_env(Path::new(".env")));
        assert!(is_env(Path::new(".env.local")));
        assert!(!is_env(Path::new("env.txt")));
    }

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
    fn builtin_markdown_table_and_code() {
        let md = "# Title\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n```rust\nfn main() {}\n```\n";
        let rows = builtin::render_markdown(md, 60, false);
        let joined: String = rows
            .iter()
            .map(|r| r.iter().map(|s| s.text.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined.contains("Title"));
        assert!(joined.contains("┌"));
        assert!(joined.contains("fn main() {}"));
    }

    #[test]
    fn builtin_json_and_csv() {
        let j = builtin::render_json(r#"{"name":"rex","ok":true,"n":42}"#, false).unwrap();
        assert!(j.len() >= 4);
        let c = builtin::render_csv("name,score\nAlice,95\nBob,88\n", ',', 60, false);
        let joined: String = c
            .iter()
            .map(|r| r.iter().map(|s| s.text.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined.contains("Alice") && joined.contains("┌") && joined.contains("└"));
    }

    #[test]
    fn file_kind_detection() {
        assert_eq!(file_kind(Path::new("/a/README.md")).0, "markdown");
        assert_eq!(file_kind(Path::new("/a/main.rs")).0, "code");
        assert_eq!(file_kind(Path::new("/a/data.json")).0, "json");
        assert_eq!(file_kind(Path::new("/a/table.csv")).0, "csv");
        assert_eq!(file_kind(Path::new("/a/Makefile")).0, "code");
        assert_eq!(file_kind(Path::new("/a/app.log")).0, "log");
    }

    #[test]
    fn setup_registration_upsert_and_strip_preserves_user_config() {
        let user_cfg = "rex.bind(\"cmd+d\", \"pane.split\", { direction = \"right\" })\n";
        let opts = SetupOptions {
            theme: "light".to_owned(),
            watch_clicks: false,
            key: Some("cmd+shift+p".to_owned()),
            ..SetupOptions::default()
        };
        let block = setup::render_registration_block(&opts, Path::new("/opt/homebrew/bin/rex-preview"));
        assert!(block.contains("binary = \"/opt/homebrew/bin/rex-preview\""));
        assert!(block.contains("theme = \"light\""));
        assert!(block.contains("watch_clicks = false"));
        assert!(block.contains("key = \"cmd+shift+p\""));

        let added = setup::upsert_registration(user_cfg, &block);
        assert!(added.contains("pane.split"));
        assert_eq!(added.matches("require(\"rex_preview\")").count(), 1);

        // Idempotent re-upsert must never duplicate the registration
        let updated = setup::upsert_registration(&added, &block);
        assert_eq!(updated.matches("require(\"rex_preview\")").count(), 1);
        assert_eq!(updated, added);

        // Strip restores original user config cleanly
        let (stripped, removed) = setup::strip_registration(&updated);
        assert!(removed);
        assert_eq!(stripped, user_cfg);

        // Legacy single-line registration is also stripped cleanly
        let legacy = format!("{user_cfg}\n-- rex-preview managed registration\nrequire(\"rex_preview\").setup()\n");
        let (stripped_legacy, removed_legacy) = setup::strip_registration(&legacy);
        assert!(removed_legacy);
        assert_eq!(stripped_legacy, user_cfg);
    }
}
