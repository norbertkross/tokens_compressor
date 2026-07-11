//! Welcome banner with ANSI Shadow logo art.

use crate::app::{LineKind, OutputLine};
use crate::theme::VERSION;

const LOGO: &[&str] = &[
    "██████╗ ██████╗ ███╗   ███╗██████╗ ██████╗ ███████╗███████╗███████╗ ██████╗ ██████╗  ",
    "██╔════╝██╔═══██╗████╗ ████║██╔══██╗██╔══██╗██╔════╝██╔════╝██╔════╝██╔═══██╗██╔══██╗",
    "██║     ██║   ██║██╔████╔██║██████╔╝██████╔╝█████╗  ███████╗███████╗██║   ██║██████╔╝",
    "██║     ██║   ██║██║╚██╔╝██║██╔═══╝ ██╔══██╗██╔══╝  ╚════██║╚════██║██║   ██║██╔══██╗",
    "╚██████╗╚██████╔╝██║ ╚═╝ ██║██║     ██║  ██║███████╗███████║███████║╚██████╔╝██║  ██║",
    " ╚═════╝ ╚═════╝ ╚═╝     ╚═╝╚═╝     ╚═╝  ╚═╝╚══════╝╚══════╝╚══════╝ ╚═════╝ ╚═╝  ╚═╝",
];

/// Horizontal padding inside the banner border.
const INNER_PAD_X: usize = 4;
/// Empty rows above/below content inside the border.
const INNER_PAD_Y: usize = 3;
/// Empty rows between the logo and the taglines.
const LOGO_META_GAP: usize = 4;
/// Left margin from the terminal edge when rendering the banner block.
pub const BANNER_MARGIN_LEFT: usize = 2;

fn logo_inner_width() -> usize {
    LOGO.iter().map(|l| l.chars().count()).max().unwrap_or(0)
}

fn frame_inner_width() -> usize {
    let meta_w = [
        format!("TokensCompress - v{VERSION}"),
        "AI Token Optimization Terminal".to_string(),
    ]
    .into_iter()
    .map(|s| s.chars().count())
    .max()
    .unwrap_or(0);

    logo_inner_width().max(meta_w) + INNER_PAD_X * 2
}

/// Build the welcome banner as styled output lines.
pub fn welcome_lines() -> Vec<OutputLine> {
    let inner = frame_inner_width();

    let mut lines = Vec::new();

    lines.push(border_line('╔', '═', '╗', inner, LineKind::LogoBorder));

    for _ in 0..INNER_PAD_Y {
        lines.push(pad_row(inner, LineKind::LogoPad));
    }

    for row in LOGO {
        lines.push(content_row(row, inner, LineKind::Logo));
    }

    for _ in 0..LOGO_META_GAP {
        lines.push(pad_row(inner, LineKind::LogoPad));
    }

    lines.push(centered_content_row(
        &format!("TokensCompress - v{VERSION}"),
        inner,
        LineKind::LogoMeta,
    ));
    lines.push(centered_content_row(
        "AI Token Optimization Terminal",
        inner,
        LineKind::LogoMeta,
    ));

    for _ in 0..INNER_PAD_Y {
        lines.push(pad_row(inner, LineKind::LogoPad));
    }

    lines.push(border_line('╚', '═', '╝', inner, LineKind::LogoBorder));
    lines.push(OutputLine {
        kind: LineKind::Info,
        content: String::new(),
        spans: None,
        diff: None,
    });
    lines.push(OutputLine {
        kind: LineKind::Info,
        content: "Welcome! Type \"/\" to see available commands or \"help\" for more info.".into(),
        spans: None,
        diff: None,
    });

    lines
}

fn border_line(left: char, fill: char, right: char, inner: usize, kind: LineKind) -> OutputLine {
    let mut s = String::new();
    s.push(left);
    s.extend(std::iter::repeat_n(fill, inner));
    s.push(right);
    OutputLine {
        kind,
        content: s,
        spans: None,
        diff: None,
    }
}

fn pad_row(inner: usize, kind: LineKind) -> OutputLine {
    content_row("", inner, kind)
}

fn content_row(text: &str, inner: usize, kind: LineKind) -> OutputLine {
    padded_content_row(text, inner, kind, INNER_PAD_X)
}

fn centered_content_row(text: &str, inner: usize, kind: LineKind) -> OutputLine {
    let text_len = text.chars().count();
    let pad_left = inner.saturating_sub(text_len) / 2;
    padded_content_row(text, inner, kind, pad_left)
}

fn padded_content_row(text: &str, inner: usize, kind: LineKind, pad_left: usize) -> OutputLine {
    let mut s = String::from('║');
    s.push_str(&" ".repeat(pad_left));
    s.push_str(text);
    let used = pad_left + text.chars().count();
    s.push_str(&" ".repeat(inner.saturating_sub(used)));
    s.push('║');
    OutputLine {
        kind,
        content: s,
        spans: None,
        diff: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logo_rows_fit_inner_width() {
        let inner = logo_inner_width();
        for row in LOGO {
            assert!(row.chars().count() <= inner);
        }
    }

    #[test]
    fn framed_row_width_matches_border() {
        let inner = frame_inner_width();
        let row = content_row(LOGO[0], inner, LineKind::Logo);
        assert_eq!(row.content.chars().count(), inner + 2);
    }

    #[test]
    fn meta_rows_are_centered_in_frame() {
        let inner = frame_inner_width();
        let row = centered_content_row("TokensCompress - v0.1.0", inner, LineKind::LogoMeta);
        let text = "TokensCompress - v0.1.0";
        let text_len = text.chars().count();
        let pad_left = inner.saturating_sub(text_len) / 2;
        let pad_right = inner.saturating_sub(pad_left + text_len);
        let expected = format!(
            "║{}{}{}║",
            " ".repeat(pad_left),
            text,
            " ".repeat(pad_right)
        );
        assert_eq!(row.content, expected);
    }

    #[test]
    fn banner_has_vertical_spacing() {
        let lines = welcome_lines();
        let pad_rows = lines.iter().filter(|l| l.kind == LineKind::LogoPad).count();
        assert_eq!(pad_rows, INNER_PAD_Y * 2 + LOGO_META_GAP);
    }
}
