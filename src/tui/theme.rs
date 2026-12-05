//! Paleta de colores. Tres variantes según lo que soporte la terminal:
//! truecolor (COLORTERM=truecolor/24bit), 16 colores ANSI, o monocromo (NO_COLOR / --no-color).
//! El fondo nunca se pinta salvo en etiquetas y selección, así funciona en terminales claras y oscuras.

use ratatui::style::{Color, Modifier, Style};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    TrueColor,
    Ansi,
    Mono,
}

impl ColorMode {
    pub fn detect(no_color: bool) -> Self {
        if no_color || std::env::var_os("NO_COLOR").is_some() {
            return ColorMode::Mono;
        }
        let ct = std::env::var("COLORTERM").unwrap_or_default().to_lowercase();
        if ct.contains("truecolor") || ct.contains("24bit") { ColorMode::TrueColor } else { ColorMode::Ansi }
    }

    /// Valor para --color (al relanzar con sudo se pierde COLORTERM).
    pub fn arg(self) -> &'static str {
        match self {
            ColorMode::TrueColor => "truecolor",
            ColorMode::Ansi => "ansi",
            ColorMode::Mono => "mono",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Theme {
    pub mode: ColorMode,
    pub accent: Color,
    pub accent2: Color,
    /// Rojo Debian, para el detalle del logo.
    pub debian: Color,
    pub muted: Color,
    pub border: Color,
    pub track: Color,
    pub ok: Color,
    pub warn: Color,
    pub bad: Color,
    pub info: Color,
    pub on_color: Color,
    pub selection: Color,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::Rgb(r, g, b)
}

impl Theme {
    pub fn new(mode: ColorMode) -> Self {
        match mode {
            // inspirada en Tokyo Night: saturación media, se lee sobre fondos claros y oscuros
            ColorMode::TrueColor => Theme {
                mode,
                accent: rgb(122, 162, 247),
                accent2: rgb(187, 154, 247),
                debian: rgb(247, 118, 142),
                muted: rgb(120, 128, 155),
                border: rgb(86, 95, 137),
                track: rgb(59, 66, 97),
                ok: rgb(115, 218, 140),
                warn: rgb(224, 175, 104),
                bad: rgb(247, 118, 142),
                info: rgb(125, 207, 255),
                on_color: rgb(26, 27, 38),
                selection: rgb(61, 89, 161),
            },
            ColorMode::Ansi => Theme {
                mode,
                accent: Color::Blue,
                accent2: Color::Magenta,
                debian: Color::LightRed,
                muted: Color::DarkGray,
                border: Color::DarkGray,
                track: Color::DarkGray,
                ok: Color::Green,
                warn: Color::Yellow,
                bad: Color::LightRed,
                info: Color::Cyan,
                on_color: Color::Black,
                selection: Color::Blue,
            },
            ColorMode::Mono => Theme {
                mode,
                accent: Color::Reset,
                accent2: Color::Reset,
                debian: Color::Reset,
                muted: Color::Reset,
                border: Color::Reset,
                track: Color::Reset,
                ok: Color::Reset,
                warn: Color::Reset,
                bad: Color::Reset,
                info: Color::Reset,
                on_color: Color::Reset,
                selection: Color::Reset,
            },
        }
    }

    pub fn mono(&self) -> bool {
        self.mode == ColorMode::Mono
    }

    pub fn text_muted(&self) -> Style {
        if self.mono() { Style::new().add_modifier(Modifier::DIM) } else { Style::new().fg(self.muted) }
    }

    pub fn border(&self) -> Style {
        Style::new().fg(self.border)
    }

    pub fn title(&self) -> Style {
        Style::new().fg(self.accent).add_modifier(Modifier::BOLD)
    }

    pub fn accent_bold(&self) -> Style {
        Style::new().fg(self.accent).add_modifier(Modifier::BOLD)
    }

    pub fn fg(&self, c: Color) -> Style {
        Style::new().fg(c)
    }

    pub fn bold(&self) -> Style {
        Style::new().add_modifier(Modifier::BOLD)
    }

    pub fn selected(&self) -> Style {
        if self.mono() {
            Style::new().add_modifier(Modifier::REVERSED)
        } else {
            Style::new().bg(self.selection).fg(Color::White).add_modifier(Modifier::BOLD)
        }
    }

    /// Etiqueta con fondo de color (texto oscuro encima).
    pub fn pill(&self, c: Color) -> Style {
        if self.mono() {
            Style::new().add_modifier(Modifier::REVERSED | Modifier::BOLD)
        } else {
            Style::new().bg(c).fg(self.on_color).add_modifier(Modifier::BOLD)
        }
    }

    /// Marca de la aplicación: " ◆ lexibuilder ".
    pub fn brand(&self) -> Style {
        self.pill(self.accent)
    }
}

/// Mezcla de dos colores truecolor (t en 0..1).
pub fn mix(a: Color, b: Color, t: f64) -> Color {
    match (a, b) {
        (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) => {
            let t = t.clamp(0.0, 1.0);
            let m = |x: u8, y: u8| (f64::from(x) + (f64::from(y) - f64::from(x)) * t).round() as u8;
            Color::Rgb(m(r1, r2), m(g1, g2), m(b1, b2))
        }
        _ => a,
    }
}
