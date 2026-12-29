use crate::ansi::sanitize;
use std::path::Path;

pub fn is_env(path: &Path) -> bool {
    let name = path.file_name().and_then(|x| x.to_str()).unwrap_or("");
    name == ".env" || name.starts_with(".env.")
}

fn is_valid_key(k: &str) -> bool {
    let mut chars = k.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Read-only parser and redactor for `.env` files.
/// Never loads environment variables, performs shell expansion, or executes commands.
/// Preserves comments, blank lines, and original key order while failing closed on
/// malformed lines so secrets can never leak when unparseable.
pub fn redact_env(raw: &str, reveal: bool) -> Result<String, String> {
    // Also validate single-line dotenv syntax strictly; handle `export KEY=VALUE`,
    // comments, blank lines, and quoted values safely without ever leaking unparsed text.
    let mut out = String::new();
    let mut lines = raw.lines().peekable();
    let mut saw_entry = false;

    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            out.push_str(&sanitize(line));
            out.push('\n');
            continue;
        }

        let body = trimmed
            .strip_prefix("export ")
            .or_else(|| trimmed.strip_prefix("export\t"))
            .map(str::trim_start)
            .unwrap_or(trimmed);

        let Some((raw_key, raw_val)) = body.split_once('=') else {
            return Err("Invalid .env syntax; values hidden".to_owned());
        };
        let key = raw_key.trim();
        if !is_valid_key(key) {
            return Err("Invalid .env syntax; values hidden".to_owned());
        }

        let val_trimmed = raw_val.trim_start();
        let value = if val_trimmed.starts_with('"') || val_trimmed.starts_with('\'') {
            let quote = val_trimmed.chars().next().unwrap();
            let mut acc = String::new();
            let mut rest = &val_trimmed[1..];
            let mut closed = false;
            loop {
                let mut escaped = false;
                let mut chars = rest.char_indices();
                while let Some((idx, ch)) = chars.next() {
                    if quote == '"' && !escaped && ch == '\\' {
                        escaped = true;
                        continue;
                    }
                    if !escaped && ch == quote {
                        let trailing = rest[idx + ch.len_utf8()..].trim();
                        if !trailing.is_empty() && !trailing.starts_with('#') {
                            return Err("Invalid .env syntax; values hidden".to_owned());
                        }
                        closed = true;
                        break;
                    }
                    if escaped {
                        match ch {
                            'n' => acc.push('\n'),
                            'r' => acc.push('\r'),
                            't' => acc.push('\t'),
                            _ => acc.push(ch),
                        }
                        escaped = false;
                    } else {
                        acc.push(ch);
                    }
                }
                if closed {
                    break;
                }
                let Some(next_line) = lines.next() else {
                    return Err("Invalid .env syntax; values hidden".to_owned());
                };
                acc.push('\n');
                rest = next_line;
            }
            acc
        } else {
            // Unquoted value: strip trailing inline comment (` # ...`) if present.
            let unquoted = match val_trimmed.find(" #") {
                Some(idx) => val_trimmed[..idx].trim_end(),
                None => val_trimmed.trim_end(),
            };
            unquoted.to_owned()
        };

        saw_entry = true;
        let prefix = if trimmed.starts_with("export ") || trimmed.starts_with("export\t") {
            "export "
        } else {
            ""
        };

        if reveal {
            let clean_val = sanitize(&value).replace('\n', "\\n");
            out.push_str(&format!("{prefix}{key}={clean_val}\n"));
        } else {
            out.push_str(&format!("{prefix}{key}=••••••\n"));
        }
    }

    // If file had non-empty content with no comments and no valid entries, double-check via dotenv_parser.
    if !saw_entry && !raw.trim().is_empty() && !raw.lines().all(|l| {
        let t = l.trim();
        t.is_empty() || t.starts_with('#')
    }) {
        dotenv_parser::parse_dotenv(raw)
            .map_err(|_| "Invalid .env syntax; values hidden".to_owned())?;
    }

    Ok(out)
}
