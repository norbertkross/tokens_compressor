use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use tc_core::{DiffOp, DiffType};

use crate::app::{LineKind, OutputLine};
use crate::theme::{
    ACCENT, DIFF_DELETE_BG, DIFF_DELETE_FG, DIFF_INSERT_BG, DIFF_INSERT_FG, FOREGROUND, LOGO_BORDER,
    MUTED, SUCCESS,
};

/// Visible copy icon (double-width emoji) at the far right of the Compressed header.
pub const COPY_ICON: &str = "📋";
/// Display columns occupied by [`COPY_ICON`] in typical terminals.
const COPY_ICON_WIDTH: usize = 2;
const COPY_HINT: &str = "click to copy ";
const COPIED_HINT: &str = "copied";
const COMPRESSED_LABEL: &str = "Compressed";

fn copy_control_cols() -> usize {
    // Keep layout width stable between "click to copy" and "copied".
    COPY_HINT.chars().count() + COPY_ICON_WIDTH
}

fn copy_hint_label(copied: bool) -> (String, Style) {
    let width = COPY_HINT.chars().count();
    if copied {
        // Pad to the same width as "click to copy " so the icon does not jump.
        let mut label = COPIED_HINT.to_string();
        while label.chars().count() < width {
            label.push(' ');
        }
        (
            label,
            Style::default().fg(SUCCESS).add_modifier(Modifier::BOLD),
        )
    } else {
        (
            COPY_HINT.to_string(),
            Style::default().fg(MUTED),
        )
    }
}

fn diff_style(kind: DiffType) -> Style {
    match kind {
        DiffType::Equal => Style::default().fg(FOREGROUND),
        DiffType::Delete => Style::default()
            .fg(DIFF_DELETE_FG)
            .bg(DIFF_DELETE_BG)
            .add_modifier(Modifier::CROSSED_OUT),
        DiffType::Insert => Style::default().fg(DIFF_INSERT_FG).bg(DIFF_INSERT_BG),
    }
}

fn border_style() -> Style {
    Style::default().fg(LOGO_BORDER)
}

fn border_span(text: &str) -> Span<'static> {
    Span::styled(text.to_string(), border_style())
}

/// Side-by-side table: compressed text (left) and diff (right).
pub fn result_table_line(compressed: String, diff: Vec<DiffOp>) -> OutputLine {
    OutputLine {
        kind: LineKind::ResultTable,
        content: compressed,
        spans: None,
        diff: Some(diff),
    }
}

pub fn result_table_visual_line_count(
    compressed: &str,
    diff: &[DiffOp],
    term_width: usize,
) -> usize {
    result_table_lines(compressed, diff, term_width, false)
        .len()
        .max(1)
}

pub fn result_table_lines(
    compressed: &str,
    diff: &[DiffOp],
    term_width: usize,
    copied: bool,
) -> Vec<Line<'static>> {
    let (left_w, right_w) = column_widths(term_width);
    let left_rows = wrap_plain_text(compressed, left_w);
    let right_rows = wrap_diff_lines(diff, right_w);
    let body_rows = left_rows.len().max(right_rows.len());

    let mut lines = Vec::with_capacity(body_rows + 4);
    lines.push(table_border('╭', '┬', '╮', left_w, right_w));
    lines.push(header_row(left_w, right_w, copied));
    lines.push(table_border('├', '┼', '┤', left_w, right_w));

    for i in 0..body_rows {
        let left = left_rows.get(i).map(String::as_str).unwrap_or("");
        let right = right_rows.get(i).cloned().unwrap_or_else(|| Line::from(""));
        lines.push(content_row(left, right, left_w, right_w));
    }

    lines.push(table_border('╰', '┴', '╯', left_w, right_w));
    lines.push(Line::from(""));
    lines.push(Line::from(""));
    lines
}

fn column_widths(term_width: usize) -> (usize, usize) {
    let inner = term_width.saturating_sub(3).max(2);
    let left = inner / 2;
    (left, inner - left)
}

fn table_border(
    left: char,
    mid: char,
    right: char,
    left_w: usize,
    right_w: usize,
) -> Line<'static> {
    Line::from(vec![
        border_span(&left.to_string()),
        border_span(&"─".repeat(left_w)),
        border_span(&mid.to_string()),
        border_span(&"─".repeat(right_w)),
        border_span(&right.to_string()),
    ])
}

fn header_row(left_w: usize, right_w: usize, copied: bool) -> Line<'static> {
    let label = Style::default().fg(MUTED).add_modifier(Modifier::BOLD);
    let icon = Style::default().fg(ACCENT).add_modifier(Modifier::BOLD);
    let (hint_text, hint_style) = copy_hint_label(copied);

    let label_w = COMPRESSED_LABEL.chars().count();
    let control_w = copy_control_cols();
    // Need room for "Compressed", at least one gap space, and the right-aligned control.
    let left_spans = if label_w + 1 + control_w <= left_w {
        let gap = left_w - label_w - control_w;
        // Reserve COPY_ICON_WIDTH columns for the emoji; the glyph itself is one
        // char but typically renders two cells, so we do not add a trailing pad.
        vec![
            Span::styled(COMPRESSED_LABEL.to_string(), label),
            Span::styled(" ".repeat(gap), label),
            Span::styled(hint_text, hint_style),
            Span::styled(COPY_ICON.to_string(), icon),
        ]
    } else {
        // Narrow terminal: fall back to label-only truncation.
        vec![Span::styled(pad_text(COMPRESSED_LABEL, left_w), label)]
    };

    Line::from(
        [
            vec![border_span("│")],
            left_spans,
            vec![
                border_span("│"),
                Span::styled(pad_text("Diff", right_w), label),
                border_span("│"),
            ],
        ]
        .concat(),
    )
}

/// Column range (inclusive start, exclusive end) of the right-aligned copy control.
/// Covers `"click to copy 📋"` so the click target is easy to hit.
/// Returns `None` when the terminal is too narrow to show the control.
pub fn copy_icon_x_range(term_width: usize) -> Option<(usize, usize)> {
    let (left_w, _) = column_widths(term_width);
    let label_w = COMPRESSED_LABEL.chars().count();
    let control_w = copy_control_cols();
    if label_w + 1 + control_w > left_w {
        return None;
    }
    let gap = left_w - label_w - control_w;
    let start = 1 + label_w + gap; // after │ + "Compressed" + gap
    let end = start + control_w;
    Some((start, end))
}

fn output_line_visual_count(line: &OutputLine, term_width: usize) -> usize {
    match line.kind {
        LineKind::ResultTable => line
            .diff
            .as_ref()
            .map(|ops| result_table_visual_line_count(&line.content, ops, term_width))
            .unwrap_or(1),
        _ if line.spans.is_some() => 1,
        _ => line.content.lines().count().max(1),
    }
}

/// If `(click_x, click_y)` lands on a result-table copy control, return that
/// table's compressed text and its index in `lines`.
///
/// `scroll` and `area` match the scrolled output pane used by the TUI.
pub fn compressed_at_copy_click(
    lines: &[OutputLine],
    term_width: usize,
    scroll: u16,
    area: (u16, u16, u16), // x, y, height
    click: (u16, u16),
) -> Option<(String, usize)> {
    let (area_x, area_y, area_height) = area;
    let (click_x, click_y) = click;
    if click_y < area_y || click_y >= area_y.saturating_add(area_height) {
        return None;
    }
    let (icon_start, icon_end) = copy_icon_x_range(term_width)?;
    let rel_x = click_x.saturating_sub(area_x) as usize;
    if rel_x < icon_start || rel_x >= icon_end {
        return None;
    }

    let target_visual = scroll as usize + usize::from(click_y - area_y);
    let mut visual_row = 0usize;

    for (idx, line) in lines.iter().enumerate() {
        if line.kind == LineKind::ResultTable {
            // Header is always the second rendered row (after the top border).
            let header_row = visual_row + 1;
            if target_visual == header_row {
                return Some((line.content.clone(), idx));
            }
        }
        visual_row += output_line_visual_count(line, term_width);
    }

    None
}

fn content_row(left: &str, right: Line<'static>, left_w: usize, right_w: usize) -> Line<'static> {
    let mut spans = vec![
        border_span("│"),
        Span::styled(pad_text(left, left_w), Style::default().fg(FOREGROUND)),
        border_span("│"),
    ];
    spans.extend(pad_line_to_width(right, right_w).spans);
    spans.push(border_span("│"));
    Line::from(spans)
}

fn pad_text(text: &str, width: usize) -> String {
    let len = text.chars().count();
    if len >= width {
        return text.chars().take(width).collect();
    }
    let mut s = text.to_string();
    s.push_str(&" ".repeat(width - len));
    s
}

fn pad_line_to_width(mut line: Line<'static>, width: usize) -> Line<'static> {
    let len: usize = line.spans.iter().map(|s| s.content.chars().count()).sum();
    if len < width {
        line.spans.push(Span::raw(" ".repeat(width - len)));
    } else if len > width {
        line = truncate_line(line, width);
    }
    line
}

fn truncate_line(line: Line<'static>, width: usize) -> Line<'static> {
    let mut out = Vec::new();
    let mut remaining = width;
    for span in line.spans {
        if remaining == 0 {
            break;
        }
        let chars: Vec<char> = span.content.chars().collect();
        if chars.len() <= remaining {
            out.push(span);
            remaining -= chars.len();
        } else {
            let truncated: String = chars.into_iter().take(remaining).collect();
            out.push(Span::styled(truncated, span.style));
            remaining = 0;
        }
    }
    Line::from(out)
}

fn wrap_plain_text(text: &str, width: usize) -> Vec<String> {
    let w = width.max(1);
    let mut out = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut current = String::new();
        let mut col = 0usize;
        for word in paragraph.split_whitespace() {
            let word_len = word.chars().count();
            let need = if current.is_empty() {
                word_len
            } else {
                word_len + 1
            };
            if col + need > w && !current.is_empty() {
                out.push(current);
                current = String::new();
                col = 0;
            }
            if word_len > w {
                if !current.is_empty() {
                    out.push(current);
                }
                let mut chunk = String::new();
                for ch in word.chars() {
                    chunk.push(ch);
                    if chunk.chars().count() >= w {
                        out.push(chunk);
                        chunk = String::new();
                    }
                }
                current = chunk;
                col = current.chars().count();
                continue;
            }
            if !current.is_empty() {
                current.push(' ');
                col += 1;
            }
            current.push_str(word);
            col += word_len;
        }
        if !current.is_empty() {
            out.push(current);
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

pub fn wrap_diff_lines(diff: &[DiffOp], width: usize) -> Vec<Line<'static>> {
    let w = width.max(1);
    if diff.is_empty() {
        return vec![Line::from("")];
    }

    let mut visual: Vec<Vec<(String, Style)>> = vec![Vec::new()];
    let mut col = 0usize;

    for op in diff {
        let style = diff_style(op.kind.clone());
        let mut segment = String::new();

        for ch in op.text.chars() {
            if ch == '\n' {
                flush_segment(&mut visual, &mut segment, style, &mut col, w);
                visual.push(Vec::new());
                col = 0;
                continue;
            }

            if ch.is_whitespace() {
                flush_segment(&mut visual, &mut segment, style, &mut col, w);
                if col > 0 && col < w {
                    push_piece(&mut visual, " ".to_string(), style);
                    col += 1;
                } else if col >= w {
                    visual.push(vec![(" ".to_string(), style)]);
                    col = 1;
                }
                continue;
            }

            segment.push(ch);
            if segment.chars().count() >= w && col == 0 {
                flush_segment(&mut visual, &mut segment, style, &mut col, w);
            }
        }
        flush_segment(&mut visual, &mut segment, style, &mut col, w);
    }

    visual
        .into_iter()
        .map(|pieces| {
            let spans: Vec<Span<'static>> = pieces
                .into_iter()
                .map(|(text, style)| Span::styled(text, style))
                .collect();
            if spans.is_empty() {
                Line::from("")
            } else {
                Line::from(spans)
            }
        })
        .collect()
}

fn flush_segment(
    visual: &mut Vec<Vec<(String, Style)>>,
    segment: &mut String,
    style: Style,
    col: &mut usize,
    width: usize,
) {
    if segment.is_empty() {
        return;
    }

    let mut rest = std::mem::take(segment);
    while !rest.is_empty() {
        let avail = width.saturating_sub(*col);
        if avail == 0 {
            visual.push(Vec::new());
            *col = 0;
            continue;
        }

        let rest_len = rest.chars().count();
        if *col + rest_len <= width {
            *col += rest_len;
            push_piece(visual, rest, style);
            break;
        }

        let (head, tail) = split_at_char_boundary(&rest, avail);
        *col += head.chars().count();
        push_piece(visual, head, style);
        rest = tail;
        visual.push(Vec::new());
        *col = 0;
    }
}

fn push_piece(visual: &mut [Vec<(String, Style)>], text: String, style: Style) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = visual.last_mut().and_then(|line| line.last_mut()) {
        if last.1 == style {
            last.0.push_str(&text);
            return;
        }
    }
    visual.last_mut().unwrap().push((text, style));
}

fn split_at_char_boundary(text: &str, max_chars: usize) -> (String, String) {
    if max_chars == 0 {
        return (String::new(), text.to_string());
    }
    let mut idx = 0usize;
    for (i, _) in text.char_indices().take(max_chars + 1) {
        idx = i;
    }
    if idx == 0 && !text.is_empty() {
        let first = text.chars().next().unwrap();
        let byte_len = first.len_utf8();
        return (text[..byte_len].to_string(), text[byte_len..].to_string());
    }
    let head = text[..idx].to_string();
    let tail = text[idx..].to_string();
    (head, tail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tc_core::word_diff;

    #[test]
    fn wraps_delete_and_equal_segments() {
        let diff = word_diff("hello world", "hello");
        let lines = wrap_diff_lines(&diff, 8);
        assert!(!lines.is_empty());
        let rendered: String = lines
            .iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.as_ref()))
            .collect();
        assert!(rendered.contains("hello"));
        assert!(rendered.contains("world"));
    }

    #[test]
    fn result_table_has_two_columns() {
        let diff = word_diff("please summarize this document", "summarize document");
        let lines = result_table_lines("summarize document", &diff, 80, false);
        assert!(lines.len() >= 4);
        let header = lines[1]
            .spans
            .iter()
            .map(|s| s.content.as_ref())
            .collect::<String>();
        assert!(header.contains("Compressed"));
        assert!(header.contains(COPY_HINT.trim_end()));
        assert!(header.contains(COPY_ICON));
        assert!(header.contains("Diff"));
        // Control is right-aligned: "Compressed" comes first, then the hint.
        let compressed_at = header.find("Compressed").unwrap();
        let hint_at = header.find(COPY_HINT).unwrap();
        assert!(hint_at > compressed_at);
    }

    #[test]
    fn copy_icon_x_range_is_far_right() {
        let (left_w, _) = column_widths(80);
        let (start, end) = copy_icon_x_range(80).expect("wide enough");
        assert_eq!(end, 1 + left_w);
        assert_eq!(end - start, copy_control_cols());
        // Starts after the left-aligned title + gap.
        assert!(start > 1 + COMPRESSED_LABEL.len());
    }

    #[test]
    fn copy_click_hits_header_icon() {
        let compressed = "summarize document".to_string();
        let diff = word_diff("please summarize this document", &compressed);
        let lines = vec![
            OutputLine {
                kind: LineKind::Info,
                content: "stats".into(),
                spans: None,
                diff: None,
            },
            result_table_line(compressed.clone(), diff),
        ];
        let (icon_x, _) = copy_icon_x_range(80).unwrap();
        // One info line above → header is visual row 2 → screen y = 2 with scroll 0.
        let hit = compressed_at_copy_click(&lines, 80, 0, (0, 0, 40), (icon_x as u16, 2));
        assert_eq!(hit.as_ref().map(|(t, i)| (t.as_str(), *i)), Some((compressed.as_str(), 1)));
        // Clicking the "Compressed" title (far left) should not copy.
        let miss = compressed_at_copy_click(&lines, 80, 0, (0, 0, 40), (2, 2));
        assert!(miss.is_none());
    }

    #[test]
    fn header_shows_copied_feedback() {
        let diff = word_diff("please summarize this document", "summarize document");
        let lines = result_table_lines("summarize document", &diff, 80, true);
        let header = lines[1]
            .spans
            .iter()
            .map(|s| s.content.as_ref())
            .collect::<String>();
        assert!(header.contains(COPIED_HINT));
        assert!(!header.contains("click to copy"));
    }
}
