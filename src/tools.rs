use serde::Serialize;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub const LIMIT: usize = 2 * 1024 * 1024;

#[derive(Debug)]
pub enum ExecError {
    NotFound(String),
    Failed {
        program: String,
        stderr: String,
    },
    OutputTooLarge,
}

impl ExecError {
    pub fn message(&self) -> String {
        match self {
            Self::NotFound(p) => {
                let brew_pkg = match p.as_str() {
                    "glow" => Some("glow"),
                    "delta" => Some("git-delta"),
                    "bat" => Some("bat"),
                    "jq" => Some("jq"),
                    "xan" => Some("xan"),
                    _ => None,
                };
                if let Some(pkg) = brew_pkg {
                    format!("{p} is not installed (run: brew install {pkg})")
                } else {
                    format!("{p} is not installed")
                }
            }
            Self::Failed { program, stderr } => {
                let detail = stderr.trim();
                if detail.is_empty() {
                    format!("{program} failed")
                } else {
                    format!("{program} failed: {detail}")
                }
            }
            Self::OutputTooLarge => "Rendered output too large".to_owned(),
        }
    }
}

pub fn run(
    program: &str,
    args: &[&str],
    input: &[u8],
    dir: Option<&Path>,
) -> Result<Vec<u8>, ExecError> {
    let mut c = Command::new(program);
    c.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(d) = dir {
        c.current_dir(d);
    }
    c.env_remove("NO_COLOR")
        .env("CLICOLOR_FORCE", "1")
        .env("TERM", "xterm-256color");
    c.env("BAT_CONFIG_PATH", "/dev/null")
        .env_remove("BAT_CONFIG_DIR");
    // Never use a user's configured pager or shell; do not allow repository diff drivers.
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_EXTERNAL_DIFF",
        "GIT_DIFF_OPTS",
        "GIT_CONFIG_PARAMETERS",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_GLOBAL",
        "GIT_CONFIG_SYSTEM",
        "GIT_PAGER",
        "PAGER",
        "DELTA_PAGER",
        "GLOW_CONFIG",
        "XAN_VIEW_ARGS",
    ] {
        c.env_remove(key);
    }
    c.env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_COUNT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0");

    let mut child = c.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            ExecError::NotFound(program.to_owned())
        } else {
            ExecError::Failed {
                program: program.to_owned(),
                stderr: e.to_string(),
            }
        }
    })?;

    if let Some(mut stdin) = child.stdin.take() {
        let data = input.to_vec();
        std::thread::spawn(move || {
            let _ = stdin.write_all(&data);
        });
    }

    let stderr_handle = child.stderr.take().map(|mut err| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = err.by_ref().take(8192).read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        })
    });

    // Cap stdout before allocating arbitrary amounts.
    let mut out = Vec::new();
    let mut stdout = child.stdout.take().ok_or_else(|| ExecError::Failed {
        program: program.to_owned(),
        stderr: "missing stdout".to_owned(),
    })?;
    stdout
        .by_ref()
        .take((LIMIT * 4 + 1) as u64)
        .read_to_end(&mut out)
        .map_err(|_| ExecError::Failed {
            program: program.to_owned(),
            stderr: "renderer read failed".to_owned(),
        })?;
    if out.len() > LIMIT * 4 {
        let _ = child.kill();
        let _ = child.wait();
        return Err(ExecError::OutputTooLarge);
    }
    let status = child.wait().map_err(|_| ExecError::Failed {
        program: program.to_owned(),
        stderr: "wait failed".to_owned(),
    })?;
    let stderr = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    if !status.success()
        && !(program == "git" && args.contains(&"--no-index") && status.code() == Some(1))
    {
        return Err(ExecError::Failed {
            program: program.to_owned(),
            stderr,
        });
    }
    Ok(out)
}

/// Runs glow across versions (v3 supports `--images=false`, v2 does not).
pub fn run_glow(raw: &[u8], width: usize, light: bool) -> Result<Vec<u8>, ExecError> {
    let sw = width.to_string();
    let theme = if light { "light" } else { "dark" };
    let res = run(
        "glow",
        &[
            "--images=false",
            "--config",
            "/dev/null",
            "-s",
            theme,
            "-w",
            &sw,
            "-",
        ],
        raw,
        None,
    );
    match res {
        Ok(out) => Ok(out),
        Err(ExecError::Failed { ref stderr, .. })
            if stderr.contains("unknown flag") || stderr.contains("flag provided but not defined") =>
        {
            run("glow", &["-s", theme, "-w", &sw, "-"], raw, None)
        }
        Err(e) => Err(e),
    }
}

/// Runs bat with safe options and theme matching light/dark mode.
pub fn run_bat(
    raw: &[u8],
    width: usize,
    light: bool,
    language: Option<&str>,
    file_name: Option<&str>,
    wrap: bool,
) -> Result<Vec<u8>, ExecError> {
    let sw = width.to_string();
    let theme = if light { "OneHalfLight" } else { "OneHalfDark" };
    let wrap_mode = if wrap { "character" } else { "never" };
    let mut args = vec![
        "--plain",
        "--paging=never",
        "--color=always",
        "--theme",
        theme,
        "--wrap",
        wrap_mode,
        "--terminal-width",
        &sw,
    ];
    let lang_arg;
    if let Some(lang) = language {
        lang_arg = format!("--language={lang}");
        args.push(&lang_arg);
    }
    if let Some(name) = file_name {
        args.push("--file-name");
        args.push(name);
    }
    args.push("-");
    run("bat", &args, raw, None)
}

/// Runs git-delta for unified diffs.
pub fn run_delta(raw: &[u8], width: usize, light: bool, line_numbers: bool) -> Result<Vec<u8>, ExecError> {
    let sw = width.to_string();
    let flag = if light { "--light" } else { "--dark" };
    let mut args = vec![
        "--no-gitconfig",
        "--paging=never",
        "--width",
        &sw,
        flag,
    ];
    if line_numbers {
        args.push("--line-numbers");
    } else {
        args.push("--color-only");
    }
    run("delta", &args, raw, None)
}

/// Runs jq with ANSI color output for JSON files.
pub fn run_jq(raw: &[u8]) -> Result<Vec<u8>, ExecError> {
    run("jq", &["-C", "."], raw, None)
}

/// Runs xan (`medialab/xan`) to render CSV/TSV as a colored Unicode table.
pub fn run_xan(raw: &[u8], width: usize, tsv: bool) -> Result<Vec<u8>, ExecError> {
    let sw = width.to_string();
    let mut args = vec![
        "view",
        "--ignore-env",
        "--no-pager",
        "--color",
        "always",
        "--cols",
        &sw,
        "-A",
    ];
    if tsv {
        args.push("-d");
        args.push("\t");
    }
    run("xan", &args, raw, None)
}

/// Computes a safe read-only diff between `HEAD:<rel>` and the local file contents.
/// Never invokes repository external diff drivers or textconv filters.
pub fn git_diff(path: &Path, raw: &[u8]) -> Result<Vec<u8>, String> {
    let parent = path.parent().ok_or("No parent directory")?;
    let root_bytes = run(
        "git",
        &["--no-pager", "rev-parse", "--show-toplevel"],
        b"",
        Some(parent),
    )
    .map_err(|_| "File is not inside a Git repository".to_owned())?;
    let raw_root = PathBuf::from(String::from_utf8_lossy(&root_bytes).trim());
    // Canonicalize BOTH root and file so macOS /var -> /private/var symlinks match.
    let root = fs::canonicalize(&raw_root).unwrap_or(raw_root);
    let file = fs::canonicalize(path).map_err(|_| "Cannot resolve file".to_owned())?;
    let rel = file
        .strip_prefix(&root)
        .map_err(|_| "File outside repository".to_owned())?
        .to_str()
        .ok_or("Non UTF-8 path")?;

    let tracked = run(
        "git",
        &[
            "--no-pager",
            "--literal-pathspecs",
            "ls-tree",
            "-z",
            "--name-only",
            "HEAD",
            "--",
            rel,
        ],
        b"",
        Some(&root),
    )
    .unwrap_or_default();

    let old = if tracked.is_empty() {
        Vec::new()
    } else {
        let oid = format!("HEAD:{rel}");
        run(
            "git",
            &["--no-pager", "cat-file", "blob", &oid],
            b"",
            Some(&root),
        )
        .map_err(|e| e.message())?
    };

    if old == raw && !tracked.is_empty() {
        return Ok(Vec::new());
    }

    let tmp = tempfile::tempdir().map_err(|_| "Cannot prepare diff")?;
    fs::write(tmp.path().join("before"), &old).map_err(|_| "Cannot prepare diff")?;
    fs::write(tmp.path().join("after"), raw).map_err(|_| "Cannot prepare diff")?;
    run(
        "git",
        &[
            "--no-pager",
            "diff",
            "--no-index",
            "--no-ext-diff",
            "--no-textconv",
            "--",
            "before",
            "after",
        ],
        b"",
        Some(tmp.path()),
    )
    .map_err(|e| e.message())
}

#[derive(Debug, Serialize)]
pub struct ToolStatus {
    pub name: &'static str,
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

pub fn probe_tools() -> Vec<ToolStatus> {
    let specs: &[(&str, &[&str])] = &[
        ("glow", &["--version"]),
        ("delta", &["--version"]),
        ("bat", &["--version"]),
        ("jq", &["--version"]),
        ("xan", &["--version"]),
        ("git", &["--version"]),
    ];
    specs
        .iter()
        .map(|(name, args)| match run(name, args, b"", None) {
            Ok(out) => {
                let first = String::from_utf8_lossy(&out)
                    .lines()
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_owned();
                ToolStatus {
                    name,
                    available: true,
                    version: if first.is_empty() { None } else { Some(first) },
                }
            }
            Err(_) => ToolStatus {
                name,
                available: false,
                version: None,
            },
        })
        .collect()
}
