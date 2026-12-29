use crate::ansi::{Ink, Span};
use serde_json::Value;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy)]
pub struct Palette {
    pub heading: &'static str,
    pub subheading: &'static str,
    pub accent: &'static str,
    pub key: &'static str,
    pub string: &'static str,
    pub number: &'static str,
    pub keyword: &'static str,
    pub comment: &'static str,
    pub added: &'static str,
    pub removed: &'static str,
    pub hunk: &'static str,
    pub warn: &'static str,
    pub error: &'static str,
    pub code_fg: &'static str,
    pub code_bg: &'static str,
    pub border: &'static str,
}

pub fn palette(light: bool) -> Palette {
    if light {
        Palette {
            heading: "#0f4c81",
            subheading: "#1d4ed8",
            accent: "#0f766e",
            key: "#0369a1",
            string: "#15803d",
            number: "#b45309",
            keyword: "#7e22ce",
            comment: "#6b7280",
            added: "#15803d",
            removed: "#b91c1c",
            hunk: "#0369a1",
            warn: "#b45309",
            error: "#b91c1c",
            code_fg: "#9a3412",
            code_bg: "#f1f5f9",
            border: "#94a3b8",
        }
    } else {
        Palette {
            heading: "#7dd3fc",
            subheading: "#93c5fd",
            accent: "#5eead4",
            key: "#38bdf8",
            string: "#86efac",
            number: "#fcd34d",
            keyword: "#c4b5fd",
            comment: "#94a3b8",
            added: "#4ade80",
            removed: "#f87171",
            hunk: "#38bdf8",
            warn: "#fbbf24",
            error: "#f87171",
            code_fg: "#fdba74",
            code_bg: "#1e293b",
            border: "#64748b",
        }
    }
}

fn parse_inline_md(text: &str, p: Palette) -> Vec<Span> {
    let mut spans = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let mut buf = String::new();

    let flush = |buf: &mut String, spans: &mut Vec<Span>| {
        if !buf.is_empty() {
            spans.push(Span::plain(std::mem::take(buf)));
        }
    };

    while i < chars.len() {
        // Inline code: `...`
        if chars[i] == '`' {
            if let Some(end) = chars[i + 1..].iter().position(|&c| c == '`') {
                flush(&mut buf, &mut spans);
                let code: String = chars[i + 1..i + 1 + end].iter().collect();
                spans.push(Span::styled(
                    format!(" {code} "),
                    Ink::fg(p.code_fg).bg(p.code_bg),
                ));
                i += end + 2;
                continue;
            }
        }
        // Bold: **...**
        if i + 1 < chars.len() && chars[i] == '*' && chars[i + 1] == '*' {
            if let Some(rel) = (i + 2..chars.len().saturating_sub(1))
                .find(|&j| chars[j] == '*' && chars[j + 1] == '*')
            {
                flush(&mut buf, &mut spans);
                let inner: String = chars[i + 2..rel].iter().collect();
                spans.push(Span::styled(inner, Ink::default().bold()));
                i = rel + 2;
                continue;
            }
        }
        // Link: [label](url)
        if chars[i] == '[' {
            if let Some(close_br) = chars[i + 1..].iter().position(|&c| c == ']') {
                let after = i + 1 + close_br + 1;
                if after < chars.len() && chars[after] == '(' {
                    if let Some(close_par) = chars[after + 1..].iter().position(|&c| c == ')') {
                        flush(&mut buf, &mut spans);
                        let label: String = chars[i + 1..i + 1 + close_br].iter().collect();
                        let url: String = chars[after + 1..after + 1 + close_par].iter().collect();
                        spans.push(Span::styled(label, Ink::fg(p.accent).underline()));
                        if !url.is_empty() {
                            spans.push(Span::styled(format!(" ({url})"), Ink::fg(p.comment).dim()));
                        }
                        i = after + 1 + close_par + 1;
                        continue;
                    }
                }
            }
        }
        buf.push(chars[i]);
        i += 1;
    }
    flush(&mut buf, &mut spans);
    if spans.is_empty() {
        spans.push(Span::plain(""));
    }
    spans
}

fn is_md_table_sep(line: &str) -> bool {
    let t = line.trim();
    t.contains('|')
        && t.chars()
            .all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
        && t.contains('-')
}

fn split_md_table_row(line: &str) -> Vec<String> {
    let trimmed = line.trim().trim_start_matches('|').trim_end_matches('|');
    trimmed
        .split('|')
        .map(|cell| cell.trim().to_owned())
        .collect()
}

pub fn render_markdown(raw: &str, width: usize, light: bool) -> Vec<Vec<Span>> {
    let p = palette(light);
    let mut out: Vec<Vec<Span>> = Vec::new();
    let lines: Vec<&str> = raw.lines().collect();
    let mut i = 0usize;
    let mut in_code = false;
    let mut code_lang = String::new();

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();

        if trimmed.starts_with("```") {
            if !in_code {
                in_code = true;
                code_lang = trimmed.trim_start_matches('`').trim().to_owned();
                let label = if code_lang.is_empty() {
                    "─── code ".to_owned()
                } else {
                    format!("─── {code_lang} ")
                };
                let fill = "─".repeat(width.saturating_sub(label.width() + 2).min(60));
                out.push(vec![Span::styled(
                    format!("┌{label}{fill}"),
                    Ink::fg(p.border).dim(),
                )]);
            } else {
                in_code = false;
                code_lang.clear();
                let fill = "─".repeat(width.saturating_sub(3).min(60));
                out.push(vec![Span::styled(
                    format!("└{fill}"),
                    Ink::fg(p.border).dim(),
                )]);
            }
            i += 1;
            continue;
        }

        if in_code {
            out.push(vec![
                Span::styled("│ ", Ink::fg(p.border).dim()),
                Span::styled(line, Ink::fg(p.code_fg)),
            ]);
            i += 1;
            continue;
        }

        // Markdown table block
        if trimmed.contains('|') && i + 1 < lines.len() && is_md_table_sep(lines[i + 1]) {
            let mut table_rows = vec![split_md_table_row(line)];
            i += 2;
            while i < lines.len() {
                let t = lines[i].trim();
                if t.is_empty() || !t.contains('|') {
                    break;
                }
                table_rows.push(split_md_table_row(lines[i]));
                i += 1;
            }
            out.extend(format_table(&table_rows, width, p));
            continue;
        }

        if let Some(rest) = trimmed.strip_prefix("# ") {
            out.push(vec![Span::styled(rest, Ink::fg(p.heading).bold())]);
            let rule_len = rest.width().clamp(6, width.saturating_sub(2));
            out.push(vec![Span::styled(
                "═".repeat(rule_len),
                Ink::fg(p.heading).dim(),
            )]);
        } else if let Some(rest) = trimmed.strip_prefix("## ") {
            out.push(vec![Span::styled(rest, Ink::fg(p.subheading).bold())]);
            let rule_len = rest.width().clamp(4, width.saturating_sub(2));
            out.push(vec![Span::styled(
                "─".repeat(rule_len),
                Ink::fg(p.border).dim(),
            )]);
        } else if let Some(rest) = trimmed
            .strip_prefix("### ")
            .or_else(|| trimmed.strip_prefix("#### "))
            .or_else(|| trimmed.strip_prefix("##### "))
        {
            out.push(vec![Span::styled(rest, Ink::fg(p.accent).bold())]);
        } else if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            out.push(vec![Span::styled(
                "─".repeat(width.saturating_sub(2).min(80)),
                Ink::fg(p.border).dim(),
            )]);
        } else if let Some(rest) = trimmed.strip_prefix("> ") {
            let mut row = vec![Span::styled("┃ ", Ink::fg(p.accent).dim())];
            for mut sp in parse_inline_md(rest, p) {
                sp.style.italic = true;
                if sp.style.fg.is_none() {
                    sp.style.fg = Some(p.comment.to_owned());
                }
                row.push(sp);
            }
            out.push(row);
        } else if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
        {
            let indent_len = line.len() - line.trim_start().len();
            let indent = " ".repeat(indent_len);
            let mut row = vec![Span::styled(format!("{indent}• "), Ink::fg(p.accent).bold())];
            row.extend(parse_inline_md(rest, p));
            out.push(row);
        } else {
            out.push(parse_inline_md(line, p));
        }
        i += 1;
    }

    if out.is_empty() {
        out.push(vec![Span::plain("")]);
    }
    out
}

pub fn render_diff(raw: &str, light: bool) -> Vec<Vec<Span>> {
    let p = palette(light);
    let mut out = Vec::new();
    for line in raw.lines() {
        let sp = if line.starts_with("diff --git") || line.starts_with("index ") {
            Span::styled(line, Ink::fg(p.heading).bold())
        } else if line.starts_with("+++") || line.starts_with("---") {
            Span::styled(line, Ink::fg(p.subheading).bold())
        } else if line.starts_with("@@") {
            Span::styled(line, Ink::fg(p.hunk).bold())
        } else if line.starts_with('+') {
            Span::styled(line, Ink::fg(p.added))
        } else if line.starts_with('-') {
            Span::styled(line, Ink::fg(p.removed))
        } else {
            Span::plain(line)
        };
        out.push(vec![sp]);
    }
    if out.is_empty() {
        out.push(vec![Span::styled(
            "No diff hunks to display.",
            Ink::fg(p.comment).italic(),
        )]);
    }
    out
}

fn push_json_value(v: &Value, indent: usize, out: &mut Vec<Vec<Span>>, prefix: Vec<Span>, p: Palette) {
    let pad = "  ".repeat(indent);
    match v {
        Value::Null => {
            let mut row = prefix;
            row.push(Span::styled("null", Ink::fg(p.keyword).italic()));
            out.push(row);
        }
        Value::Bool(b) => {
            let mut row = prefix;
            row.push(Span::styled(
                if *b { "true" } else { "false" },
                Ink::fg(p.keyword).bold(),
            ));
            out.push(row);
        }
        Value::Number(n) => {
            let mut row = prefix;
            row.push(Span::styled(n.to_string(), Ink::fg(p.number)));
            out.push(row);
        }
        Value::String(s) => {
            let mut row = prefix;
            row.push(Span::styled(
                serde_json::to_string(s).unwrap_or_else(|_| format!("\"{s}\"")),
                Ink::fg(p.string),
            ));
            out.push(row);
        }
        Value::Array(arr) => {
            if arr.is_empty() {
                let mut row = prefix;
                row.push(Span::styled("[]", Ink::fg(p.border)));
                out.push(row);
                return;
            }
            let mut open = prefix;
            open.push(Span::styled("[", Ink::fg(p.border)));
            out.push(open);
            for (idx, item) in arr.iter().enumerate() {
                let child_prefix = vec![Span::plain("  ".repeat(indent + 1))];
                let before = out.len();
                push_json_value(item, indent + 1, out, child_prefix, p);
                if idx + 1 < arr.len() && out.len() > before {
                    if let Some(last) = out.last_mut() {
                        last.push(Span::styled(",", Ink::fg(p.border)));
                    }
                }
            }
            out.push(vec![
                Span::plain(pad),
                Span::styled("]", Ink::fg(p.border)),
            ]);
        }
        Value::Object(map) => {
            if map.is_empty() {
                let mut row = prefix;
                row.push(Span::styled("{}", Ink::fg(p.border)));
                out.push(row);
                return;
            }
            let mut open = prefix;
            open.push(Span::styled("{", Ink::fg(p.border)));
            out.push(open);
            let total = map.len();
            for (idx, (k, val)) in map.iter().enumerate() {
                let k_str = serde_json::to_string(k).unwrap_or_else(|_| format!("\"{k}\""));
                let child_prefix = vec![
                    Span::plain("  ".repeat(indent + 1)),
                    Span::styled(k_str, Ink::fg(p.key).bold()),
                    Span::styled(": ", Ink::fg(p.border)),
                ];
                let before = out.len();
                push_json_value(val, indent + 1, out, child_prefix, p);
                if idx + 1 < total && out.len() > before {
                    if let Some(last) = out.last_mut() {
                        last.push(Span::styled(",", Ink::fg(p.border)));
                    }
                }
            }
            out.push(vec![
                Span::plain(pad),
                Span::styled("}", Ink::fg(p.border)),
            ]);
        }
    }
}

pub fn render_json(raw: &str, light: bool) -> Result<Vec<Vec<Span>>, String> {
    let value: Value = serde_json::from_str(raw).map_err(|e| format!("Invalid JSON: {e}"))?;
    let p = palette(light);
    let mut out = Vec::new();
    push_json_value(&value, 0, &mut out, Vec::new(), p);
    Ok(out)
}

fn parse_delimited(raw: &str, delim: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    for line in raw.lines() {
        if line.is_empty() {
            continue;
        }
        let mut cells = Vec::new();
        let mut cell = String::new();
        let mut in_quotes = false;
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            if in_quotes {
                if c == '"' {
                    if chars.peek() == Some(&'"') {
                        chars.next();
                        cell.push('"');
                    } else {
                        in_quotes = false;
                    }
                } else {
                    cell.push(c);
                }
            } else if c == '"' && cell.is_empty() {
                in_quotes = true;
            } else if c == delim {
                cells.push(std::mem::take(&mut cell).trim().to_owned());
            } else {
                cell.push(c);
            }
        }
        cells.push(cell.trim().to_owned());
        rows.push(cells);
    }
    rows
}

fn truncate_cell(s: &str, max_w: usize) -> String {
    if s.width() <= max_w {
        return s.to_owned();
    }
    if max_w <= 1 {
        return "…".to_owned();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in s.chars() {
        let w = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
        if used + w + 1 > max_w {
            break;
        }
        out.push(c);
        used += w;
    }
    out.push('…');
    out
}

fn format_table(rows: &[Vec<String>], width: usize, p: Palette) -> Vec<Vec<Span>> {
    if rows.is_empty() {
        return vec![vec![Span::plain("")]];
    }
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
    let mut widths = vec![1usize; cols];
    for row in rows {
        for (c, cell) in row.iter().enumerate() {
            widths[c] = widths[c].max(cell.width());
        }
    }
    // Constrain total table width so it fits nicely inside the pane.
    let overhead = cols * 3 + 1;
    let budget = width.saturating_sub(overhead).max(cols * 3);
    let total: usize = widths.iter().sum();
    if total > budget {
        let max_col = (budget / cols).max(4);
        for w in &mut widths {
            *w = (*w).min(max_col);
        }
    }

    let make_rule = |left: &str, mid: &str, right: &str| -> Vec<Span> {
        let mut s = String::from(left);
        for (i, &w) in widths.iter().enumerate() {
            if i > 0 {
                s.push_str(mid);
            }
            s.push_str(&"─".repeat(w + 2));
        }
        s.push_str(right);
        vec![Span::styled(s, Ink::fg(p.border).dim())]
    };

    let mut out = Vec::new();
    out.push(make_rule("┌", "┬", "┐"));
    for (r_idx, row) in rows.iter().enumerate() {
        let mut spans = vec![Span::styled("│", Ink::fg(p.border).dim())];
        for (c, &w) in widths.iter().enumerate() {
            let raw_cell = row.get(c).map(String::as_str).unwrap_or("");
            let cell = truncate_cell(raw_cell, w);
            let pad = " ".repeat(w.saturating_sub(cell.width()));
            let style = if r_idx == 0 {
                Ink::fg(p.heading).bold()
            } else {
                Ink::default()
            };
            spans.push(Span::styled(format!(" {cell}{pad} "), style));
            spans.push(Span::styled("│", Ink::fg(p.border).dim()));
        }
        out.push(spans);
        if r_idx == 0 && rows.len() > 1 {
            out.push(make_rule("├", "┼", "┤"));
        }
    }
    out.push(make_rule("└", "┴", "┘"));
    out
}

pub fn render_csv(raw: &str, delim: char, width: usize, light: bool) -> Vec<Vec<Span>> {
    let rows = parse_delimited(raw, delim);
    format_table(&rows, width, palette(light))
}

pub fn render_dotenv(redacted: &str, light: bool) -> Vec<Vec<Span>> {
    let p = palette(light);
    let mut out = Vec::new();
    for line in redacted.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            out.push(vec![Span::plain("")]);
        } else if trimmed.starts_with('#') {
            out.push(vec![Span::styled(line, Ink::fg(p.comment).italic())]);
        } else if let Some((left, val)) = line.split_once('=') {
            let mut spans = Vec::new();
            if let Some(key) = left.strip_prefix("export ") {
                spans.push(Span::styled("export ", Ink::fg(p.keyword).bold()));
                spans.push(Span::styled(key, Ink::fg(p.key).bold()));
            } else {
                spans.push(Span::styled(left, Ink::fg(p.key).bold()));
            }
            spans.push(Span::styled("=", Ink::fg(p.border)));
            let val_style = if val == "••••••" {
                Ink::fg(p.warn).dim()
            } else {
                Ink::fg(p.string)
            };
            spans.push(Span::styled(val, val_style));
            out.push(spans);
        } else {
            out.push(vec![Span::plain(line)]);
        }
    }
    out
}

pub fn render_log(raw: &str, light: bool) -> Vec<Vec<Span>> {
    let p = palette(light);
    raw.lines()
        .map(|line| {
            let upper = line.to_uppercase();
            if upper.contains("ERROR") || upper.contains("FATAL") || upper.contains("PANIC") {
                vec![Span::styled(line, Ink::fg(p.error).bold())]
            } else if upper.contains("WARN") {
                vec![Span::styled(line, Ink::fg(p.warn))]
            } else if upper.contains("DEBUG") || upper.contains("TRACE") {
                vec![Span::styled(line, Ink::fg(p.comment).dim())]
            } else if upper.contains("INFO") {
                vec![Span::styled(line, Ink::fg(p.accent))]
            } else {
                vec![Span::plain(line)]
            }
        })
        .collect()
}

pub fn render_plain(raw: &str, ext: &str, light: bool) -> Vec<Vec<Span>> {
    let p = palette(light);
    let comment_prefix = match ext {
        "py" | "sh" | "bash" | "zsh" | "yaml" | "yml" | "toml" | "rb" | "conf" | "ini" | "dockerfile" | "makefile" => Some("#"),
        "lua" | "sql" => Some("--"),
        "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "go" | "c" | "h" | "cpp" | "hpp" | "java" | "kt" | "swift" | "zig" | "css" | "scss" => Some("//"),
        _ => None,
    };

    raw.lines()
        .map(|line| {
            let trimmed = line.trim_start();
            if let Some(cp) = comment_prefix {
                if trimmed.starts_with(cp) {
                    return vec![Span::styled(line, Ink::fg(p.comment).italic())];
                }
            }
            // Highlight YAML / TOML keys cleanly when bat is not available
            if matches!(ext, "yaml" | "yml" | "toml" | "ini") {
                if trimmed.starts_with('[') && trimmed.ends_with(']') {
                    return vec![Span::styled(line, Ink::fg(p.heading).bold())];
                }
                let sep = if ext == "yaml" || ext == "yml" { ':' } else { '=' };
                if let Some((k, v)) = line.split_once(sep) {
                    if !k.trim().is_empty() && !k.contains('"') && !k.contains('\'') {
                        return vec![
                            Span::styled(k, Ink::fg(p.key).bold()),
                            Span::styled(sep.to_string(), Ink::fg(p.border)),
                            Span::styled(v, Ink::fg(p.string)),
                        ];
                    }
                }
            }
            vec![Span::plain(line)]
        })
        .collect()
}
