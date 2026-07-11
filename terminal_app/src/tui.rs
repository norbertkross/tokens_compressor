//! Interactive terminal UI event loop.

use std::io::{self, stdout};
use std::time::{Duration, Instant};

use anyhow::Result;
use crossterm::{
    event::{
        self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
        Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind,
    },
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};

use crate::app::App;
use crate::diff;
use crate::input_field::{cursor_down, cursor_up, input_area_height};
use crate::ui::{draw, input_text_width, output_visible_height, scroll_to_bottom};

const TICK_RATE: Duration = Duration::from_millis(120);
const BLINK_RATE: Duration = Duration::from_millis(530);

pub fn run() -> Result<()> {
    let mut terminal = setup_terminal()?;
    let mut app = App::new();
    let mut last_tick = Instant::now();
    let mut last_blink = Instant::now();

    loop {
        let size = terminal.size()?;
        let input_width = input_text_width(size.width);
        app.update_input_scroll(input_width);

        let visible_height = output_visible_height(size.height, &app.input, size.width);
        scroll_to_bottom(&mut app, visible_height, size.width as usize);
        app.clear_expired_copy_feedback();

        terminal.draw(|f| draw(f, &app))?;
        app.poll_async();

        let timeout = TICK_RATE.saturating_sub(last_tick.elapsed());
        if event::poll(timeout)? {
            match event::read()? {
                Event::Key(key) => {
                    if handle_key(&mut app, key, input_width) {
                        break;
                    }
                    app.cursor_visible = true;
                    last_blink = Instant::now();
                }
                Event::Paste(text) => {
                    app.insert_text(&text);
                    app.cursor_visible = true;
                    last_blink = Instant::now();
                }
                Event::Mouse(mouse) => {
                    if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
                        handle_mouse_click(&mut app, size, mouse.column, mouse.row);
                    }
                }
                _ => {}
            }
        }

        if last_tick.elapsed() >= TICK_RATE {
            app.tick_download();
            last_tick = Instant::now();
        }

        if last_blink.elapsed() >= BLINK_RATE {
            app.cursor_visible = !app.cursor_visible;
            last_blink = Instant::now();
        }

        if app.should_quit {
            break;
        }
    }

    teardown_terminal(&mut terminal)?;
    Ok(())
}

fn handle_mouse_click(app: &mut App, size: ratatui::layout::Size, column: u16, row: u16) {
    let input_height = input_area_height(&app.input, input_text_width(size.width));
    let output_height = size.height.saturating_sub(input_height);
    if let Some((text, line_idx)) = diff::compressed_at_copy_click(
        &app.lines,
        size.width as usize,
        app.scroll,
        (0, 0, output_height),
        (column, row),
    ) {
        app.copy_compressed_to_clipboard(&text, line_idx);
    }
}

fn setup_terminal() -> Result<Terminal<CrosstermBackend<io::Stdout>>> {
    enable_raw_mode()?;
    let mut stdout = stdout();
    execute!(
        stdout,
        EnterAlternateScreen,
        EnableBracketedPaste,
        EnableMouseCapture
    )?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    terminal.hide_cursor()?;
    Ok(terminal)
}

fn teardown_terminal(terminal: &mut Terminal<CrosstermBackend<io::Stdout>>) -> Result<()> {
    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        DisableMouseCapture,
        DisableBracketedPaste,
        LeaveAlternateScreen
    )?;
    terminal.show_cursor()?;
    Ok(())
}

fn handle_key(app: &mut App, key: KeyEvent, input_width: usize) -> bool {
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        return handle_ctrl_shortcut(app, key.code);
    }

    if app.show_suggestions() {
        let filtered = app.filtered_commands();
        match key.code {
            KeyCode::Down => {
                app.selected_suggestion = (app.selected_suggestion + 1) % filtered.len();
                return false;
            }
            KeyCode::Up => {
                app.selected_suggestion = if app.selected_suggestion == 0 {
                    filtered.len() - 1
                } else {
                    app.selected_suggestion - 1
                };
                return false;
            }
            KeyCode::Enter if !key.modifiers.contains(KeyModifiers::SHIFT) => {
                if let Some(cmd) = filtered.get(app.selected_suggestion) {
                    let name = cmd.name.to_string();
                    app.execute(&name);
                }
                return false;
            }
            KeyCode::Esc => {
                app.clear_input();
                return false;
            }
            _ => {}
        }
    }

    match key.code {
        KeyCode::Char(c) => {
            app.insert_char(c);
            if app.input.starts_with('/') {
                app.selected_suggestion = 0;
            }
        }
        KeyCode::Backspace => {
            app.backspace();
            if !app.input.starts_with('/') {
                app.selected_suggestion = 0;
            }
        }
        KeyCode::Enter if key.modifiers.contains(KeyModifiers::SHIFT) => {
            app.insert_char('\n');
        }
        KeyCode::Enter => {
            let input = app.input.clone();
            app.execute(&input);
        }
        KeyCode::Left => {
            app.cursor = app.cursor.saturating_sub(1);
        }
        KeyCode::Right => {
            let max = app.input.chars().count();
            if app.cursor < max {
                app.cursor += 1;
            }
        }
        KeyCode::Up => {
            app.cursor = cursor_up(&app.input, app.cursor, input_width);
        }
        KeyCode::Down if !app.show_suggestions() => {
            app.cursor = cursor_down(&app.input, app.cursor, input_width);
        }
        KeyCode::Home => {
            app.cursor = 0;
        }
        KeyCode::End => {
            app.cursor = app.input.chars().count();
        }
        KeyCode::Esc => app.should_quit = true,
        KeyCode::PageUp => app.scroll = app.scroll.saturating_sub(10),
        KeyCode::PageDown => app.scroll = app.scroll.saturating_add(10),
        _ => {}
    }

    false
}

fn handle_ctrl_shortcut(app: &mut App, code: KeyCode) -> bool {
    let cmd = match code {
        KeyCode::Char('h') | KeyCode::Char('H') => "/help",
        KeyCode::Char('c') | KeyCode::Char('C') => "/compress",
        KeyCode::Char('a') | KeyCode::Char('A') => "/analyze",
        KeyCode::Char('l') | KeyCode::Char('L') => "/history",
        KeyCode::Char('s') | KeyCode::Char('S') => "/stats",
        KeyCode::Char('m') | KeyCode::Char('M') => "/models",
        KeyCode::Char('d') | KeyCode::Char('D') => "/setup",
        KeyCode::Char('u') | KeyCode::Char('U') => "/use",
        KeyCode::Char('r') | KeyCode::Char('R') => "/rate",
        KeyCode::Char('e') | KeyCode::Char('E') => "/export",
        KeyCode::Char('x') | KeyCode::Char('X') => "/clear",
        KeyCode::Char('q') | KeyCode::Char('Q') => "/quit",
        _ => return false,
    };
    app.handle_shortcut(cmd);
    cmd == "/quit"
}
