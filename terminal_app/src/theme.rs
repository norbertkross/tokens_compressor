use ratatui::style::Color;

pub const BG: Color = Color::Rgb(15, 15, 15);
pub const SURFACE: Color = Color::Rgb(26, 26, 26);
pub const FOREGROUND: Color = Color::Rgb(232, 232, 232);
pub const MUTED: Color = Color::Rgb(128, 128, 128);
pub const ACCENT: Color = Color::Rgb(124, 58, 237);
pub const ACCENT_DIM: Color = Color::Rgb(91, 42, 175);
pub const ERROR: Color = Color::Rgb(239, 68, 68);
pub const SUCCESS: Color = Color::Rgb(34, 197, 94);
pub const WARNING: Color = Color::Rgb(245, 158, 11);
/// Removed text in the diff view (GitHub-style).
pub const DIFF_DELETE_FG: Color = Color::Rgb(252, 165, 165);
pub const DIFF_DELETE_BG: Color = Color::Rgb(60, 20, 20);
/// Added text in the diff view (rare during compression).
pub const DIFF_INSERT_FG: Color = Color::Rgb(134, 239, 172);
pub const DIFF_INSERT_BG: Color = Color::Rgb(20, 50, 30);
/// Solid blocks in the ANSI Shadow logo.
pub const LOGO_SOLID: Color = Color::Rgb(210, 210, 210);
/// Outline / shadow strokes in the ANSI Shadow logo.
pub const LOGO_SHADOW: Color = Color::Rgb(88, 88, 88);
/// Banner frame lines.
pub const LOGO_BORDER: Color = Color::Rgb(110, 110, 110);

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
