use crate::tools::probe_tools;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const START_MARKER: &str = "-- rex-preview:start";
const END_MARKER: &str = "-- rex-preview:end";
const LEGACY_MARKER: &str = "-- rex-preview managed registration";
const LUA_FILES: &[&str] = &["init.lua", "block.lua", "router.lua", "watch.lua"];

#[derive(Debug, Clone)]
pub struct SetupOptions {
    pub config: Option<PathBuf>,
    pub lua_dir: Option<PathBuf>,
    pub binary: Option<PathBuf>,
    pub theme: String,
    pub watch_clicks: bool,
    pub key: Option<String>,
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
            theme: "dark".to_owned(),
            watch_clicks: true,
            key: None,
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
                    // Homebrew pkgshare & release tarball layout: <prefix>/share/rex-preview/lua
                    candidates.push(prefix.join("share").join("rex-preview").join("lua"));
                    // Source checkout layout: <repo>/target/release/rex-preview -> <repo>/lua
                    if let Some(repo) = prefix.parent() {
                        candidates.push(repo.join("lua"));
                    }
                }
                candidates.push(bin_dir.join("lua"));
            }
        }
    }
    // Standard Homebrew prefix locations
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

pub fn render_registration_block(opts: &SetupOptions, binary_path: &Path) -> String {
    let mut fields = Vec::new();
    fields.push(format!("  binary = {},", lua_quote(&binary_path.to_string_lossy())));
    if opts.theme != "dark" {
        fields.push(format!("  theme = {},", lua_quote(&opts.theme)));
    }
    if !opts.watch_clicks {
        fields.push("  watch_clicks = false,".to_owned());
    }
    if let Some(ref key) = opts.key {
        if !key.is_empty() {
            fields.push(format!("  key = {},", lua_quote(key)));
        }
    }

    format!(
        "{START_MARKER}\nrequire(\"rex_preview\").setup({{\n{}\n}})\n{END_MARKER}\n",
        fields.join("\n")
    )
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

    // Trim excessive trailing blank lines introduced when removing the block.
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

    // Verify `rex` CLI is installed before touching user config.
    let rex_ver = Command::new("rex")
        .arg("version")
        .output()
        .map_err(|_| "Rex CLI ('rex') not found on PATH. Install Rex first.".to_owned())?;
    if !rex_ver.status.success() {
        return Err("Failed to run 'rex version'".to_owned());
    }

    fs::create_dir_all(config_dir)
        .map_err(|e| format!("Cannot create {}: {e}", config_dir.display()))?;

    // Snapshot existing config and module directory for atomic rollback on failure.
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

    // Install Lua modules cleanly into <config_dir>/rex_preview/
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

    let reg_block = render_registration_block(opts, &configured_bin);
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
        "  Clicks:  {}",
        if opts.watch_clicks {
            "enabled (auto terminal.url_clicked listener)"
        } else {
            "disabled (manual Command Palette / CLI only)"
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

    // Show renderer availability summary
    let tools = probe_tools();
    let missing: Vec<&str> = tools
        .iter()
        .filter(|t| !t.available && t.name != "git")
        .map(|t| t.name)
        .collect();
    if !missing.is_empty() {
        println!();
        println!(
            "Optional CLI renderers not found on PATH: {}",
            missing.join(", ")
        );
        println!("Built-in renderers work out of the box. For enhanced output:");
        println!("  brew install glow git-delta bat jq");
    }

    println!();
    println!("Quick test inside Rex:");
    println!("  rex block types --json | grep rexpreview");
    println!("  rex do rex_preview_open path=/absolute/path/to/README.md");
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

    // Validate remaining user config when init.lua still exists.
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
    let registered = fs::read_to_string(&config_path)
        .ok()
        .map(|s| {
            s.contains("require(\"rex_preview\")") || s.contains("require('rex_preview')")
        })
        .unwrap_or(false);
    println!("  Registered:   {}", if registered { "yes" } else { "no" });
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
            println!("  [--] {:<6} not installed (built-in fallback active)", t.name);
        }
    }
    Ok(())
}
