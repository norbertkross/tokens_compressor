use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::Line,
    widgets::{Block, Borders, Clear, List, ListItem, Paragraph},
    Frame,
};

use crate::app::{App, LineKind, OutputLine};
use crate::banner::BANNER_MARGIN_LEFT;
use crate::commands::Command;
use crate::diff;
use crate::input_field::{cursor_display_pos, input_area_height, input_lines, InputLineStyles};
use crate::theme::*;

pub fn draw(frame: &mut Frame, app: &App) {
    let area = frame.area();
    frame.render_widget(Clear, area);

    let input_width = input_text_width(area.width);
    let input_height = input_area_height(&app.input, input_width);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(3), Constraint::Length(input_height)])
        .split(area);

    draw_output(frame, chunks[0], app);
    draw_input_area(frame, chunks[1], app, input_width);
}

pub fn input_text_width(area_width: u16) -> usize {
    // prompt (3) + gap + hint (~18) + borders/padding
    area_width.saturating_sub(3 + 18 + 2) as usize
}

fn draw_output(frame: &mut Frame, area: Rect, app: &App) {
    let term_w = area.width as usize;
    let lines: Vec<Line> = app
        .lines
        .iter()
        .enumerate()
        .flat_map(|(idx, line)| line_to_widgets(line, term_w, app.copy_feedback_active(idx)))
        .collect();

    let paragraph = Paragraph::new(lines)
        .style(Style::default().fg(FOREGROUND).bg(BG))
        .scroll((app.scroll, 0));

    frame.render_widget(paragraph, area);
}

fn line_to_widgets(line: &OutputLine, term_width: usize, copied: bool) -> Vec<Line<'static>> {
    match line.kind {
        LineKind::Logo => vec![align_banner_left(logo_line(&line.content), term_width)],
        LineKind::LogoMeta => vec![align_banner_left(
            Line::from(ratatui::text::Span::styled(
                line.content.clone(),
                Style::default().fg(MUTED),
            )),
            term_width,
        )],
        LineKind::LogoBorder | LineKind::LogoPad => vec![align_banner_left(
            Line::from(ratatui::text::Span::styled(
                line.content.clone(),
                Style::default().fg(LOGO_BORDER),
            )),
            term_width,
        )],
        LineKind::ResultTable => {
            if let Some(ops) = &line.diff {
                return diff::result_table_lines(&line.content, ops, term_width, copied);
            }
            vec![Line::from("")]
        }
        _ => {
            if let Some(spans) = &line.spans {
                return vec![Line::from(spans.clone())];
            }
            let style = match line.kind {
                LineKind::Input => Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                LineKind::Output => Style::default().fg(FOREGROUND),
                LineKind::Error => Style::default().fg(ERROR),
                LineKind::Info => Style::default().fg(MUTED),
                _ => Style::default().fg(FOREGROUND),
            };
            if line.content.is_empty() {
                return vec![Line::from("")];
            }
            wrap_text(&line.content, term_width)
                .into_iter()
                .map(|l| Line::from(ratatui::text::Span::styled(l, style)))
                .collect()
        }
    }
}

fn align_banner_left(mut line: Line<'static>, _term_width: usize) -> Line<'static> {
    line.spans
        .insert(0, ratatui::text::Span::raw(" ".repeat(BANNER_MARGIN_LEFT)));
    line
}

fn wrap_text(text: &str, width: usize) -> Vec<String> {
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

fn logo_line(text: &str) -> Line<'static> {
    let spans: Vec<ratatui::text::Span> = text
        .chars()
        .map(|ch| {
            let style = if ch == '█' {
                Style::default().fg(LOGO_SOLID)
            } else if is_logo_shadow_char(ch) {
                Style::default().fg(LOGO_SHADOW)
            } else {
                Style::default().fg(LOGO_BORDER)
            };
            ratatui::text::Span::styled(ch.to_string(), style)
        })
        .collect();
    Line::from(spans)
}

fn is_logo_shadow_char(ch: char) -> bool {
    matches!(
        ch,
        '╗' | '╔'
            | '╚'
            | '╝'
            | '═'
            | '║'
            | '╠'
            | '╣'
            | '╦'
            | '╩'
            | '╬'
            | '╤'
            | '╧'
            | '╪'
            | '╫'
            | '╡'
            | '╢'
            | '╟'
            | '╞'
            | '╨'
            | '╥'
            | '╙'
            | '╘'
            | '╒'
            | '╓'
            | '╕'
            | '╖'
            | '╛'
            | '╜'
    )
}

/// Max dropdown height (borders + visible rows).
const SUGGESTION_MENU_HEIGHT: u16 = 8;
/// Visible suggestion rows inside the menu borders.
const SUGGESTION_VISIBLE_ITEMS: usize = 6;

fn draw_input_area(frame: &mut Frame, area: Rect, app: &App, input_width: usize) {
    if app.show_suggestions() {
        let filtered = app.filtered_commands();
        let menu_area = Rect {
            x: area.x + 1,
            y: area.y.saturating_sub(SUGGESTION_MENU_HEIGHT),
            width: area.width.saturating_sub(2),
            height: SUGGESTION_MENU_HEIGHT,
        };
        draw_suggestions(frame, menu_area, &filtered, app.selected_suggestion);
    }

    let hint = if app.input.is_empty() {
        "/ for commands"
    } else if app.show_suggestions() {
        "press enter"
    } else if app.busy {
        "working…"
    } else if app.input.contains('\n') {
        "shift+enter newline"
    } else {
        "press enter"
    };

    let block = Block::default()
        .borders(Borders::TOP)
        .border_style(Style::default().fg(Color::Rgb(42, 42, 42)));

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let row = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(10),
            Constraint::Length(hint.len() as u16 + 1),
        ])
        .split(inner);

    let (cursor_line, _) = cursor_display_pos(&app.input, app.cursor, input_width);
    let rel_line = cursor_line.saturating_sub(app.input_scroll) as u16;
    let arrow_y = row[1].y + rel_line.min(row[1].height.saturating_sub(1));

    let arrow_area = Rect {
        x: row[0].x,
        y: arrow_y,
        width: row[0].width,
        height: 1,
    };
    let arrow =
        Paragraph::new("->").style(Style::default().fg(ACCENT).add_modifier(Modifier::BOLD));
    frame.render_widget(arrow, arrow_area);

    let style_fg = Style::default().fg(FOREGROUND);
    let style_muted = Style::default().fg(MUTED);
    let style_cursor = Style::default()
        .fg(BG)
        .bg(ACCENT)
        .add_modifier(Modifier::BOLD);

    let lines = input_lines(
        &app.input,
        input_width,
        app.cursor,
        app.input_scroll,
        app.cursor_visible,
        "Type a command or \"/\" for suggestions…",
        InputLineStyles {
            fg: style_fg,
            muted: style_muted,
            cursor: style_cursor,
        },
    );

    let input = Paragraph::new(lines);
    frame.render_widget(input, row[1]);

    let hint_area = Rect {
        x: row[2].x,
        y: row[1].y,
        width: row[2].width,
        height: 1,
    };
    let hint_span = Paragraph::new(hint).style(Style::default().fg(MUTED));
    frame.render_widget(hint_span, hint_area);
}

fn draw_suggestions(frame: &mut Frame, area: Rect, commands: &[&Command], selected: usize) {
    let visible = SUGGESTION_VISIBLE_ITEMS.min(commands.len()).max(1);
    let scroll = suggestion_scroll_offset(selected, commands.len(), visible);

    let items: Vec<ListItem> = commands
        .iter()
        .enumerate()
        .skip(scroll)
        .take(visible)
        .map(|(idx, cmd)| {
            let is_sel = idx == selected;
            let name_style = if is_sel {
                Style::default()
                    .fg(ACCENT)
                    .bg(ACCENT_DIM)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(ACCENT)
            };
            let desc_style = Style::default().fg(MUTED);
            let shortcut_style = Style::default().fg(MUTED);

            ListItem::new(Line::from(vec![
                ratatui::text::Span::styled(format!("{:<12}", cmd.name), name_style),
                ratatui::text::Span::styled(cmd.description.to_string(), desc_style),
                ratatui::text::Span::raw("  "),
                ratatui::text::Span::styled(cmd.shortcut.to_string(), shortcut_style),
            ]))
        })
        .collect();

    let list = List::new(items).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Rgb(42, 42, 42)))
            .style(Style::default().bg(SURFACE)),
    );

    frame.render_widget(Clear, area);
    frame.render_widget(list, area);
}

/// Keep `selected` within the visible window of `visible` rows.
fn suggestion_scroll_offset(selected: usize, total: usize, visible: usize) -> usize {
    if total <= visible {
        return 0;
    }
    if selected < visible {
        0
    } else if selected >= total.saturating_sub(visible) {
        total - visible
    } else {
        selected - visible + 1
    }
}

pub fn scroll_to_bottom(app: &mut App, visible_height: u16, term_width: usize) {
    let total_lines: usize = app
        .lines
        .iter()
        .map(|l| line_visual_count(l, term_width))
        .sum();
    let max_scroll = total_lines.saturating_sub(visible_height as usize) as u16;
    app.scroll = max_scroll;
}

fn line_visual_count(line: &OutputLine, term_width: usize) -> usize {
    match line.kind {
        LineKind::ResultTable => line
            .diff
            .as_ref()
            .map(|ops| diff::result_table_visual_line_count(&line.content, ops, term_width))
            .unwrap_or(1),
        _ if line.spans.is_some() => 1,
        _ => line.content.lines().count().max(1),
    }
}

pub fn output_visible_height(total_height: u16, input_text: &str, area_width: u16) -> u16 {
    let input_width = input_text_width(area_width);
    let input_height = input_area_height(input_text, input_width);
    total_height.saturating_sub(input_height)
}
