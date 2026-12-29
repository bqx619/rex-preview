use crate::tools::probe_tools;
use serde::Serialize;
use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const START_MARKER: &str = "-- rex-preview:start";
const END_MARKER: &str = "-- rex-preview:end";
const LEGACY_MARKER: &str = "-- rex-preview managed registration";
const LUA_FILES: &[&str] = &["init.lua", "block.lua", "router.lua", "watch.lua"];

#[derive(Debug, Clone, Copy)]
pub struct FileCategory {
    pub name: &'static str,
    pub renderer: &'static str,
    pub extensions: &'static [&'static str],
    pub summary: &'static str,
}

pub const FILE_CATEGORIES: &[FileCategory] = &[
    FileCategory {
        name: "markdown",
        renderer: "glow",
        extensions: &["md", "markdown", "mdx"],
        summary: "Markdown documents",
    },
    FileCategory {
        name: "diff",
        renderer: "delta",
        extensions: &["diff", "patch"],
        summary: "Unified diffs and patches",
    },
    FileCategory {
        name: "json",
        renderer: "jq / bat",
        extensions: &["json", "jsonc"],
        summary: "JSON and JSONC data",
    },
    FileCategory {
        name: "csv",
        renderer: "xan",
        extensions: &["csv", "tsv"],
        summary: "CSV and TSV tables",
    },
    FileCategory {
        name: "env",
        renderer: "bat",
        extensions: &[".env", ".env.*"],
        summary: "Dotenv configuration files",
    },
    FileCategory {
        name: "html",
        renderer: "bat",
        extensions: &["html", "htm"],
        summary: "HTML source files",
    },
    FileCategory {
        name: "yaml",
        renderer: "bat",
        extensions: &["yaml", "yml"],
        summary: "YAML configuration files",
    },
    FileCategory {
        name: "toml",
        renderer: "bat",
        extensions: &["toml"],
        summary: "TOML configuration files",
    },
    FileCategory {
        name: "log",
        renderer: "bat",
        extensions: &["log"],
        summary: "Log files",
    },
    FileCategory {
        name: "text",
        renderer: "bat",
        extensions: &["txt", "text", "README", "LICENSE", "CHANGELOG"],
        summary: "Plain text documents",
    },
    FileCategory {
        name: "code",
        renderer: "bat",
        extensions: &[
            "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "py", "go", "lua", "sh", "bash", "zsh",
            "fish", "c", "h", "cpp", "cc", "hpp", "java", "kt", "swift", "rb", "php", "sql", "css",
            "scss", "xml", "svg", "vue", "svelte", "zig", "nix", "tf", "proto", "graphql", "ini",
            "conf", "cfg", "Makefile", "Dockerfile",
        ],
        summary: "Source code and config files",
    },
];

#[derive(Debug, Clone)]
pub struct SetupOptions {
    pub config: Option<PathBuf>,
    pub lua_dir: Option<PathBuf>,
    pub binary: Option<PathBuf>,
    pub theme: Option<String>,
    pub watch_clicks: Option<bool>,
    pub key: Option<String>,
    pub screen_key: Option<String>,
    pub copy_binary: bool,
    pub reload: bool,
    pub server: Option<String>,
}

impl Default for SetupOptions {
    fn default() -> Self {
        Self {
            config: None,
            lua_dir: None,
            binary: None,
            theme: None,
            watch_clicks: None,
            key: None,
            screen_key: None,
            copy_binary: false,
            reload: true,
            server: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct UninstallOptions {
    pub config: Option<PathBuf>,
    pub reload: bool,
    pub server: Option<String>,
}

impl Default for UninstallOptions {
    fn default() -> Self {
        Self {
            config: None,
            reload: true,
            server: None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ManagedConfig {
    pub binary: Option<String>,
    pub theme: String,
    pub watch_clicks: bool,
    pub key: Option<String>,
    pub screen_key: Option<String>,
    pub disabled: BTreeSet<String>,
    pub extra_extensions: BTreeSet<String>,
}

impl ManagedConfig {
    fn screen_shortcut(&self) -> Option<&str> {
        let key = self.screen_key.as_deref().unwrap_or("cmd+shift+y");
        (!key.is_empty() && self.key.as_deref() != Some(key)).then_some(key)
    }

    fn with_defaults() -> Self {
        Self {
            binary: None,
            theme: "dark".to_owned(),
            watch_clicks: true,
            key: None,
            screen_key: None,
            disabled: BTreeSet::new(),
            extra_extensions: BTreeSet::new(),
        }
    }
}

pub fn default_config_path() -> Result<PathBuf, String> {
    if let Ok(val) = env::var("REX_CONFIG") {
        if !val.trim().is_empty() {
            return Ok(PathBuf::from(val));
        }
    }
    if let Ok(xdg) = env::var("XDG_CONFIG_HOME") {
        if !xdg.trim().is_empty() {
            return Ok(PathBuf::from(xdg).join("rex").join("init.lua"));
        }
    }
    if let Ok(home) = env::var("HOME") {
        if !home.trim().is_empty() {
            return Ok(PathBuf::from(home)
                .join(".config")
                .join("rex")
                .join("init.lua"));
        }
    }
    Err("Cannot determine Rex config path (set REX_CONFIG or HOME)".to_owned())
}

fn has_all_lua_files(dir: &Path) -> bool {
    LUA_FILES.iter().all(|f| dir.join(f).is_file())
}

pub fn find_lua_dir(explicit: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(d) = explicit {
        if has_all_lua_files(d) {
            return fs::canonicalize(d).map_err(|e| format!("Invalid --lua-dir: {e}"));
        }
        return Err(format!(
            "Lua module files ({}) not found in {}",
            LUA_FILES.join(", "),
            d.display()
        ));
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = env::current_exe() {
        let mut bases = vec![exe.clone()];
        if let Ok(canon) = fs::canonicalize(&exe) {
            if canon != exe {
                bases.push(canon);
            }
        }
        for base in bases {
            if let Some(bin_dir) = base.parent() {
                if let Some(prefix) = bin_dir.parent() {
                    candidates.push(prefix.join("share").join("rex-preview").join("lua"));
                    if let Some(repo) = prefix.parent() {
                        candidates.push(repo.join("lua"));
                    }
                }
                candidates.push(bin_dir.join("lua"));
            }
        }
    }
    candidates.push(PathBuf::from("/opt/homebrew/share/rex-preview/lua"));
    candidates.push(PathBuf::from("/usr/local/share/rex-preview/lua"));
    if let Ok(cwd) = env::current_dir() {
        candidates.push(cwd.join("lua"));
    }

    for cand in &candidates {
        if has_all_lua_files(cand) {
            return Ok(fs::canonicalize(cand).unwrap_or_else(|_| cand.clone()));
        }
    }

    Err("Could not locate Rex Preview Lua files (pass --lua-dir PATH)".to_owned())
}

/// Resolves a stable binary path. When installed via Homebrew Cellar, prefer the
/// stable `<prefix>/opt/rex-preview/bin/rex-preview` or `<prefix>/bin/rex-preview`
/// symlink so `brew upgrade` keeps Rex working without re-running setup.
pub fn resolve_stable_binary(explicit: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(b) = explicit {
        return Ok(fs::canonicalize(b).unwrap_or_else(|_| b.to_path_buf()));
    }
    let exe = env::current_exe().map_err(|e| format!("Cannot resolve executable path: {e}"))?;
    let canon = fs::canonicalize(&exe).unwrap_or(exe);
    let canon_str = canon.to_string_lossy();

    for prefix in ["/opt/homebrew", "/usr/local"] {
        let cellar_prefix = format!("{prefix}/Cellar/rex-preview/");
        if canon_str.starts_with(&cellar_prefix) {
            let opt_bin = PathBuf::from(prefix)
                .join("opt")
                .join("rex-preview")
                .join("bin")
                .join("rex-preview");
            if opt_bin.exists() {
                return Ok(opt_bin);
            }
            let brew_bin = PathBuf::from(prefix).join("bin").join("rex-preview");
            if brew_bin.exists() {
                return Ok(brew_bin);
            }
        }
    }

    Ok(canon)
}

fn lua_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn parse_lua_quoted(raw: &str) -> Option<String> {
    let s = raw.trim().trim_end_matches(',').trim();
    let quote = s.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let mut out = String::new();
    let mut escaped = false;
    for ch in s[1..].chars() {
        if escaped {
            match ch {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                _ => out.push(ch),
            }
            escaped = false;
            continue;
        }
        if ch == '\\' && quote == '"' {
            escaped = true;
            continue;
        }
        if ch == quote {
            return Some(out);
        }
        out.push(ch);
    }
    None
}

fn parse_lua_string_list(raw: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    let mut cur = String::new();
    for ch in raw.chars() {
        if let Some(q) = in_quote {
            if escaped {
                cur.push(ch);
                escaped = false;
            } else if ch == '\\' && q == '"' {
                escaped = true;
            } else if ch == q {
                items.push(std::mem::take(&mut cur));
                in_quote = None;
            } else {
                cur.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            in_quote = Some(ch);
            cur.clear();
        }
    }
    items
}

pub fn normalize_target(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().to_lowercase();
    if trimmed.is_empty() || trimmed.contains(['\0', '\r', '\n', '/', '\\', ' ', '\t']) {
        return Err(format!("Invalid file type or extension: {raw:?}"));
    }
    if trimmed == ".env" || trimmed == "env" || trimmed == ".env.*" {
        return Ok("env".to_owned());
    }
    // Keep dot-prefixed special filenames intact
    if matches!(
        trimmed.as_str(),
        ".gitignore" | ".gitattributes" | ".editorconfig"
    ) {
        return Ok(trimmed);
    }
    let cleaned = trimmed.trim_start_matches('.').to_owned();
    if cleaned.is_empty() {
        return Err(format!("Invalid file type or extension: {raw:?}"));
    }
    Ok(cleaned)
}

pub fn is_builtin_target(target: &str) -> bool {
    if FILE_CATEGORIES.iter().any(|c| c.name == target) {
        return true;
    }
    FILE_CATEGORIES.iter().any(|c| {
        c.extensions
            .iter()
            .any(|e| e.to_lowercase().trim_start_matches('.') == target || e.to_lowercase() == target)
    })
}

pub fn parse_managed_config(content: &str) -> Option<ManagedConfig> {
    let mut in_block = false;
    let mut block_lines: Vec<&str> = Vec::new();
    let mut found_any = false;

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed == START_MARKER {
            in_block = true;
            found_any = true;
            continue;
        }
        if in_block {
            if trimmed == END_MARKER {
                break;
            }
            block_lines.push(line);
            continue;
        }
        if trimmed.starts_with("require(\"rex_preview\")")
            || trimmed.starts_with("require('rex_preview')")
        {
            found_any = true;
            block_lines.push(line);
        }
    }

    if !found_any {
        return None;
    }

    let mut cfg = ManagedConfig::with_defaults();
    let joined = block_lines.join("\n");

    for line in block_lines {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("binary").and_then(|s| s.trim_start().strip_prefix('=')) {
            if let Some(v) = parse_lua_quoted(rest) {
                cfg.binary = Some(v);
            }
        } else if let Some(rest) = t.strip_prefix("theme").and_then(|s| s.trim_start().strip_prefix('=')) {
            if let Some(v) = parse_lua_quoted(rest) {
                cfg.theme = v;
            }
        } else if let Some(rest) = t
            .strip_prefix("watch_clicks")
            .and_then(|s| s.trim_start().strip_prefix('='))
        {
            let v = rest.trim().trim_end_matches(',').trim();
            if v == "false" {
                cfg.watch_clicks = false;
            } else if v == "true" {
                cfg.watch_clicks = true;
            }
        } else if let Some(rest) = t
            .strip_prefix("screen_key")
            .and_then(|s| s.trim_start().strip_prefix('='))
        {
            cfg.screen_key = if rest.trim().trim_end_matches(',').trim() == "false" {
                Some(String::new())
            } else {
                parse_lua_quoted(rest)
            };
        } else if let Some(rest) = t.strip_prefix("key").and_then(|s| s.trim_start().strip_prefix('=')) {
            if let Some(v) = parse_lua_quoted(rest) {
                cfg.key = Some(v);
            }
        }
    }

    // Parse table lists (supports single-line or multi-line `{ ... }`)
    for (field, dest) in [
        ("disabled", &mut cfg.disabled),
        ("extra_extensions", &mut cfg.extra_extensions),
    ] {
        if let Some(idx) = joined.find(field) {
            let after = &joined[idx + field.len()..];
            if let Some(eq) = after.find('=') {
                let rhs = &after[eq + 1..];
                if let (Some(open), Some(close)) = (rhs.find('{'), rhs.find('}')) {
                    if close > open {
                        for item in parse_lua_string_list(&rhs[open + 1..close]) {
                            if let Ok(norm) = normalize_target(&item) {
                                dest.insert(norm);
                            }
                        }
                    }
                }
            }
        }
    }

    Some(cfg)
}

pub fn render_managed_block(cfg: &ManagedConfig, binary_path: &Path) -> String {
    let mut fields = Vec::new();
    fields.push(format!(
        "  binary = {},",
        lua_quote(&binary_path.to_string_lossy())
    ));
    if cfg.theme != "dark" {
        fields.push(format!("  theme = {},", lua_quote(&cfg.theme)));
    }
    if !cfg.watch_clicks {
        fields.push("  watch_clicks = false,".to_owned());
    }
    if let Some(ref key) = cfg.key {
        if !key.is_empty() {
            fields.push(format!("  key = {},", lua_quote(key)));
        }
    }
    if let Some(ref key) = cfg.screen_key {
        if key.is_empty() {
            fields.push("  screen_key = false,".to_owned());
        } else {
            fields.push(format!("  screen_key = {},", lua_quote(key)));
        }
    }
    if !cfg.disabled.is_empty() {
        let list: Vec<String> = cfg.disabled.iter().map(|s| lua_quote(s)).collect();
        fields.push(format!("  disabled = {{ {} }},", list.join(", ")));
    }
    if !cfg.extra_extensions.is_empty() {
        let list: Vec<String> = cfg.extra_extensions.iter().map(|s| lua_quote(s)).collect();
        fields.push(format!("  extra_extensions = {{ {} }},", list.join(", ")));
    }

    format!(
        "{START_MARKER}\nrequire(\"rex_preview\").setup({{\n{}\n}})\n{END_MARKER}\n",
        fields.join("\n")
    )
}

// Setup also refreshes the installed Lua files on upgrade. Only replace
// options the caller supplied, keeping existing bindings and file filters.
pub fn setup_config(opts: &SetupOptions, existing: &str) -> ManagedConfig {
    let mut cfg = parse_managed_config(existing).unwrap_or_else(ManagedConfig::with_defaults);
    if let Some(theme) = &opts.theme {
        cfg.theme.clone_from(theme);
    }
    if let Some(watch) = opts.watch_clicks {
        cfg.watch_clicks = watch;
    }
    if opts.key.is_some() {
        cfg.key.clone_from(&opts.key);
    }
    if opts.screen_key.is_some() {
        cfg.screen_key.clone_from(&opts.screen_key);
    }
    cfg
}

/// Removes managed rex-preview registration blocks (both current marker blocks and
/// legacy single-line registrations) while preserving all other user configuration.
pub fn strip_registration(content: &str) -> (String, bool) {
    let mut out: Vec<&str> = Vec::new();
    let mut in_block = false;
    let mut removed = false;
    let mut skip_next_legacy = false;

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed == START_MARKER {
            in_block = true;
            removed = true;
            continue;
        }
        if in_block {
            if trimmed == END_MARKER {
                in_block = false;
            }
            continue;
        }
        if trimmed == LEGACY_MARKER {
            skip_next_legacy = true;
            removed = true;
            continue;
        }
        if skip_next_legacy {
            skip_next_legacy = false;
            if trimmed.contains("require(\"rex_preview\")")
                || trimmed.contains("require('rex_preview')")
            {
                removed = true;
                continue;
            }
        }
        if trimmed.starts_with("require(\"rex_preview\")")
            || trimmed.starts_with("require('rex_preview')")
        {
            removed = true;
            continue;
        }
        out.push(line);
    }

    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    if out.is_empty() {
        (String::new(), removed)
    } else {
        let mut joined = out.join("\n");
        joined.push('\n');
        (joined, removed)
    }
}

pub fn upsert_registration(existing: &str, block: &str) -> String {
    let (cleaned, _) = strip_registration(existing);
    if cleaned.is_empty() {
        block.to_owned()
    } else {
        format!("{cleaned}\n{block}")
    }
}

fn rex_command(server: Option<&str>) -> Command {
    let mut c = Command::new("rex");
    if let Some(ep) = server {
        c.arg("-S").arg(ep);
    }
    c
}

fn check_rex_config(config_path: &Path) -> Result<(), String> {
    let out = Command::new("rex")
        .arg("config")
        .arg("check")
        .arg(config_path)
        .output()
        .map_err(|e| format!("Failed to run 'rex config check' (is Rex installed?): {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        return Err(format!(
            "rex config check failed:\n{}{}",
            stdout.trim(),
            if stderr.trim().is_empty() {
                String::new()
            } else {
                format!("\n{}", stderr.trim())
            }
        ));
    }
    Ok(())
}

fn reload_rex(server: Option<&str>) -> Result<(), String> {
    let out = rex_command(server)
        .arg("config")
        .arg("reload")
        .output()
        .map_err(|e| format!("Failed to run 'rex config reload': {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(stderr.trim().to_owned());
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("Cannot create {}: {e}", dst.display()))?;
    for entry in fs::read_dir(src).map_err(|e| format!("Cannot read {}: {e}", src.display()))? {
        let entry = entry.map_err(|e| format!("Directory entry error: {e}"))?;
        let ty = entry
            .file_type()
            .map_err(|e| format!("File type error: {e}"))?;
        let target = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)
                .map_err(|e| format!("Cannot copy {}: {e}", target.display()))?;
        }
    }
    Ok(())
}

pub fn run_setup(opts: &SetupOptions) -> Result<(), String> {
    let config_path = match &opts.config {
        Some(p) => p.clone(),
        None => default_config_path()?,
    };
    let config_dir = config_path
        .parent()
        .ok_or_else(|| "Invalid Rex config path".to_owned())?;
    let module_dir = config_dir.join("rex_preview");
    let lua_src = find_lua_dir(opts.lua_dir.as_deref())?;
    let stable_bin = resolve_stable_binary(opts.binary.as_deref())?;

    let rex_ver = Command::new("rex")
        .arg("version")
        .output()
        .map_err(|_| "Rex CLI ('rex') not found on PATH. Install Rex first.".to_owned())?;
    if !rex_ver.status.success() {
        return Err("Failed to run 'rex version'".to_owned());
    }

    fs::create_dir_all(config_dir)
        .map_err(|e| format!("Cannot create {}: {e}", config_dir.display()))?;

    let backup_dir = tempfile::tempdir().map_err(|e| format!("Cannot create backup dir: {e}"))?;
    let had_config = config_path.exists();
    let existing_config = if had_config {
        let content = fs::read_to_string(&config_path)
            .map_err(|e| format!("Cannot read {}: {e}", config_path.display()))?;
        fs::write(backup_dir.path().join("init.lua"), &content)
            .map_err(|e| format!("Cannot back up init.lua: {e}"))?;
        content
    } else {
        String::new()
    };

    let cfg = setup_config(opts, &existing_config);
    let had_module = module_dir.exists();
    if had_module {
        copy_dir_recursive(&module_dir, &backup_dir.path().join("rex_preview"))?;
    }

    let rollback = || {
        if had_config {
            let _ = fs::copy(backup_dir.path().join("init.lua"), &config_path);
        } else {
            let _ = fs::remove_file(&config_path);
        }
        let _ = fs::remove_dir_all(&module_dir);
        if had_module {
            let _ = copy_dir_recursive(&backup_dir.path().join("rex_preview"), &module_dir);
        }
    };

    if module_dir.exists() {
        if let Err(e) = fs::remove_dir_all(&module_dir) {
            rollback();
            return Err(format!("Cannot replace {}: {e}", module_dir.display()));
        }
    }
    if let Err(e) = fs::create_dir_all(&module_dir) {
        rollback();
        return Err(format!("Cannot create {}: {e}", module_dir.display()));
    }

    for file in LUA_FILES {
        let src = lua_src.join(file);
        let dst = module_dir.join(file);
        if let Err(e) = fs::copy(&src, &dst) {
            rollback();
            return Err(format!("Cannot copy {}: {e}", src.display()));
        }
    }

    let configured_bin = if opts.copy_binary {
        let bin_dir = module_dir.join("bin");
        if let Err(e) = fs::create_dir_all(&bin_dir) {
            rollback();
            return Err(format!("Cannot create {}: {e}", bin_dir.display()));
        }
        let dst_bin = bin_dir.join("rex-preview");
        if let Err(e) = fs::copy(&stable_bin, &dst_bin) {
            rollback();
            return Err(format!("Cannot copy binary to {}: {e}", dst_bin.display()));
        }
        dst_bin
    } else {
        stable_bin
    };

    let reg_block = render_managed_block(&cfg, &configured_bin);
    let new_config = upsert_registration(&existing_config, &reg_block);
    if let Err(e) = fs::write(&config_path, &new_config) {
        rollback();
        return Err(format!("Cannot write {}: {e}", config_path.display()));
    }

    if let Err(e) = check_rex_config(&config_path) {
        rollback();
        return Err(format!("{e}\nChanges rolled back."));
    }

    println!("Configured Rex Preview:");
    println!("  Config:  {}", config_path.display());
    println!("  Module:  {}", module_dir.display());
    println!("  Binary:  {}", configured_bin.display());
    println!(
        "  Screen:  {} (Preview Link on Screen)",
        cfg.screen_shortcut().unwrap_or("palette only")
    );
    println!(
        "  Clicks:  {}",
        if cfg.watch_clicks {
            "listening for terminal.url_clicked when sent by the client"
        } else {
            "disabled"
        }
    );

    if opts.reload {
        match reload_rex(opts.server.as_deref()) {
            Ok(()) => println!("  Reload:  ok (Rex server reloaded)"),
            Err(err) => {
                println!("  Reload:  skipped ({err})");
                println!("  Note:    Run 'rex config reload' once your Rex server is running.");
            }
        }
    }

    let tools = probe_tools();
    let missing: Vec<&str> = tools
        .iter()
        .filter(|t| !t.available && t.name != "git")
        .map(|t| t.name)
        .collect();
    if !missing.is_empty() {
        println!();
        println!(
            "Warning: required CLI renderers missing from PATH: {}",
            missing.join(", ")
        );
        println!("Install them with:");
        println!("  brew install glow git-delta bat jq xan");
    }

    println!();
    println!("Quick test inside Rex:");
    println!("  rex block types --json | grep rexpreview");
    println!("  rex do rex_preview_latest");
    println!("  rex do rex_preview_open path=/absolute/path/to/README.md");
    println!("Customize enabled file types:");
    println!("  rex-preview config list");
    println!("  rex-preview config disable html csv");
    println!("To remove Rex Preview from Rex later:");
    println!("  rex-preview uninstall");

    Ok(())
}

pub fn run_uninstall(opts: &UninstallOptions) -> Result<(), String> {
    let config_path = match &opts.config {
        Some(p) => p.clone(),
        None => default_config_path()?,
    };
    let config_dir = config_path
        .parent()
        .ok_or_else(|| "Invalid Rex config path".to_owned())?;
    let module_dir = config_dir.join("rex_preview");

    let had_config = config_path.exists();
    let had_module = module_dir.exists();
    let existing_config = if had_config {
        fs::read_to_string(&config_path)
            .map_err(|e| format!("Cannot read {}: {e}", config_path.display()))?
    } else {
        String::new()
    };

    let (cleaned, had_registration) = strip_registration(&existing_config);
    if !had_registration && !had_module {
        println!(
            "Rex Preview is not configured at {}. Nothing to remove.",
            config_path.display()
        );
        return Ok(());
    }

    let backup_dir = tempfile::tempdir().map_err(|e| format!("Cannot create backup dir: {e}"))?;
    if had_config {
        fs::write(backup_dir.path().join("init.lua"), &existing_config)
            .map_err(|e| format!("Cannot back up init.lua: {e}"))?;
    }
    if had_module {
        copy_dir_recursive(&module_dir, &backup_dir.path().join("rex_preview"))?;
    }

    let rollback = || {
        if had_config {
            let _ = fs::copy(backup_dir.path().join("init.lua"), &config_path);
        }
        let _ = fs::remove_dir_all(&module_dir);
        if had_module {
            let _ = copy_dir_recursive(&backup_dir.path().join("rex_preview"), &module_dir);
        }
    };

    if had_module {
        if let Err(e) = fs::remove_dir_all(&module_dir) {
            rollback();
            return Err(format!("Cannot remove {}: {e}", module_dir.display()));
        }
    }

    let removed_empty_config = had_config && had_registration && cleaned.is_empty();
    if had_config && had_registration {
        if removed_empty_config {
            if let Err(e) = fs::remove_file(&config_path) {
                rollback();
                return Err(format!("Cannot remove empty {}: {e}", config_path.display()));
            }
        } else if let Err(e) = fs::write(&config_path, &cleaned) {
            rollback();
            return Err(format!("Cannot update {}: {e}", config_path.display()));
        }
    }

    if config_path.exists() {
        if let Err(e) = check_rex_config(&config_path) {
            rollback();
            return Err(format!("{e}\nUninstall rolled back."));
        }
    }

    println!("Uninstalled Rex Preview from Rex:");
    if had_registration {
        if removed_empty_config {
            println!("  Config:  removed empty {}", config_path.display());
        } else {
            println!("  Config:  cleaned {}", config_path.display());
        }
    }
    if had_module {
        println!("  Module:  removed {}", module_dir.display());
    }

    if opts.reload {
        match reload_rex(opts.server.as_deref()) {
            Ok(()) => println!("  Reload:  ok (Rex server reloaded)"),
            Err(err) => {
                println!("  Reload:  skipped ({err})");
                println!("  Note:    Run 'rex config reload' once your Rex server is running.");
            }
        }
    }

    Ok(())
}

#[derive(Debug, Clone)]
pub enum ConfigAction {
    List { json: bool },
    Disable(Vec<String>),
    Enable(Vec<String>),
    Reset,
}

#[derive(Debug, Clone)]
pub struct ConfigOptions {
    pub action: ConfigAction,
    pub config: Option<PathBuf>,
    pub reload: bool,
    pub server: Option<String>,
}

#[derive(Debug, Serialize)]
struct CategoryReport {
    name: &'static str,
    enabled: bool,
    renderer: &'static str,
    extensions: &'static [&'static str],
    summary: &'static str,
}

#[derive(Debug, Serialize)]
struct ConfigReport {
    config_path: String,
    configured: bool,
    theme: String,
    watch_clicks: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    key: Option<String>,
    screen_key: Option<String>,
    disabled: Vec<String>,
    extra_extensions: Vec<String>,
    categories: Vec<CategoryReport>,
}

pub fn apply_config_mutation(cfg: &mut ManagedConfig, action: &ConfigAction) -> Result<Vec<String>, String> {
    let mut changes = Vec::new();
    match action {
        ConfigAction::Disable(targets) => {
            if targets.is_empty() {
                return Err("Specify at least one file type or extension to disable (e.g. html, csv, .md)".to_owned());
            }
            for raw in targets {
                let norm = normalize_target(raw)?;
                if cfg.extra_extensions.remove(&norm) {
                    changes.push(format!("removed custom extension .{norm}"));
                } else {
                    cfg.disabled.insert(norm.clone());
                    changes.push(format!("disabled {norm}"));
                }
            }
        }
        ConfigAction::Enable(targets) => {
            if targets.is_empty() {
                return Err("Specify at least one file type or extension to enable (e.g. html, csv, prisma)".to_owned());
            }
            for raw in targets {
                let norm = normalize_target(raw)?;
                let was_disabled = cfg.disabled.remove(&norm);
                if is_builtin_target(&norm) {
                    if was_disabled {
                        changes.push(format!("enabled {norm}"));
                    } else {
                        changes.push(format!("{norm} (already enabled)"));
                    }
                } else {
                    cfg.extra_extensions.insert(norm.clone());
                    changes.push(format!("enabled custom extension .{norm}"));
                }
            }
        }
        ConfigAction::Reset => {
            cfg.disabled.clear();
            cfg.extra_extensions.clear();
            changes.push("reset all file types to default (all built-in types enabled)".to_owned());
        }
        ConfigAction::List { .. } => {}
    }
    Ok(changes)
}

pub fn run_config(opts: &ConfigOptions) -> Result<(), String> {
    let config_path = match &opts.config {
        Some(p) => p.clone(),
        None => default_config_path()?,
    };
    let existing = fs::read_to_string(&config_path).unwrap_or_default();
    let parsed = parse_managed_config(&existing);

    if let ConfigAction::List { json } = &opts.action {
        let cfg = parsed.clone().unwrap_or_else(ManagedConfig::with_defaults);
        let categories: Vec<CategoryReport> = FILE_CATEGORIES
            .iter()
            .map(|c| CategoryReport {
                name: c.name,
                enabled: !cfg.disabled.contains(c.name),
                renderer: c.renderer,
                extensions: c.extensions,
                summary: c.summary,
            })
            .collect();
        let report = ConfigReport {
            config_path: config_path.display().to_string(),
            configured: parsed.is_some(),
            theme: cfg.theme.clone(),
            watch_clicks: cfg.watch_clicks,
            key: cfg.key.clone(),
            screen_key: cfg.screen_shortcut().map(str::to_owned),
            disabled: cfg.disabled.iter().cloned().collect(),
            extra_extensions: cfg.extra_extensions.iter().cloned().collect(),
            categories,
        };
        if *json {
            println!("{}", serde_json::to_string_pretty(&report).unwrap());
        } else {
            println!("Rex Preview configuration ({}):", report.config_path);
            if !report.configured {
                println!("  Status:       not configured (run 'rex-preview setup' first)");
            } else {
                println!("  Theme:        {}", report.theme);
                println!(
                    "  Screen key:   {}",
                    report.screen_key.as_deref().unwrap_or("disabled")
                );
                println!(
                    "  Click events: {}",
                    if report.watch_clicks { "enabled" } else { "disabled" }
                );
                if let Some(ref k) = report.key {
                    println!("  Directory key: {k}");
                }
            }
            println!();
            println!("File categories (disabled types fall back to Rex default):");
            for c in &report.categories {
                let mark = if c.enabled { "on " } else { "off" };
                let exts = if c.extensions.len() > 6 {
                    format!(
                        "{}, ... (+{})",
                        c.extensions[..5].join(", "),
                        c.extensions.len() - 5
                    )
                } else {
                    c.extensions.join(", ")
                };
                println!(
                    "  [{mark}] {:<10} {:<10} {}",
                    c.name, c.renderer, exts
                );
            }
            if !report.disabled.is_empty() {
                println!();
                println!("Disabled entries:   {}", report.disabled.join(", "));
            }
            if !report.extra_extensions.is_empty() {
                println!();
                println!("Extra extensions:   {}", report.extra_extensions.join(", "));
            }
            println!();
            println!("Examples:");
            println!("  rex-preview config disable html csv      # fall back to Rex default for HTML & CSV");
            println!("  rex-preview config disable .rs           # disable only .rs files");
            println!("  rex-preview config enable html prisma    # re-enable HTML and add .prisma");
            println!("  rex-preview config reset                 # restore all default file types");
        }
        return Ok(());
    }

    let mut cfg = parsed.ok_or_else(|| {
        format!(
            "Rex Preview is not configured at {}. Run 'rex-preview setup' first.",
            config_path.display()
        )
    })?;

    let changes = apply_config_mutation(&mut cfg, &opts.action)?;
    let binary_path = match &cfg.binary {
        Some(b) => PathBuf::from(b),
        None => resolve_stable_binary(None)?,
    };

    let backup = existing.clone();
    let new_block = render_managed_block(&cfg, &binary_path);
    let new_config = upsert_registration(&existing, &new_block);

    fs::write(&config_path, &new_config)
        .map_err(|e| format!("Cannot write {}: {e}", config_path.display()))?;

    if let Err(e) = check_rex_config(&config_path) {
        let _ = fs::write(&config_path, &backup);
        return Err(format!("{e}\nChanges rolled back."));
    }

    println!("Updated Rex Preview configuration ({}):", config_path.display());
    for ch in changes {
        println!("  - {ch}");
    }
    if cfg.disabled.is_empty() {
        println!("  Disabled: none (all built-in types active)");
    } else {
        println!(
            "  Disabled: {} (handled by Rex default)",
            cfg.disabled.iter().cloned().collect::<Vec<_>>().join(", ")
        );
    }

    if opts.reload {
        match reload_rex(opts.server.as_deref()) {
            Ok(()) => println!("  Reload:   ok (Rex server reloaded)"),
            Err(err) => {
                println!("  Reload:   skipped ({err})");
                println!("  Note:     Run 'rex config reload' once your Rex server is running.");
            }
        }
    }

    Ok(())
}

pub fn run_doctor(config: Option<&Path>, _server: Option<&str>) -> Result<(), String> {
    let config_path = match config {
        Some(p) => p.to_path_buf(),
        None => default_config_path()?,
    };
    let module_dir = config_path
        .parent()
        .map(|d| d.join("rex_preview"))
        .unwrap_or_else(|| PathBuf::from("rex_preview"));

    println!("rex-preview {}", env!("CARGO_PKG_VERSION"));
    if let Ok(bin) = resolve_stable_binary(None) {
        println!("  Binary:       {}", bin.display());
    }
    match find_lua_dir(None) {
        Ok(d) => println!("  Lua source:   {}", d.display()),
        Err(e) => println!("  Lua source:   not found ({e})"),
    }
    println!("  Rex config:   {}", config_path.display());
    let existing = fs::read_to_string(&config_path).unwrap_or_default();
    let parsed = parse_managed_config(&existing);
    println!("  Registered:   {}", if parsed.is_some() { "yes" } else { "no" });
    if let Some(ref cfg) = parsed {
        if !cfg.disabled.is_empty() {
            println!(
                "  Disabled:     {}",
                cfg.disabled.iter().cloned().collect::<Vec<_>>().join(", ")
            );
        }
        if !cfg.extra_extensions.is_empty() {
            println!(
                "  Extra ext:    {}",
                cfg.extra_extensions
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    }
    println!(
        "  Module dir:   {} ({})",
        module_dir.display(),
        if has_all_lua_files(&module_dir) {
            "complete"
        } else if module_dir.exists() {
            "incomplete"
        } else {
            "not installed"
        }
    );

    match Command::new("rex").arg("version").output() {
        Ok(out) if out.status.success() => {
            let v = String::from_utf8_lossy(&out.stdout);
            println!("  Rex CLI:      {}", v.lines().next().unwrap_or("ok").trim());
        }
        _ => println!("  Rex CLI:      not found on PATH"),
    }

    println!();
    println!("Renderers:");
    for t in probe_tools() {
        if t.available {
            println!(
                "  [ok] {:<6} {}",
                t.name,
                t.version.as_deref().unwrap_or("available")
            );
        } else {
            println!("  [!!] {:<6} missing (install via Homebrew)", t.name);
        }
    }
    Ok(())
}
