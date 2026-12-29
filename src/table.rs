use crate::ansi::{Ink, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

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
        let w = UnicodeWidthChar::width(c).unwrap_or(0);
        if used + w + 1 > max_w {
            break;
        }
        out.push(c);
        used += w;
    }
    out.push('…');
    out
}

/// Renders CSV/TSV data as an aligned Unicode box-drawing table.
pub fn render_delimited(raw: &str, delim: char, width: usize, light: bool) -> Vec<Vec<Span>> {
    let rows = parse_delimited(raw, delim);
    if rows.is_empty() {
        return vec![vec![Span::plain("")]];
    }

    let heading_fg = if light { "#0f4c81" } else { "#7dd3fc" };
    let border_fg = if light { "#94a3b8" } else { "#64748b" };

    let cols = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
    let mut widths = vec![1usize; cols];
    for row in &rows {
        for (c, cell) in row.iter().enumerate() {
            widths[c] = widths[c].max(cell.width());
        }
    }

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
        vec![Span::styled(s, Ink::fg(border_fg).dim())]
    };

    let mut out = Vec::new();
    out.push(make_rule("┌", "┬", "┐"));
    for (r_idx, row) in rows.iter().enumerate() {
        let mut spans = vec![Span::styled("│", Ink::fg(border_fg).dim())];
        for (c, &w) in widths.iter().enumerate() {
            let raw_cell = row.get(c).map(String::as_str).unwrap_or("");
            let cell = truncate_cell(raw_cell, w);
            let pad = " ".repeat(w.saturating_sub(cell.width()));
            let style = if r_idx == 0 {
                Ink::fg(heading_fg).bold()
            } else {
                Ink::default()
            };
            spans.push(Span::styled(format!(" {cell}{pad} "), style));
            spans.push(Span::styled("│", Ink::fg(border_fg).dim()));
        }
        out.push(spans);
        if r_idx == 0 && rows.len() > 1 {
            out.push(make_rule("├", "┼", "┤"));
        }
    }
    out.push(make_rule("└", "┴", "┘"));
    out
}
