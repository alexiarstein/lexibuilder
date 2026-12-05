//! Piezas visuales compartidas: logo, ayudas de teclado, barras, spinner, ventanas.

use ratatui::layout::{Constraint, Flex, Layout, Rect};
use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Clear, Padding, Paragraph, Wrap};

use super::theme::Theme;

pub const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

/// Ayuda de teclado: la tecla como etiqueta y la descripción en gris.
pub fn key_hint<'a>(theme: &Theme, key: &'a str, label: &'a str) -> Vec<Span<'a>> {
    let key_style = if theme.mono() {
        Style::new().add_modifier(Modifier::REVERSED)
    } else {
        Style::new().bg(theme.border).fg(Color::White).add_modifier(Modifier::BOLD)
    };
    vec![Span::styled(format!(" {key} "), key_style), Span::styled(format!(" {label}  "), theme.text_muted())]
}

pub fn footer<'a>(theme: &Theme, keys: &[(&'a str, &'a str)]) -> Paragraph<'a> {
    let mut spans = vec![Span::raw(" ")];
    for (k, l) in keys {
        spans.extend(key_hint(theme, k, l));
    }
    Paragraph::new(Line::from(spans))
}

/// Tarjeta con borde redondeado; con foco, borde grueso del color de acento.
pub fn card<'a>(theme: &Theme, title: &str, focus: bool) -> Block<'a> {
    let (bt, style) = if focus { (BorderType::Thick, theme.accent_bold()) } else { (BorderType::Rounded, theme.border()) };
    let mut spans = vec![Span::raw(" "), Span::styled(title.to_string(), if focus { theme.accent_bold() } else { theme.title() }), Span::raw(" ")];
    if focus {
        spans.insert(0, Span::styled(" ▸", theme.fg(theme.accent)));
    }
    Block::bordered().border_type(bt).border_style(style).title(Line::from(spans)).padding(Padding::horizontal(1))
}

/// Barra de texto ━━━━──── con el porcentaje (sin depender de LineGauge).
pub fn bar<'a>(theme: &Theme, ratio: f64, width: usize, color: Color) -> Vec<Span<'a>> {
    let ratio = ratio.clamp(0.0, 1.0);
    let filled = ((width as f64) * ratio).round() as usize;
    if theme.mono() {
        return vec![Span::raw(format!("[{}{}]", "#".repeat(filled), ".".repeat(width - filled)))];
    }
    vec![Span::styled("━".repeat(filled), Style::new().fg(color)), Span::styled("─".repeat(width - filled), Style::new().fg(theme.track))]
}

/// Barra indeterminada: un tramo que va y viene.
pub fn bounce<'a>(theme: &Theme, tick: u64, width: usize, color: Color) -> Vec<Span<'a>> {
    let seg = (width / 5).max(2);
    let span = width.saturating_sub(seg).max(1);
    let pos = (tick as usize) % (span * 2);
    let start = if pos < span { pos } else { span * 2 - pos };
    vec![
        Span::styled("─".repeat(start), Style::new().fg(theme.track)),
        Span::styled("━".repeat(seg), Style::new().fg(color)),
        Span::styled("─".repeat(width.saturating_sub(start + seg)), Style::new().fg(theme.track)),
    ]
}

/// Rectángulo centrado de tamaño fijo (recortado al área).
pub fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let [r] = Layout::horizontal([Constraint::Length(w.min(area.width))]).flex(Flex::Center).areas(area);
    let [r] = Layout::vertical([Constraint::Length(h.min(area.height))]).flex(Flex::Center).areas(r);
    r
}

/// Ventana emergente con título y líneas.
pub fn popup(f: &mut Frame, area: Rect, title: &str, color: Color, lines: Vec<Line>, width: u16) {
    let inner_w = width.saturating_sub(4).max(1) as usize;
    let h: usize = lines.iter().map(|l| l.width().max(1).div_ceil(inner_w)).sum();
    let r = centered(area, width, h as u16 + 4);
    f.render_widget(Clear, r);
    let block = Block::bordered()
        .border_type(BorderType::Thick)
        .border_style(Style::new().fg(color))
        .title(Line::from(vec![Span::raw(" "), Span::styled(title.to_string(), Style::new().fg(color).add_modifier(Modifier::BOLD)), Span::raw(" ")]))
        .padding(Padding::new(1, 1, 1, 0));
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }).block(block), r);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::theme::ColorMode;

    #[test]
    fn barras_del_ancho_justo() {
        let t = Theme::new(ColorMode::TrueColor);
        for r in [0.0, 0.33, 1.0] {
            let w: usize = bar(&t, r, 20, t.ok).iter().map(|s| s.width()).sum();
            assert_eq!(w, 20);
        }
        for tick in 0..50 {
            let w: usize = bounce(&t, tick, 20, t.ok).iter().map(|s| s.width()).sum();
            assert_eq!(w, 20);
        }
    }
}
