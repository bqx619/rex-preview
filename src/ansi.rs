use ansi_to_tui::IntoText;
use ratatui::style::{Color, Modifier, Style};
use serde::Serialize;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

pub const MAX_ROWS: usize = 20_000;

fn is_false(v: &bool) -> bool {
    !*v
}

#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct Ink {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fg: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bg: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub underline: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub dim: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub reverse: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub strikethrough: bool,
}

impl Ink {
    pub fn is_plain(&self) -> bool {
        self.fg.is_none()
            && self.bg.is_none()
            && !self.bold
            && !self.italic
            && !self.underline
            && !self.dim
            && !self.reverse
            && !self.strikethrough
    }

    pub fn fg(color: &str) -> Self {
        Self {
            fg: Some(color.to_owned()),
            ..Self::default()
        }
    }

    pub fn bold(mut self) -> Self {
        self.bold = true;
        self
    }

    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }

    pub fn underline(mut self) -> Self {
        self.underline = true;
        self
    }

    pub fn dim(mut self) -> Self {
        self.dim = true;
        self
    }

    pub fn bg(mut self, color: &str) -> Self {
        self.bg = Some(color.to_owned());
        self
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    #[serde(default, skip_serializing_if = "Ink::is_plain")]
    pub style: Ink,
}

impl Span {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: sanitize(&text.into()),
            style: Ink::default(),
        }
    }

    pub fn styled(text: impl Into<String>, style: Ink) -> Self {
        Self {
            text: sanitize(&text.into()),
            style,
        }
    }
}

pub fn color_to_hex(c: Color) -> Option<String> {
    let p = match c {
        Color::Reset => return None,
        Color::Rgb(r, g, b) => (r, g, b),
        Color::Black => (0, 0, 0),
        Color::Red => (205, 49, 49),
        Color::Green => (13, 188, 121),
        Color::Yellow => (229, 229, 16),
        Color::Blue => (36, 114, 200),
        Color::Magenta => (188, 63, 188),
        Color::Cyan => (17, 168, 205),
        Color::Gray => (229, 229, 229),
        Color::DarkGray => (102, 102, 102),
        Color::LightRed => (241, 76, 76),
        Color::LightGreen => (35, 209, 139),
        Color::LightYellow => (245, 245, 67),
        Color::LightBlue => (59, 142, 234),
        Color::LightMagenta => (214, 112, 214),
        Color::LightCyan => (41, 184, 219),
        Color::White => (255, 255, 255),
        Color::Indexed(n) => {
            if n < 16 {
                let cs = [
                    (0, 0, 0),
                    (205, 49, 49),
                    (13, 188, 121),
                    (229, 229, 16),
                    (36, 114, 200),
                    (188, 63, 188),
                    (17, 168, 205),
                    (229, 229, 229),
                    (102, 102, 102),
                    (241, 76, 76),
                    (35, 209, 139),
                    (245, 245, 67),
                    (59, 142, 234),
                    (214, 112, 214),
                    (41, 184, 219),
                    (255, 255, 255),
                ];
                cs[n as usize]
            } else if n < 232 {
                let i = n - 16;
                let cv = |v: u8| if v == 0 { 0 } else { 55 + 40 * v };
                (cv(i / 36), cv((i / 6) % 6), cv(i % 6))
            } else {
                let v = 8 + (n - 232) * 10;
                (v, v, v)
            }
        }
    };
    Some(format!("#{:02x}{:02x}{:02x}", p.0, p.1, p.2))
}

pub fn style_to_ink(s: Style) -> Ink {
    Ink {
        fg: s.fg.and_then(color_to_hex),
        bg: s.bg.and_then(color_to_hex),
        bold: s.add_modifier.contains(Modifier::BOLD),
        italic: s.add_modifier.contains(Modifier::ITALIC),
        underline: s.add_modifier.contains(Modifier::UNDERLINED),
        dim: s.add_modifier.contains(Modifier::DIM),
        reverse: s.add_modifier.contains(Modifier::REVERSED),
        strikethrough: s.add_modifier.contains(Modifier::CROSSED_OUT),
    }
}

pub fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| {
            if (c.is_control() && c != '\n' && c != '\t')
                || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            {
                '\u{fffd}'
            } else {
                c
            }
        })
        .collect()
}

pub fn wrap_spans(
    lines: Vec<Vec<Span>>,
    width: usize,
    wrap: bool,
) -> (Vec<Vec<Span>>, Vec<usize>, bool) {
    let mut rows = Vec::new();
    let mut row_lines = Vec::new();
    let mut truncated = false;

    for (line_idx, line) in lines.into_iter().enumerate() {
        let line_no = line_idx + 1;
        let mut row: Vec<Span> = Vec::new();
        let mut used = 0usize;

        for span in line {
            let cleaned = sanitize(&span.text).replace('\t', "    ");
            for g in cleaned.graphemes(true) {
                let w = g.width();
                if wrap && used + w > width && used > 0 {
                    rows.push(std::mem::take(&mut row));
                    row_lines.push(line_no);
                    used = 0;
                    if rows.len() >= MAX_ROWS {
                        truncated = true;
                        break;
                    }
                }
                if !wrap && used + w > width {
                    break;
                }
                if let Some(last) = row.last_mut().filter(|p| p.style == span.style) {
                    last.text.push_str(g);
                } else {
                    row.push(Span {
                        text: g.to_string(),
                        style: span.style.clone(),
                    });
                }
                used += w;
            }
            if truncated {
                break;
            }
        }
        if truncated {
            break;
        }
        rows.push(row);
        row_lines.push(line_no);
        if rows.len() >= MAX_ROWS {
            truncated = true;
            break;
        }
    }

    (rows, row_lines, truncated)
}

pub fn ansi_to_rows(s: &str, width: usize, wrap: bool) -> (Vec<Vec<Span>>, Vec<usize>, bool) {
    let txt = s
        .into_text()
        .unwrap_or_else(|_| ratatui::text::Text::raw(sanitize(s)));
    let lines: Vec<Vec<Span>> = txt
        .lines
        .into_iter()
        .map(|line| {
            line.spans
                .into_iter()
                .map(|sp| Span {
                    text: sp.content.into_owned(),
                    style: style_to_ink(sp.style),
                })
                .collect()
        })
        .collect();
    wrap_spans(lines, width, wrap)
}
