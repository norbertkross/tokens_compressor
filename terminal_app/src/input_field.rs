use ratatui::style::Style;
use ratatui::text::{Line, Span};

pub const MAX_INPUT_LINES: usize = 6;

/// Build display lines by wrapping at `width` and honoring `\n`.
pub fn wrap_input(text: &str, width: usize) -> Vec<String> {
    let w = width.max(1);
    if text.is_empty() {
        return vec![String::new()];
    }

    let mut lines = vec![String::new()];
    let mut col = 0usize;

    for ch in text.chars() {
        if ch == '\n' {
            lines.push(String::new());
            col = 0;
            continue;
        }
        if col >= w {
            lines.push(String::new());
            col = 0;
        }
        lines.last_mut().unwrap().push(ch);
        col += 1;
    }
    lines
}

/// Display (line, col) for a char offset in `text`.
pub fn cursor_display_pos(text: &str, cursor: usize, width: usize) -> (usize, usize) {
    let w = width.max(1);
    let mut line = 0usize;
    let mut col = 0usize;

    for (idx, ch) in text.chars().enumerate() {
        if idx >= cursor {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 0;
        } else {
            if col >= w {
                line += 1;
                col = 0;
            }
            col += 1;
        }
    }
    (line, col)
}

/// Char offset from display (line, col).
pub fn cursor_from_display(
    text: &str,
    target_line: usize,
    target_col: usize,
    width: usize,
) -> usize {
    let w = width.max(1);
    let mut line = 0usize;
    let mut col = 0usize;
    let mut idx = 0usize;

    for ch in text.chars() {
        if line == target_line && col == target_col {
            return idx;
        }
        if ch == '\n' {
            line += 1;
            col = 0;
        } else {
            if col >= w {
                line += 1;
                col = 0;
            }
            col += 1;
        }
        idx += 1;
    }
    if line == target_line && col <= target_col {
        return idx;
    }
    idx
}

pub fn scroll_for_cursor(cursor_line: usize, scroll: usize) -> usize {
    if cursor_line < scroll {
        cursor_line
    } else if cursor_line >= scroll + MAX_INPUT_LINES {
        cursor_line + 1 - MAX_INPUT_LINES
    } else {
        scroll
    }
}

pub fn wrapped_line_count(text: &str, width: usize) -> usize {
    wrap_input(text, width).len().max(1)
}

pub fn visible_line_count(text: &str, width: usize) -> usize {
    wrapped_line_count(text, width).min(MAX_INPUT_LINES)
}

pub fn input_area_height(text: &str, width: usize) -> u16 {
    visible_line_count(text, width) as u16 + 2
}

pub struct InputLineStyles {
    pub fg: Style,
    pub muted: Style,
    pub cursor: Style,
}

pub fn input_lines(
    text: &str,
    width: usize,
    cursor: usize,
    scroll: usize,
    cursor_visible: bool,
    placeholder: &str,
    styles: InputLineStyles,
) -> Vec<Line<'static>> {
    if text.is_empty() {
        if cursor_visible {
            return vec![Line::from(Span::styled(" ", styles.cursor))];
        }
        return vec![Line::from(Span::styled(
            placeholder.to_string(),
            styles.muted,
        ))];
    }

    let wrapped = wrap_input(text, width);
    let (cursor_line, cursor_col) = cursor_display_pos(text, cursor, width);
    let end = (scroll + MAX_INPUT_LINES).min(wrapped.len());

    wrapped
        .iter()
        .enumerate()
        .skip(scroll)
        .take(end.saturating_sub(scroll))
        .map(|(line_i, line)| {
            if line_i != cursor_line {
                return Line::from(Span::styled(line.clone(), styles.fg));
            }

            let chars: Vec<char> = line.chars().collect();
            let mut spans = Vec::new();
            for (col, ch) in chars.iter().enumerate() {
                let style = if col == cursor_col && cursor_visible {
                    styles.cursor
                } else {
                    styles.fg
                };
                spans.push(Span::styled(ch.to_string(), style));
            }
            if cursor_col >= chars.len() && cursor_visible {
                spans.push(Span::styled(" ", styles.cursor));
            }
            Line::from(spans)
        })
        .collect()
}

/// Move cursor up one display line.
pub fn cursor_up(text: &str, cursor: usize, width: usize) -> usize {
    let (line, col) = cursor_display_pos(text, cursor, width);
    if line == 0 {
        return 0;
    }
    cursor_from_display(text, line - 1, col, width)
}

/// Move cursor down one display line.
pub fn cursor_down(text: &str, cursor: usize, width: usize) -> usize {
    let (line, col) = cursor_display_pos(text, cursor, width);
    let max_line = wrapped_line_count(text, width).saturating_sub(1);
    if line >= max_line {
        return cursor;
    }
    cursor_from_display(text, line + 1, col, width)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_honors_newline() {
        let lines = wrap_input("a\nb", 10);
        assert_eq!(lines, vec!["a".to_string(), "b".to_string()]);
    }
}
