//! Dibujo: bienvenida, asistente, construcción, ventanas emergentes y avisos.

use ratatui::layout::{Alignment, Constraint, Flex, Layout, Margin, Rect};
use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Clear, Padding, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState, Wrap};

use super::app::{App, Job, MENU, Modal, Screen, ToastKind, rel};
use super::form::{Field, Kind, Step};
use super::theme::Theme;
use super::widgets::{SPINNER, bar, bounce, card, footer, key_hint, popup};
use crate::build::{LogKind, StageState, human_duration, human_size};
use crate::catalog;
use crate::config::Origin;

pub const MIN_W: u16 = 60;
pub const MIN_H: u16 = 20;
const AUTHOR: &str = "Alexia Michelle";
const CREDITS: [&str; 4] = ["Desarrollado por Alexia Michelle", "© 2026", "Licencia AGPL-3.0", "https://lexiworks.dev/lexibuilder"];

/// Letras del logo en una grilla de píxeles de 12 de alto (dos por fila de la terminal,
/// con medio bloque). Minúsculas redondeadas: 4 filas de ascendente + 8 de altura x.
const GLYPHS: [(char, [&str; 12]); 8] = [
    ('l', ["##", "##", "##", "##", "##", "##", "##", "##", "##", "##", "##", "##"]),
    ('i', ["..", "##", "##", "..", "##", "##", "##", "##", "##", "##", "##", "##"]),
    ('e', [".......", ".......", ".......", ".......", ".#####.", "#######", "##...##", "#######", "#######", "##.....", "#######", ".#####."]),
    ('x', [".......", ".......", ".......", ".......", "##...##", "##...##", ".##.##.", "..###..", "..###..", ".##.##.", "##...##", "##...##"]),
    ('b', ["##.....", "##.....", "##.....", "##.....", "######.", "#######", "##...##", "##...##", "##...##", "##...##", "#######", "######."]),
    ('u', [".......", ".......", ".......", ".......", "##...##", "##...##", "##...##", "##...##", "##...##", "##...##", "#######", ".######"]),
    ('d', [".....##", ".....##", ".....##", ".....##", ".######", "#######", "##...##", "##...##", "##...##", "##...##", "#######", ".######"]),
    ('r', ["......", "......", "......", "......", "##.###", "######", "###...", "##....", "##....", "##....", "##....", "##...."]),
];

/// Ancho del logo con `gap` columnas entre letras.
fn logo_width(gap: usize) -> usize {
    let word = "lexibuilder";
    word.chars().map(|c| GLYPHS.iter().find(|g| g.0 == c).map_or(0, |g| g.1[0].len())).sum::<usize>() + gap * (word.chars().count() - 1)
}

/// "lexibuilder" grande, con un degradé de arriba abajo en los colores de las capas
/// (azul, violeta, rosa): la palabra también se arma capa por capa.
fn big_logo<'a>(theme: &Theme, gap: usize) -> Vec<Line<'a>> {
    let word = "lexibuilder";
    let pixel = |row: usize, col: usize| -> bool {
        let mut x = col;
        for c in word.chars() {
            let g = GLYPHS.iter().find(|g| g.0 == c).map(|g| g.1).unwrap_or([""; 12]);
            let w = g[0].len();
            if x < w {
                return g[row].as_bytes()[x] == b'#';
            }
            if x < w + gap {
                return false;
            }
            x -= w + gap;
        }
        false
    };
    let color = |row: usize| -> Color {
        let t = row as f64 / 11.0;
        match theme.mode {
            super::theme::ColorMode::TrueColor if t < 0.5 => super::theme::mix(theme.accent, theme.accent2, t * 2.0),
            super::theme::ColorMode::TrueColor => super::theme::mix(theme.accent2, theme.debian, (t - 0.5) * 2.0),
            _ if row < 4 => theme.accent,
            _ if row < 8 => theme.accent2,
            _ => theme.debian,
        }
    };
    let mono = theme.mono();
    let width = logo_width(gap);
    (0..6)
        .map(|r| {
            let (top, bot) = (2 * r, 2 * r + 1);
            let spans: Vec<Span> = (0..width)
                .map(|x| match (pixel(top, x), pixel(bot, x)) {
                    (true, true) if mono => Span::raw("█"),
                    (true, true) => Span::styled("▀", Style::new().fg(color(top)).bg(color(bot))),
                    (true, false) => Span::styled("▀", if mono { Style::new() } else { Style::new().fg(color(top)) }),
                    (false, true) => Span::styled("▄", if mono { Style::new() } else { Style::new().fg(color(bot)) }),
                    (false, false) => Span::raw(" "),
                })
                .collect();
            Line::from(spans)
        })
        .collect()
}

/// Créditos al pie: lo que entre en el ancho (se van cayendo desde el final hacia atrás,
/// salvo el sitio, que es lo último en irse después del nombre).
fn credits<'a>(theme: &Theme, width: usize) -> Line<'a> {
    let pick: &[&[usize]] = &[&[0, 1, 2, 3], &[0, 1, 3], &[0, 3], &[0, 1], &[0]];
    let text = pick
        .iter()
        .map(|idx| idx.iter().map(|&i| CREDITS[i]).collect::<Vec<_>>().join(" · "))
        .find(|t| t.chars().count() <= width)
        .unwrap_or_default();
    Line::styled(text, theme.text_muted()).centered()
}

pub fn draw(f: &mut Frame, app: &mut App, theme: &Theme) {
    let area = f.area();
    if area.width < MIN_W || area.height < MIN_H {
        let msg = format!("Terminal muy chica ({}×{}). Mínimo {MIN_W}×{MIN_H}. Ctrl-C para salir.", area.width, area.height);
        f.render_widget(Paragraph::new(msg).wrap(Wrap { trim: true }), area);
        return;
    }
    match app.screen {
        Screen::Welcome => draw_welcome(f, area, app, theme),
        Screen::Wizard => draw_wizard(f, area, app, theme),
        Screen::Build => draw_build(f, area, app, theme),
    }
    if let Some(t) = &app.toast {
        let color = match t.kind {
            ToastKind::Ok => theme.ok,
            ToastKind::Warn => theme.warn,
            ToastKind::Error => theme.bad,
        };
        draw_toast(f, area, &t.text, color, theme);
    }
    if let Some(m) = app.modal {
        draw_modal(f, area, app, theme, m);
    }
}

fn sep<'a>(theme: &Theme) -> Span<'a> {
    Span::styled("  ·  ", theme.fg(theme.border))
}

/// Encabezado de una línea: marca, distro y, a la derecha, un texto.
fn header(f: &mut Frame, area: Rect, app: &App, theme: &Theme, right: String) {
    let c = &app.cfg;
    let mut spans = vec![
        Span::styled(" ◆ lexibuilder ", theme.brand()),
        Span::raw("  "),
        Span::styled(c.display_title(), Style::new().fg(brand_color(&c.branding.color, theme)).add_modifier(Modifier::BOLD)),
        sep(theme),
        Span::styled(format!("Debian {}", c.base.release), theme.text_muted()),
        sep(theme),
        Span::styled(format!("{}/{}", c.packages.profile, c.packages.desktop), theme.fg(theme.accent2)),
    ];
    if app.dirty() && app.screen != Screen::Build {
        spans.push(sep(theme));
        spans.push(Span::styled("● sin guardar", theme.fg(theme.warn)));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
    if area.width > 100 {
        f.render_widget(Paragraph::new(Line::styled(format!("{right} "), theme.text_muted()).right_aligned()), area);
    }
}

// ═════════════════════════════════════════════════════════════ inicio

/// Color de la marca elegido (ANSI_COLOR) llevado a la paleta de la TUI.
pub fn brand_color(code: &str, theme: &Theme) -> Color {
    match code {
        "1;34" => theme.accent,
        "1;36" => theme.info,
        "1;32" => theme.ok,
        "1;35" => theme.accent2,
        "1;31" => theme.bad,
        "1;33" => theme.warn,
        "0;34" => Color::Blue,
        "0;32" => Color::Green,
        "0;35" => Color::Magenta,
        _ => Color::Reset,
    }
}

/// Color de fondo de una capa: el de la marca, o uno claro si la marca es "sin color".
fn layer_color(c: Color, theme: &Theme) -> Color {
    match (c, theme.mode) {
        (Color::Reset, super::theme::ColorMode::TrueColor) => Color::Rgb(192, 202, 245),
        (Color::Reset, super::theme::ColorMode::Ansi) => Color::Gray,
        _ => c,
    }
}

/// Tu distro como una pirámide de capas sólidas: marca arriba, paquetes en el medio,
/// Debian abajo. Los bordes van en medio bloque (▄ ▀), así cada escalón queda suave.
/// Es la misma figura que el logo que va al instalador gráfico.
fn pyramid<'a>(app: &App, theme: &Theme) -> Vec<Line<'a>> {
    let c = &app.cfg;
    let desktop = catalog::desktop(&c.packages.desktop).map_or(c.packages.desktop.as_str(), |d| d.name);
    let profile = catalog::profile(&c.packages.profile).map_or(c.packages.profile.as_str(), |p| p.name);
    let desktop = if c.has_desktop() { format!(" · {desktop}") } else { String::new() };
    let texts = [
        c.display_title(),
        format!("{profile}{desktop} · {} paquetes", c.all_packages().len()),
        format!("Debian {} · {}", c.base.release, c.base.arch),
    ];
    let mono = theme.mono();
    let colors = [layer_color(brand_color(&c.branding.color, theme), theme), theme.accent2, theme.debian];
    const STEP: usize = 4; // cuánto sobresale cada capa de la de arriba, por lado
    let full = texts.iter().enumerate().map(|(i, t)| t.chars().count() + 6 + 2 * STEP * (2 - i)).max().unwrap_or(30).max(34);
    let widths = [full - 4 * STEP, full - 2 * STEP, full];
    let pad = |n: usize| Span::raw(" ".repeat(n));
    let fg = |c: Color| if mono { Style::new() } else { Style::new().fg(c) };
    let on = |c: Color| if mono { Style::new().add_modifier(Modifier::REVERSED) } else { Style::new().bg(c).fg(theme.on_color) };
    let center = |t: &str, w: usize| {
        let n = t.chars().count();
        let l = w.saturating_sub(n) / 2;
        format!("{}{t}{}", " ".repeat(l), " ".repeat(w.saturating_sub(n + l)))
    };

    let mut lines = Vec::new();
    let side = |w: usize| (full - w) / 2;
    // tapa de arriba
    lines.push(Line::from(vec![pad(side(widths[0])), Span::styled("▄".repeat(widths[0]), fg(colors[0])), pad(side(widths[0]))]));
    for i in 0..3 {
        let w = widths[i];
        let text_style = if i == 0 { on(colors[i]).add_modifier(Modifier::BOLD) } else { on(colors[i]) };
        lines.push(Line::from(vec![pad(side(w)), Span::styled(center(&texts[i], w), text_style), pad(side(w))]));
        if i < 2 {
            // transición: la capa de arriba termina (▀) sobre la de abajo, que asoma a los costados (▄)
            let below = widths[i + 1];
            let joint = if mono { Style::new() } else { Style::new().fg(colors[i]).bg(colors[i + 1]) };
            lines.push(Line::from(vec![
                pad(side(below)),
                Span::styled("▄".repeat(STEP), fg(colors[i + 1])),
                Span::styled("▀".repeat(w), joint),
                Span::styled("▄".repeat(STEP), fg(colors[i + 1])),
                pad(side(below)),
            ]));
        }
    }
    lines.push(Line::styled("▀".repeat(full), fg(colors[2])));
    lines
}

/// Debajo de la pirámide: la ISO y el estado de la configuración.
fn distro_status<'a>(app: &App, theme: &Theme) -> Vec<Line<'a>> {
    let c = &app.cfg;
    let iso = app.proj.iso_path(c);
    let mut v = vec![match std::fs::metadata(&iso) {
        Ok(m) => Line::from(vec![
            Span::styled("◉ ", theme.fg(theme.ok)),
            Span::raw(rel(&app.proj, &iso)),
            Span::styled(format!(" · {}", human_size(m.len())), theme.text_muted()),
        ]),
        Err(_) => Line::from(vec![Span::styled("○ ", theme.text_muted()), Span::styled(format!("{} todavía no existe", c.iso_name()), theme.text_muted())]),
    }];
    let issues = c.validate();
    v.push(if !issues.is_empty() {
        Line::styled(format!("✗ {} cosa(s) por corregir en el asistente", issues.len()), theme.fg(theme.bad))
    } else {
        match app.origin {
            Origin::Default => Line::styled("✦ distro nueva: empezá por Diseñar", theme.fg(theme.accent2)),
            Origin::File if app.dirty() => Line::styled("● cambios sin guardar", theme.fg(theme.warn)),
            Origin::File => {
                let installer = match c.image.installer.as_str() {
                    "grafico" => "instalador gráfico",
                    "consola" => "instalador de consola",
                    _ => "solo live",
                };
                let (mark, privacy, color) =
                    if c.passwordless() { ("✓", "para compartir", theme.ok) } else { ("▲", "lleva contraseñas", theme.warn) };
                Line::from(vec![
                    Span::styled(format!("{mark} "), theme.fg(color)),
                    Span::styled(privacy, theme.fg(color)),
                    Span::styled(format!(" · {installer}"), theme.text_muted()),
                ])
            }
        }
    });
    v
}

/// Por qué una opción del menú no está disponible (None = disponible).
fn menu_blocked(app: &App, i: usize) -> Option<&'static str> {
    match i {
        2 if !app.proj.rootfs_ready() => Some("sin build todavía"),
        3 if !app.iso_exists() => Some("sin ISO todavía"),
        4 if app.is_fresh() => Some("ya es nueva"),
        _ => None,
    }
}

/// Descripciones cortas del menú, para cuando va una opción por línea.
const MENU_SHORT: [&str; 5] = ["marca, paquetes, usuarios", "de cero a la ISO", "shell en el rootfs", "la ISO en QEMU", "distro nueva, con copia"];

/// Fondo suave de la opción elegida (en monocromo y 16 colores alcanza con la barra).
fn band(theme: &Theme) -> Style {
    match theme.mode {
        super::theme::ColorMode::TrueColor => Style::new().bg(super::theme::mix(theme.on_color, theme.selection, 0.25)),
        _ => Style::new(),
    }
}

/// Menú vertical: la opción elegida lleva barra de color y una banda de fondo.
/// `compact` = una línea por opción (terminales bajas o angostas).
fn menu_lines<'a>(app: &App, theme: &Theme, width: usize, compact: bool) -> Vec<Line<'a>> {
    let mut lines = Vec::new();
    for (i, (key, title, desc)) in MENU.iter().enumerate() {
        let selected = i == app.menu;
        let blocked = menu_blocked(app, i);
        let bg = if selected { band(theme) } else { Style::new() };
        let key_style = if selected { theme.pill(theme.accent) } else { theme.pill(theme.border) };
        let title_style = match (selected, blocked.is_some()) {
            (true, _) => theme.accent_bold(),
            (false, true) => theme.text_muted(),
            (false, false) => theme.bold(),
        };
        let bar = || if selected { Span::styled("▌", theme.fg(theme.accent).patch(bg)) } else { Span::raw(" ") };
        let note = match (blocked, i == 1 && !app.system.root) {
            (Some(why), _) => Some((why, theme.muted)),
            (None, true) => Some(("pide sudo", theme.warn)),
            _ => None,
        };
        let mut head = vec![bar(), Span::styled(" ", bg), Span::styled(format!(" {key} "), key_style), Span::styled("  ", bg)];
        // con una sola línea va una descripción corta, o la nota si hay
        let tail = match (compact, note) {
            (_, Some((n, color))) => Some((n.to_string(), theme.fg(color))),
            (true, None) => Some((MENU_SHORT[i].to_string(), theme.text_muted())),
            (false, None) => None,
        };
        head.push(Span::styled(format!("{title:<16}"), title_style.patch(bg)));
        let used: usize = head.iter().map(|s| s.width()).sum();
        let room = width.saturating_sub(used + 1);
        if let Some((t, st)) = tail {
            let t: String = t.chars().take(room).collect();
            let fill = room.saturating_sub(t.chars().count());
            if compact {
                head.push(Span::styled(t, st.patch(bg)));
                head.push(Span::styled(" ".repeat(fill + 1), bg));
            } else {
                // la nota, alineada a la derecha de la banda
                head.push(Span::styled(" ".repeat(fill), bg));
                head.push(Span::styled(t, st.patch(bg)));
                head.push(Span::styled(" ", bg));
            }
        } else {
            head.push(Span::styled(" ".repeat(room + 1), bg));
        }
        lines.push(Line::from(head));
        if compact {
            continue;
        }
        let d: String = desc.chars().take(width.saturating_sub(8)).collect();
        let fill = width.saturating_sub(7 + d.chars().count());
        let desc_style = if selected { Style::new().patch(bg) } else { theme.text_muted() };
        lines.push(Line::from(vec![bar(), Span::styled("      ", bg), Span::styled(d, desc_style), Span::styled(" ".repeat(fill), bg)]));
        if i + 1 < MENU.len() {
            lines.push(Line::raw(""));
        }
    }
    lines
}

/// Barra de estado: lo que entra según el ancho, de lo más a lo menos importante.
fn status_bar<'a>(app: &App, theme: &Theme, width: u16, with_author: bool) -> Line<'a> {
    let s = &app.system;
    let h = &app.host;
    let mark = |ok: bool, t: &str| Span::styled(format!("{t} {}", if ok { "✓" } else { "✗" }), if ok { theme.text_muted() } else { theme.fg(theme.warn) });
    let groups: Vec<Vec<Span>> = vec![
        vec![Span::styled(format!(" {}@{} ", s.user, s.host), theme.text_muted()), if s.root { Span::styled("root", theme.fg(theme.ok)) } else { Span::styled("sin root", theme.fg(theme.warn)) }],
        vec![match h.install_hint() {
            None => Span::styled("herramientas ✓", theme.fg(theme.ok)),
            Some(_) => Span::styled(format!("faltan: {}", h.missing_packages().join(" ")), theme.fg(theme.bad)),
        }],
        vec![mark(h.qemu(), "QEMU"), Span::raw("  "), mark(h.kvm, "KVM"), Span::raw("  "), mark(h.ovmf.is_some(), "UEFI")],
    ];
    // si no hay lugar para la línea de créditos, al menos el nombre va acá
    let mut groups = groups;
    if with_author {
        groups.push(vec![Span::styled(format!("© 2026 {AUTHOR}"), theme.text_muted())]);
    }
    let dir = app.proj.root.display().to_string();
    let dir = match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && dir.starts_with(&home) => format!("~{}", &dir[home.len()..]),
        _ => dir,
    };
    groups.push(vec![Span::styled(format!("▸ {dir}"), theme.text_muted())]);
    let mut spans: Vec<Span> = Vec::new();
    let mut used = 0usize;
    for (i, g) in groups.into_iter().enumerate() {
        let w: usize = g.iter().map(Span::width).sum::<usize>() + if i > 0 { 5 } else { 0 };
        if used + w > width as usize {
            break;
        }
        if i > 0 {
            spans.push(sep(theme));
        }
        used += w;
        spans.extend(g);
    }
    Line::from(spans)
}

fn draw_welcome(f: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let [main, status, foot] = Layout::vertical([Constraint::Fill(1), Constraint::Length(1), Constraint::Length(1)]).areas(area);

    // el centro: pirámide y menú, lado a lado si entran, si no uno abajo del otro
    let stack = pyramid(app, theme);
    let stack_w = stack.iter().map(Line::width).max().unwrap_or(34) as u16;
    let status_lines = distro_status(app, theme);
    let mut hero = stack;
    hero.push(Line::raw(""));
    hero.extend(status_lines);
    let hero_w = hero.iter().map(Line::width).max().unwrap_or(0) as u16;
    let menu_w: u16 = 52;
    let wide = main.width >= stack_w.max(40) + menu_w + 10;
    let menu = if wide {
        let mut m = vec![Line::styled("  ¿Qué hacemos?", theme.bold()), Line::raw("")];
        m.extend(menu_lines(app, theme, menu_w as usize, false));
        m
    } else {
        menu_lines(app, theme, main.width.saturating_sub(4).min(menu_w) as usize, true)
    };
    let center_h = if wide { hero.len().max(menu.len()) } else { hero.len() + 1 + menu.len() } as u16;

    // arriba del centro: el logo grande, o una línea de título; abajo, los créditos.
    // Todo junto en un bloque centrado (en terminales grandes no se desparrama).
    let gap = if main.width as usize >= logo_width(2) + 4 { 2 } else { 1 };
    let logo_fits = main.width as usize >= logo_width(gap) + 2;
    // de más a menos: logo + créditos, título + créditos, título solo (pegado), nada
    let h = main.height;
    let (top_h, sep, credits) = if logo_fits && h >= 7 + 1 + center_h + 2 {
        (7, 1, true)
    } else if h >= 1 + 1 + center_h + 2 {
        (1, 1, true)
    } else if h >= 1 + center_h {
        (1, u16::from(h > 1 + center_h), false)
    } else {
        (0, 0, false)
    };
    let block_h = (top_h + sep + center_h + if credits { 2 } else { 0 }).min(h);
    let [block] = Layout::vertical([Constraint::Length(block_h)]).flex(Flex::Center).areas(main);
    let [top, _, center, _, credits_area] = Layout::vertical([
        Constraint::Length(top_h),
        Constraint::Length(sep),
        Constraint::Length(center_h),
        Constraint::Length(if credits { 1 } else { 0 }),
        Constraint::Length(if credits { 1 } else { 0 }),
    ])
    .areas(block);

    let version = Span::styled(format!("v{}", env!("CARGO_PKG_VERSION")), theme.text_muted());
    let tagline = Span::styled("armá tu distro, capa por capa", theme.text_muted().add_modifier(Modifier::ITALIC));
    if top_h == 7 {
        let mut lines = big_logo(theme, gap);
        lines.push(Line::from(vec![tagline, Span::styled("  ·  ", theme.fg(theme.border)), version]));
        f.render_widget(Paragraph::new(lines).alignment(Alignment::Center), top);
    } else if top_h == 1 {
        let line = Line::from(vec![Span::styled(" ◆ lexibuilder ", theme.brand()), Span::raw("  "), tagline, Span::styled("  ·  ", theme.fg(theme.border)), version]);
        f.render_widget(Paragraph::new(line).alignment(Alignment::Center), top);
    }

    if wide {
        let [_, left, _, right, _] = Layout::horizontal([
            Constraint::Fill(1),
            Constraint::Length(hero_w.max(stack_w)),
            Constraint::Length(8),
            Constraint::Length(menu_w),
            Constraint::Fill(1),
        ])
        .areas(center);
        // la pirámide centrada en alto respecto del menú
        let [left] = Layout::vertical([Constraint::Length(hero.len() as u16)]).flex(Flex::Center).areas(left);
        f.render_widget(Paragraph::new(hero).alignment(Alignment::Center), left);
        f.render_widget(Paragraph::new(menu), right);
    } else {
        let [hero_area, _, menu_area] =
            Layout::vertical([Constraint::Length(hero.len() as u16), Constraint::Length(1), Constraint::Length(menu.len() as u16)]).areas(center);
        f.render_widget(Paragraph::new(hero).alignment(Alignment::Center), hero_area);
        let w = menu.iter().map(Line::width).max().unwrap_or(0) as u16;
        let [menu_area] = Layout::horizontal([Constraint::Length(w)]).flex(Flex::Center).areas(menu_area);
        f.render_widget(Paragraph::new(menu), menu_area);
    }

    if credits {
        f.render_widget(Paragraph::new(self::credits(theme, credits_area.width.saturating_sub(2) as usize)), credits_area);
    }

    f.render_widget(Paragraph::new(status_bar(app, theme, area.width, !credits)), status);
    let mut keys = vec![("↑↓", "elegir"), ("Enter", "abrir")];
    if area.width >= 94 {
        keys.push(("d c t p n", "atajos"));
    }
    if area.width >= 72 {
        keys.push(("r", "re-verificar"));
    }
    keys.extend([("F1", "ayuda"), ("q", "salir")]);
    f.render_widget(footer(theme, &keys), foot);
}

// ═════════════════════════════════════════════════════════════ asistente

fn draw_wizard(f: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let [head, _, body, foot] = Layout::vertical([Constraint::Length(1), Constraint::Length(1), Constraint::Fill(1), Constraint::Length(1)]).areas(area);
    header(f, head, app, theme, format!("paso {}/{}", app.wiz.step + 1, Step::ALL.len()));
    let body = body.inner(Margin::new(1, 0));
    let side_w = if body.width >= 96 { 28 } else { 22 };
    let [side, main] = Layout::horizontal([Constraint::Length(side_w), Constraint::Fill(1)]).spacing(1).areas(body);
    draw_sidebar(f, side, app, theme);

    let step = app.step();
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(theme.border())
        .title(Line::from(vec![
            Span::raw(" "),
            Span::styled(format!("{} {}", step.icon(), step.title()), theme.title()),
            Span::raw(" "),
        ]))
        .padding(Padding::new(2, 2, 1, 0));
    let inner = block.inner(main);
    f.render_widget(block, main);
    let [sub, _, content, help] = Layout::vertical([Constraint::Length(1), Constraint::Length(1), Constraint::Fill(1), Constraint::Length(3)]).areas(inner);
    f.render_widget(Paragraph::new(Span::styled(step.subtitle(), theme.text_muted())), sub);

    match step {
        Step::Profile => draw_profiles(f, content, app, theme),
        Step::Desktop => draw_desktops(f, content, app, theme),
        Step::Packages => draw_packages(f, content, app, theme),
        Step::Summary => draw_summary(f, content, app, theme),
        _ => draw_fields(f, content, app, theme),
    }
    draw_help(f, help, app, theme);
    draw_wizard_footer(f, foot, app, theme);
}

fn draw_sidebar(f: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let issues = app.cfg.validate();
    let mut lines = Vec::new();
    for (i, s) in Step::ALL.iter().enumerate() {
        let bad = s.section().is_some_and(|sec| issues.iter().any(|x| x.section == sec));
        let current = i == app.wiz.step;
        let (mark, color) = if bad {
            ("✗", theme.bad)
        } else if app.wiz.visited[i] || current {
            ("✓", theme.ok)
        } else {
            ("·", theme.muted)
        };
        let text = format!(" {} {:<width$}", i + 1, s.title(), width = area.width.saturating_sub(7) as usize);
        let line = if current {
            Line::from(vec![Span::styled(format!(" {mark}"), theme.selected()), Span::styled(text, theme.selected())])
        } else {
            Line::from(vec![Span::styled(format!(" {mark}"), theme.fg(color)), Span::styled(text, if bad { theme.fg(theme.bad) } else { Style::new() })])
        };
        lines.push(line);
    }
    lines.push(Line::raw(""));
    let n = app.cfg.all_packages().len();
    lines.push(Line::from(vec![Span::styled(" ▤ ", theme.fg(theme.accent2)), Span::styled(format!("{n} paquetes"), theme.text_muted())]));
    if !issues.is_empty() {
        lines.push(Line::from(vec![Span::styled(" ✗ ", theme.fg(theme.bad)), Span::styled(format!("{} por corregir", issues.len()), theme.fg(theme.bad))]));
    }
    // cómo moverse entre pasos (si entra)
    let nav = [("⇧Tab", "anterior"), ("Tab", "siguiente"), ("1…0", "ir directo")];
    // alto útil: sin los bordes ni el margen de arriba y abajo
    let inner = (area.height as usize).saturating_sub(4);
    if inner >= lines.len() + nav.len() + 1 {
        let pad = inner - lines.len() - nav.len();
        lines.extend(std::iter::repeat_n(Line::raw(""), pad));
        for (k, d) in nav {
            lines.push(Line::from(vec![Span::styled(format!(" {k:<6}"), theme.fg(theme.accent)), Span::styled(d, theme.text_muted())]));
        }
    }
    let block = Block::bordered().border_type(BorderType::Rounded).border_style(theme.border()).padding(Padding::vertical(1));
    f.render_widget(Paragraph::new(lines).block(block), area);
}

/// Valor de un campo como spans (con cursor si está en edición).
fn value_spans<'a>(app: &App, theme: &Theme, field: Field, focused: bool) -> Vec<Span<'a>> {
    let cfg = &app.cfg;
    match field.kind() {
        Kind::Text | Kind::Secret => {
            let secret = field.kind() == Kind::Secret && !app.wiz.reveal;
            let raw = if focused { app.wiz.buf.clone() } else { field.text(cfg) };
            let shown: String = if secret { "•".repeat(raw.chars().count()) } else { raw.clone() };
            if !focused {
                return if shown.is_empty() { vec![Span::styled("(vacío)", theme.text_muted())] } else { vec![Span::raw(shown)] };
            }
            let chars: Vec<char> = shown.chars().collect();
            let cur = app.wiz.cursor.min(chars.len());
            let before: String = chars[..cur].iter().collect();
            let at: String = chars.get(cur).map_or(" ".to_string(), |c| c.to_string());
            let after: String = chars.get(cur + 1..).map(|s| s.iter().collect()).unwrap_or_default();
            let cursor = if theme.mono() { Style::new().add_modifier(Modifier::REVERSED) } else { Style::new().bg(theme.accent).fg(theme.on_color) };
            vec![Span::styled(before, theme.bold()), Span::styled(at, cursor), Span::styled(after, theme.bold())]
        }
        Kind::Choice => {
            let cur = field.text(cfg);
            let desc = field.options(cfg).into_iter().find(|(v, _)| *v == cur).map(|(_, d)| d).unwrap_or_default();
            let arrow = if focused { theme.accent_bold() } else { theme.text_muted() };
            vec![
                Span::styled("‹ ", arrow),
                Span::styled(cur, if focused { theme.bold() } else { Style::new() }),
                Span::styled(" ›", arrow),
                Span::styled(format!("  {desc}"), theme.text_muted()),
            ]
        }
        Kind::Toggle | Kind::Check | Kind::Radio => {
            let on = field.is_on(cfg, &app.run);
            let (mark, label) = match (field.kind(), on) {
                (Kind::Radio, true) => ("◉", ""),
                (Kind::Radio, false) => ("○", ""),
                (_, true) => ("[✓]", " sí"),
                (_, false) => ("[ ]", " no"),
            };
            let style = if on { theme.fg(theme.ok).add_modifier(Modifier::BOLD) } else { theme.text_muted() };
            vec![Span::styled(mark, style), Span::styled(label, if on { Style::new() } else { theme.text_muted() })]
        }
    }
}

fn row<'a>(app: &App, theme: &Theme, field: Field, focused: bool, label_w: usize) -> Line<'a> {
    let pointer = if focused { Span::styled("› ", theme.accent_bold()) } else { Span::raw("  ") };
    let label_style = if focused { theme.accent_bold() } else { Style::new() };
    let mut spans = vec![pointer, Span::styled(format!("{:<label_w$}", field.label(&app.cfg)), label_style)];
    spans.extend(value_spans(app, theme, field, focused));
    Line::from(spans)
}

/// Pasos de formulario simples: una fila por campo.
fn draw_fields(f: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let fields = app.fields();
    let label_w = fields.iter().map(|x| x.label(&app.cfg).chars().count()).max().unwrap_or(10) + 3;
    let mut lines = Vec::new();
    for (i, field) in fields.iter().enumerate() {
        if let Field::Component(0) = field {
            lines.push(Line::raw(""));
            lines.push(Line::styled("  Componentes del repositorio", theme.text_muted().add_modifier(Modifier::BOLD)));
        }
        let mut line = row(app, theme, *field, i == app.wiz.focus, label_w);
        if let Field::Component(c) = field {
            line.spans.push(Span::styled(format!("   {}", catalog::COMPONENTS[*c].1), theme.text_muted()));
        }
        lines.push(line);
        if !matches!(field, Field::Component(_)) {
            lines.push(Line::raw(""));
        }
    }

    // vistas previas según el paso
    let c = &app.cfg;
    let preview: Vec<Line> = match app.step() {
        Step::Identity => vec![
            Line::from(vec![Span::styled("ISO      ", theme.text_muted()), Span::raw(c.iso_name())]),
            Line::from(vec![Span::styled("Volumen  ", theme.text_muted()), Span::raw(c.volume_id())]),
            Line::from(vec![Span::styled("ID       ", theme.text_muted()), Span::raw(format!("{} (ID_LIKE=debian)", c.os_id()))]),
            Line::styled("La presentación (nombre visible, color, bienvenida) está en el paso Marca.", theme.text_muted()),
        ],
        Step::Branding => {
            let brand = Style::new().fg(brand_color(&c.branding.color, theme)).add_modifier(Modifier::BOLD);
            let k = |t: &'static str| Span::styled(format!("{t:<12}"), theme.text_muted());
            let mut v = vec![
                Line::styled("Así se va a ver", theme.text_muted().add_modifier(Modifier::BOLD)),
                Line::from(vec![k("GRUB"), Span::styled(format!(" {} ", c.display_title()), theme.selected())]),
                Line::from(vec![k("Arranque"), Span::raw("Welcome to "), Span::styled(c.display_title(), brand), Span::raw("!")]),
                Line::from(vec![k("Login"), Span::raw(format!("{} {} tty1", c.display_title(), c.distro.hostname)), Span::styled(format!("   {} login: _", c.distro.hostname), theme.text_muted())]),
            ];
            let motd = c.motd();
            match motd.trim() {
                "" if app.proj.overlay.join("etc/motd").is_file() => v.push(Line::from(vec![k("Bienvenida"), Span::styled("la de overlay/etc/motd", theme.text_muted())])),
                "" => v.push(Line::from(vec![k("Bienvenida"), Span::styled("(nada)", theme.text_muted())])),
                _ => {
                    v.push(Line::from(vec![k("Bienvenida"), Span::raw(c.branding.motd.clone())]));
                    if app.proj.overlay.join("etc/motd").is_file() {
                        v.push(Line::styled("▲ overlay/etc/motd existe y tiene prioridad sobre este mensaje.", theme.fg(theme.warn)));
                    }
                }
            }
            v
        }
        Step::Base => {
            let suites = if catalog::has_updates(&c.base.release) {
                format!("{0}, {0}-updates, {0}-security", c.base.release)
            } else {
                format!("{} (sin -updates ni -security)", c.base.release)
            };
            vec![Line::from(vec![Span::styled("Suites APT  ", theme.text_muted()), Span::raw(suites)])]
        }
        Step::Users => privacy_lines(app, theme),
        Step::Image => {
            let base = std::fs::read_to_string(&app.proj.base_stamp).ok();
            let cached = match base {
                Some(s) if s.trim() == c.base_stamp() => Span::styled("✓ en caché, no se vuelve a descargar", theme.fg(theme.ok)),
                Some(_) => Span::styled("se rehace (cambió release o mirror)", theme.fg(theme.warn)),
                None => Span::styled("todavía no existe: se crea con debootstrap", theme.text_muted()),
            };
            let installer = match c.image.installer.as_str() {
                "grafico" => Line::from(vec![
                    Span::styled("Para instalar ", theme.text_muted()),
                    Span::styled(format!("ícono \"Instalar {}\"", c.display_name()), theme.fg(theme.accent2)),
                    Span::raw(" o "),
                    Span::styled(format!("sudo {}", c.install_command()), theme.fg(theme.accent2)),
                ]),
                "consola" => Line::from(vec![
                    Span::styled("Para instalar ", theme.text_muted()),
                    Span::styled(format!("sudo {}", c.install_command()), theme.fg(theme.accent2)),
                    Span::styled("  (GPT, UEFI y BIOS)", theme.text_muted()),
                ]),
                _ => Line::from(vec![Span::styled("Para instalar ", theme.text_muted()), Span::styled("no se puede: solo live", theme.fg(theme.warn))]),
            };
            vec![
                installer,
                Line::raw(""),
                Line::from(vec![Span::styled("overlay/      ", theme.text_muted()), Span::raw(format!("{} archivo(s) se copian tal cual al rootfs", app.proj.overlay_files()))]),
                Line::from(vec![Span::styled("hooks/        ", theme.text_muted()), Span::raw(format!("{} script(s) .sh corren dentro del chroot en cada build", app.proj.hook_files().len()))]),
                Line::from(vec![Span::styled("Sistema base  ", theme.text_muted()), cached]),
            ]
        }
        _ => vec![],
    };
    let pw = area.width.max(1) as usize;
    let ph = preview.iter().map(|l| l.width().max(1).div_ceil(pw)).sum::<usize>() as u16;
    let [top, _, bottom] = Layout::vertical([Constraint::Fill(1), Constraint::Length(1), Constraint::Length(ph)]).areas(area);
    f.render_widget(Paragraph::new(lines), top);
    if ph > 0 {
        f.render_widget(Paragraph::new(preview).wrap(Wrap { trim: true }), bottom);
    }
}

/// Qué viaja en la ISO (paso Usuarios).
fn privacy_lines<'a>(app: &App, theme: &Theme) -> Vec<Line<'a>> {
    let c = &app.cfg;
    let mut v = if c.passwordless() {
        vec![
            Line::styled("✓ Lista para compartir: la ISO no lleva ninguna contraseña.", theme.fg(theme.ok).add_modifier(Modifier::BOLD)),
            Line::styled(
                match c.live_user() {
                    Some(u) => format!("  {u} entra sin contraseña y usa sudo sin contraseña · root bloqueado"),
                    None => "  root bloqueado".to_string(),
                },
                theme.text_muted(),
            ),
        ]
    } else {
        vec![
            Line::styled("▲ La ISO lleva tus contraseñas (cifradas, pero se pueden adivinar).", theme.fg(theme.warn).add_modifier(Modifier::BOLD)),
            Line::styled("  Para distribuirla, activá \"Para compartir\".", theme.text_muted()),
        ]
    };
    v.push(Line::styled("Siempre se limpian: historial de comandos, logs del build, claves SSH y machine-id.", theme.text_muted()));
    v
}

fn draw_profiles(f: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let n = catalog::PROFILES.len();
    let cells = Layout::vertical(vec![Constraint::Length(5); n]).split(area);
    for (i, (p, cell)) in catalog::PROFILES.iter().zip(cells.iter()).enumerate() {
        let focused = i == app.wiz.focus;
        let chosen = app.cfg.packages.profile == p.id;
        let mut block = card(theme, &format!("{} {}", p.icon, p.name), focused);
        if chosen {
            block = block.title_bottom(Line::styled(" ◉ elegido ", theme.fg(theme.ok)).right_aligned());
        }
        let pkgs = if p.packages.is_empty() { "Grupos a elección en el paso Paquetes".to_string() } else { format!("{} paquetes: {}", p.packages.len(), p.packages.join(" ")) };
        let lines = vec![Line::styled(p.desc, if focused { Style::new() } else { theme.text_muted() }), Line::styled(pkgs, theme.text_muted())];
        f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }).block(block), *cell);
    }
}

fn draw_desktops(f: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let n = catalog::DESKTOPS.len() as u16;
    let [list, _, detail] = Layout::vertical([Constraint::Length(n), Constraint::Length(1), Constraint::Fill(1)]).areas(area);
    let lines: Vec<Line> = catalog::DESKTOPS
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let focused = i == app.wiz.focus;
            let pointer = if focused { Span::styled("› ", theme.accent_bold()) } else { Span::raw("  ") };
            let mut spans = vec![pointer];
            spans.extend(value_spans(app, theme, Field::Desktop(i), focused).into_iter().take(1));
            spans.push(Span::styled(format!(" {:<12}", d.name), if focused { theme.accent_bold() } else { theme.bold() }));
            spans.push(Span::styled(d.desc, theme.text_muted()));
            Line::from(spans)
        })
        .collect();
    f.render_widget(Paragraph::new(lines), list);
    if let Some(d) = catalog::DESKTOPS.get(app.wiz.focus) {
        let text = if d.packages.is_empty() {
            vec![Line::styled("Sin entorno gráfico: arranca en consola. Ideal para servidores, rescate o equipos viejos.", theme.text_muted())]
        } else {
            vec![
                Line::from(vec![Span::styled(format!("{} suma {} paquetes ", d.name, d.packages.len()), theme.bold()), Span::styled("(más sus dependencias, sin recomendados)", theme.text_muted())]),
                Line::styled(d.packages.join(" "), theme.fg(theme.accent2)),
                Line::raw(""),
                Line::styled("Para probarlo en QEMU se usan 2 GB de RAM y video virtio.", theme.text_muted()),
            ]
        };
        f.render_widget(Paragraph::new(text).wrap(Wrap { trim: true }), detail);
    }
}

fn draw_packages(f: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let fields = app.fields();
    let mut lines = Vec::new();
    if app.cfg.is_custom() {
        lines.push(Line::styled("  Grupos (Espacio marca · a todos · n ninguno)", theme.text_muted().add_modifier(Modifier::BOLD)));
        let w = catalog::GROUPS.iter().map(|g| g.packages.join(" ").chars().count()).max().unwrap_or(10) + 2;
        for (i, field) in fields.iter().enumerate() {
            if let Field::Group(g) = field {
                let focused = i == app.wiz.focus;
                let pointer = if focused { Span::styled("› ", theme.accent_bold()) } else { Span::raw("  ") };
                let mut spans = vec![pointer];
                spans.extend(value_spans(app, theme, *field, focused).into_iter().take(1));
                spans.push(Span::styled(format!(" {:<w$}", field.label(&app.cfg)), if focused { theme.accent_bold() } else { Style::new() }));
                spans.push(Span::styled(catalog::GROUPS[*g].desc, theme.text_muted()));
                lines.push(Line::from(spans));
            }
        }
        lines.push(Line::raw(""));
    } else {
        let p = catalog::profile(&app.cfg.packages.profile);
        lines.push(Line::from(vec![
            Span::styled("  Perfil ", theme.text_muted()),
            Span::styled(p.map_or("?", |p| p.name), theme.bold()),
            Span::styled(" ya trae sus paquetes. Para elegir de a uno: perfil Personalizada.", theme.text_muted()),
        ]));
        lines.push(Line::raw(""));
    }
    let extra_idx = fields.iter().position(|f| *f == Field::Extra).unwrap_or(0);
    lines.push(row(app, theme, Field::Extra, extra_idx == app.wiz.focus, 18));
    let top_h = lines.len() as u16 + 1;

    let sets = app.cfg.package_sets();
    let inner_w = area.width.saturating_sub(4).max(1) as usize;
    let res_h: usize = 3 + sets.iter().filter(|s| !s.packages.is_empty()).map(|s| (11 + s.packages.join(" ").chars().count()).div_ceil(inner_w)).sum::<usize>();
    let [top, bottom] = Layout::vertical([Constraint::Length(top_h), Constraint::Max(res_h as u16)]).areas(area);
    f.render_widget(Paragraph::new(lines), top);

    let mut res = vec![Line::styled(format!("Se instalan {} paquetes", app.cfg.all_packages().len()), theme.bold())];
    for s in sets.iter().filter(|s| !s.packages.is_empty()) {
        res.push(Line::from(vec![Span::styled(format!("{:<11}", s.label), theme.fg(theme.accent2)), Span::styled(s.packages.join(" "), theme.text_muted())]));
    }
    f.render_widget(Paragraph::new(res).wrap(Wrap { trim: true }).block(card(theme, "Resultado", false)), bottom);
}

fn draw_summary(f: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let c = &app.cfg;
    let issues = c.validate();
    let k = |t: &'static str| Span::styled(format!("{t:<14}"), theme.text_muted());
    let desktop = catalog::desktop(&c.packages.desktop).map_or("?", |d| d.name);
    let profile = catalog::profile(&c.packages.profile).map_or("?", |p| p.name);
    let user = match (c.users.public, c.live_user()) {
        (true, Some(u)) => format!("{u} sin contraseña · root bloqueado"),
        (false, Some(u)) => format!("{u} (sudo) · root {}", if c.users.root_password.is_empty() { "bloqueado" } else { "con contraseña" }),
        (_, None) => format!("solo root{}", if c.users.root_password.is_empty() { " (bloqueado)" } else { "" }),
    };
    let auto = if c.users.autologin { format!(" · entra solo {}", c.live_user().unwrap_or("root")) } else { String::new() };
    let installer = catalog::INSTALLERS.iter().find(|(v, _)| *v == c.image.installer).map_or("?", |(_, d)| *d);
    let privacy = if c.passwordless() {
        Span::styled("✓ para compartir: sin contraseñas ni datos tuyos", theme.fg(theme.ok))
    } else {
        Span::styled("▲ lleva contraseñas: no la compartas", theme.fg(theme.warn))
    };
    let mut lines = vec![
        Line::from(vec![k("Distro"), Span::styled(c.display_title(), Style::new().fg(brand_color(&c.branding.color, theme)).add_modifier(Modifier::BOLD)), Span::styled(format!("  ({}, {})", c.os_id(), c.iso_name()), theme.text_muted())]),
        Line::from(vec![k("Hostname"), Span::raw(c.distro.hostname.clone())]),
        Line::from(vec![k("Base"), Span::raw(format!("Debian {} {} · {}", c.base.release, c.base.arch, c.base.components.join(" ")))]),
        Line::from(vec![k("Mirror"), Span::raw(c.base.mirror.clone())]),
        Line::from(vec![k("Perfil"), Span::raw(format!("{profile} · escritorio {desktop}"))]),
        Line::from(vec![k("Paquetes"), Span::styled(format!("{}", c.all_packages().len()), theme.fg(theme.accent2)), Span::styled(" (ver el paso Paquetes)", theme.text_muted())]),
        Line::from(vec![k("Región"), Span::raw(format!("{} · {} · teclado {}", c.locale.lang, c.locale.timezone, c.locale.keyboard))]),
        Line::from(vec![k("Usuarios"), Span::raw(user), Span::styled(auto, theme.text_muted())]),
        Line::from(vec![k("Privacidad"), privacy]),
        Line::from(vec![k("Instalador"), Span::raw(installer.to_string())]),
        Line::from(vec![k("Imagen"), Span::raw(format!("squashfs {} · {}", c.image.compression, if c.image.strip_docs { "sin documentación" } else { "con documentación" }))]),
        Line::from(vec![k("Salida"), Span::styled(rel(&app.proj, &app.proj.iso_path(c)), theme.fg(theme.accent))]),
        Line::raw(""),
    ];
    lines.push(row(app, theme, Field::PauseShell, app.wiz.focus == 0, 30));
    lines.push(row(app, theme, Field::ForceBootstrap, app.wiz.focus == 1, 30));
    lines.push(Line::raw(""));
    if issues.is_empty() {
        let mut l = vec![Span::styled("✓ Todo listo. ", theme.fg(theme.ok).add_modifier(Modifier::BOLD))];
        l.extend(key_hint(theme, "Enter", "construir la ISO"));
        if !app.system.root {
            l.push(Span::styled("(se va a pedir sudo)", theme.fg(theme.warn)));
        }
        lines.push(Line::from(l));
        lines.push(Line::styled("  ¿Cambiar algo? ⇧Tab vuelve un paso; el número del paso va directo.", theme.text_muted()));
    } else {
        lines.push(Line::styled(format!("✗ Hay {} cosa(s) por corregir antes de construir:", issues.len()), theme.fg(theme.bad).add_modifier(Modifier::BOLD)));
        for i in &issues {
            let step = Step::ALL.iter().find(|s| s.section() == Some(i.section)).map_or("", |s| s.title());
            lines.push(Line::from(vec![Span::styled(format!("  {step}: "), theme.fg(theme.bad)), Span::raw(i.msg.clone())]));
        }
    }
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
}

fn draw_help(f: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let Some(field) = app.focused() else { return };
    let text = field.help(&app.cfg);
    let block = Block::new().borders(ratatui::widgets::Borders::TOP).border_style(theme.border());
    f.render_widget(
        Paragraph::new(Line::from(vec![Span::styled("ⓘ  ", theme.fg(theme.info)), Span::styled(text, theme.text_muted())])).wrap(Wrap { trim: true }).block(block),
        area,
    );
}

fn draw_wizard_footer(f: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let mut keys: Vec<(&str, &str)> = vec![("↑↓", "campo"), ("⇧Tab Tab", "paso")];
    match app.focused().map(Field::kind) {
        Some(Kind::Text) => keys.push(("Enter", "siguiente")),
        Some(Kind::Secret) => keys.extend([("Enter", "siguiente"), ("^R", if app.wiz.reveal { "ocultar" } else { "ver" })]),
        Some(Kind::Choice) => keys.push(("←→", "cambiar")),
        Some(Kind::Toggle | Kind::Check) => keys.push(("Espacio", "marcar")),
        Some(Kind::Radio) => keys.push(("Enter", "elegir")),
        None => {}
    }
    if app.step() == Step::Summary {
        keys.push(("Enter", "construir"));
    }
    keys.extend([("^S", "guardar"), ("Esc", "inicio"), ("F1", "ayuda")]);
    f.render_widget(footer(theme, &keys), area);
}

// ═════════════════════════════════════════════════════════════ construcción

fn draw_build(f: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let [head, _, body, foot] = Layout::vertical([Constraint::Length(1), Constraint::Length(1), Constraint::Fill(1), Constraint::Length(1)]).areas(area);
    let Some(b) = app.build.as_ref() else { return };
    header(f, head, app, theme, format!("⏱ {}", human_duration(b.elapsed())));
    let body = body.inner(Margin::new(1, 0));
    let wide = body.width >= 100;
    // en terminales bajas, una línea por etapa (sin el detalle)
    let compact = !wide && body.height < 34;
    let (left, right) = if wide {
        let [l, r] = Layout::horizontal([Constraint::Length(42), Constraint::Fill(1)]).spacing(1).areas(body);
        (l, r)
    } else {
        let [l, r] = Layout::vertical([Constraint::Length(if compact { 10 } else { 16 }), Constraint::Fill(1)]).areas(body);
        (l, r)
    };
    draw_stages(f, left, app, theme, compact);
    draw_log(f, right, app, theme);

    let b = app.build.as_ref().unwrap();
    let keys: Vec<(&str, &str)> = if b.running() {
        vec![("↑↓ PgUp PgDn", "registro"), ("End", "seguir"), ("q", "cancelar")]
    } else if matches!(b.finished, Some((_, Ok(_)))) && b.job == Job::Shell {
        vec![("t", "retocar de nuevo"), ("↑↓", "registro"), ("Esc", "inicio"), ("q", "salir")]
    } else if matches!(b.finished, Some((_, Ok(_)))) {
        vec![("r", "probar en QEMU"), ("t", "retocar a mano"), ("↑↓", "registro"), ("Esc", "inicio"), ("q", "salir")]
    } else {
        vec![("r", "reintentar"), ("↑↓", "registro"), ("Esc", "inicio"), ("q", "salir")]
    };
    f.render_widget(footer(theme, &keys), foot);
}

fn draw_stages(f: &mut Frame, area: Rect, app: &App, theme: &Theme, compact: bool) {
    let b = app.build.as_ref().unwrap();
    let block = card(theme, "Construcción", false);
    let inner = block.inner(area);
    f.render_widget(block, area);
    let w = inner.width as usize;
    let spin = SPINNER[(app.tick as usize) % SPINNER.len()];

    let mut lines = if compact { vec![] } else { vec![Line::raw("")] };
    for r in &b.stages {
        let (icon, color) = match &r.state {
            StageState::Pending => ("·", theme.muted),
            StageState::Running => (spin, theme.accent),
            StageState::Done => ("✓", theme.ok),
            StageState::Skipped(_) => ("↷", theme.info),
            StageState::Failed => ("✗", theme.bad),
        };
        let time = match (&r.state, r.started, r.took) {
            (StageState::Running, Some(t), _) => human_duration(t.elapsed()),
            (StageState::Skipped(why), ..) => why.clone(),
            (_, _, Some(d)) => human_duration(d),
            _ => String::new(),
        };
        let title_style = match r.state {
            StageState::Running => theme.accent_bold(),
            StageState::Pending => theme.text_muted(),
            _ => Style::new(),
        };
        let title_w = w.saturating_sub(4 + time.chars().count()).max(1);
        lines.push(Line::from(vec![
            Span::styled(format!(" {icon} "), theme.fg(color).add_modifier(Modifier::BOLD)),
            Span::styled(format!("{:<title_w$}", r.stage.title()), title_style),
            Span::styled(time, theme.text_muted()),
        ]));
        if !compact {
            lines.push(Line::styled(format!("   {}", r.stage.detail()), theme.text_muted()));
        }
    }
    lines.push(Line::raw(""));

    let bar_w = w.saturating_sub(12).max(4);
    match &b.finished {
        None => {
            let act: String = b.activity.chars().take(w.saturating_sub(1)).collect();
            lines.push(Line::styled(act, Style::new()));
            let mut l = match b.progress {
                Some(p) => bar(theme, p, bar_w, theme.accent),
                None => bounce(theme, app.tick, bar_w, theme.accent),
            };
            l.push(Span::styled(b.progress.map_or(String::new(), |p| format!(" {:>3.0}%", p * 100.0)), theme.text_muted()));
            lines.push(Line::from(l));
            if !compact {
                lines.push(Line::raw(""));
                lines.push(Line::styled("Total", theme.text_muted()));
            }
            let total = b.overall();
            let mut l = bar(theme, total, bar_w, theme.accent2);
            l.push(Span::styled(format!(" {:>3.0}% total", total * 100.0), theme.text_muted()));
            lines.push(Line::from(l));
        }
        Some((_, Ok(o))) => {
            lines.push(Line::styled(format!("✓ ¡Listo en {}!", human_duration(o.elapsed)), theme.fg(theme.ok).add_modifier(Modifier::BOLD)));
            if let Some(iso) = &o.iso {
                lines.push(Line::styled(rel(&app.proj, iso), theme.fg(theme.accent)));
            }
            if let Some(size) = o.size {
                lines.push(Line::styled(format!("{} · booteable en UEFI y BIOS", human_size(size)), theme.text_muted()));
            }
            lines.push(Line::raw(""));
            lines.push(Line::from(key_hint(theme, "r", "probarla en QEMU")));
            lines.push(Line::styled("o grabala en un USB: sudo dd if=<iso> of=/dev/sdX bs=4M status=progress", theme.text_muted()));
        }
        Some((_, Err(e))) => {
            lines.push(Line::styled("✗ Falló la construcción", theme.fg(theme.bad).add_modifier(Modifier::BOLD)));
            lines.push(Line::styled(e.clone(), theme.fg(theme.bad)));
            lines.push(Line::styled(format!("Registro: {}", rel(&app.proj, &app.proj.log)), theme.text_muted()));
        }
    }
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

fn draw_log(f: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let b = app.build.as_ref().unwrap();
    let following = b.scroll == 0;
    let mut block = card(theme, "Registro", false);
    block = block.title_bottom(
        Line::styled(if following { " siguiendo ▼ ".to_string() } else { format!(" ↑ {} líneas arriba · End para seguir ", b.scroll) }, theme.text_muted()).right_aligned(),
    );
    let inner = block.inner(area);
    f.render_widget(block, area);
    let h = inner.height as usize;
    app.log_height = h;
    let b = app.build.as_ref().unwrap();
    let total = b.logs.len();
    let end = total.saturating_sub(b.scroll);
    let start = end.saturating_sub(h);
    let w = inner.width as usize;
    let lines: Vec<Line> = b.logs[start..end]
        .iter()
        .map(|(kind, text)| {
            let (prefix, style) = match kind {
                LogKind::Step => ("▸ ", theme.accent_bold()),
                LogKind::Info => ("· ", Style::new()),
                LogKind::Ok => ("✓ ", theme.fg(theme.ok)),
                LogKind::Warn => ("▲ ", theme.fg(theme.warn)),
                LogKind::Error => ("✗ ", theme.fg(theme.bad).add_modifier(Modifier::BOLD)),
                LogKind::Cmd => ("$ ", theme.fg(theme.accent2)),
                LogKind::Output => ("  ", theme.text_muted()),
            };
            let text: String = text.chars().take(w.saturating_sub(3)).collect();
            Line::from(vec![Span::styled(prefix, style), Span::styled(text, if *kind == LogKind::Output { theme.text_muted() } else { style })])
        })
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
    if total > h {
        let mut sb = ScrollbarState::new(total.saturating_sub(h)).position(start);
        f.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight).begin_symbol(None).end_symbol(None).thumb_style(theme.fg(theme.accent)).track_style(theme.fg(theme.track)),
            area.inner(Margin::new(0, 1)),
            &mut sb,
        );
    }
}

// ═════════════════════════════════════════════════════════════ ventanas

fn draw_toast(f: &mut Frame, area: Rect, msg: &str, color: Color, theme: &Theme) {
    let w = (msg.chars().count() as u16 + 6).min(area.width.saturating_sub(4)).max(20);
    let h = (msg.chars().count() as u16).div_ceil(w.saturating_sub(4).max(1)) + 2;
    let r = Rect { x: area.x + area.width.saturating_sub(w + 2), y: area.y + area.height.saturating_sub(h + 2), width: w, height: h };
    f.render_widget(Clear, r);
    let block = Block::bordered().border_type(BorderType::Rounded).border_style(Style::new().fg(color)).padding(Padding::horizontal(1));
    f.render_widget(Paragraph::new(Span::styled(msg.to_string(), if theme.mono() { Style::new() } else { Style::new().fg(color) })).wrap(Wrap { trim: true }).block(block), r);
}

fn draw_modal(f: &mut Frame, area: Rect, app: &App, theme: &Theme, m: Modal) {
    let k = |key: &'static str, label: &'static str| Line::from(key_hint(theme, key, label));
    match m {
        Modal::Help => {
            let section = |t: &'static str| Line::styled(t, theme.accent_bold());
            let item = |key: &'static str, what: &'static str| Line::from(vec![Span::styled(format!("  {key:<16}"), theme.bold()), Span::styled(what, theme.text_muted())]);
            let lines = vec![
                section("Inicio"),
                item("↑ ↓ / Enter", "elegir y abrir una opción"),
                item("d c t p n", "Diseñar · Construir · reTocar · Probar · Nueva"),
                item("r", "volver a verificar las herramientas del host"),
                Line::raw(""),
                section("Asistente"),
                item("↑ ↓", "moverse entre campos (en el borde, pasa al paso de al lado)"),
                item("Tab / Shift-Tab", "paso siguiente / anterior (también PgDn/PgUp)"),
                item("1 … 9, 0", "ir directo a un paso (Alt+número mientras escribís)"),
                item("← →", "cambiar opción o mover el cursor"),
                item("Espacio", "marcar / desmarcar"),
                item("Enter", "siguiente campo · elegir · construir (en Resumen)"),
                item("Ctrl-S / Ctrl-B", "guardar / construir"),
                item("Ctrl-R", "ver u ocultar contraseñas"),
                item("Ctrl-U", "borrar el campo de texto"),
                Line::raw(""),
                section("Construcción"),
                item("↑ ↓ PgUp PgDn", "recorrer el registro (End vuelve a seguirlo)"),
                item("q", "cancelar (corta procesos y desmonta el chroot)"),
                item("r", "probar en QEMU al terminar · reintentar si falló"),
                item("t", "retocar a mano: shell en el rootfs, después solo la ISO"),
                Line::raw(""),
                Line::styled("Todo también anda sin interfaz: lexibuilder --help", theme.text_muted()),
            ];
            popup(f, area, "Ayuda", theme.accent, lines, 76);
        }
        Modal::ConfirmQuit => {
            let lines = vec![Line::raw("Hay cambios sin guardar en la configuración."), Line::raw(""), k("s", "guardar y salir"), k("n", "salir sin guardar"), k("Esc", "seguir acá")];
            popup(f, area, "¿Salir?", theme.warn, lines, 52);
        }
        Modal::NeedRoot(job) => {
            let (what, cmd) = match job {
                Job::Build => ("Construir necesita root: debootstrap, chroot y mount.", "build"),
                Job::Shell => ("Entrar al rootfs necesita root: chroot y mount.", "shell"),
                Job::Iso => ("Generar la ISO necesita root (el rootfs es de root).", "iso"),
            };
            let lines = vec![
                Line::raw(what),
                Line::raw(""),
                Line::raw("Guardo la configuración y relanzo lexibuilder con sudo; vas a ver todo igual que acá."),
                Line::raw(""),
                k("Enter", "relanzar con sudo"),
                k("Esc", "volver"),
                Line::raw(""),
                Line::styled(format!("O por tu cuenta: sudo lexibuilder --dir {} {cmd}", app.proj.root.display()), theme.text_muted()),
            ];
            popup(f, area, "Hace falta root", theme.warn, lines, 64);
        }
        Modal::AfterShell => {
            let lines = vec![
                Line::raw("Listo el retoque. ¿Empaqueto ahora la ISO con tus cambios?"),
                Line::raw("Se usa el rootfs tal cual quedó, sin rehacerlo."),
                Line::raw(""),
                k("Enter", "generar la ISO"),
                k("Esc", "después"),
                Line::raw(""),
                Line::styled("Ojo: «Construir» rehace el rootfs desde cero y pierde los retoques a mano.", theme.text_muted()),
                Line::styled("Para que queden siempre: overlay/ o hooks/*.sh.", theme.text_muted()),
            ];
            popup(f, area, "¿Generar la ISO?", theme.ok, lines, 66);
        }
        Modal::ConfirmReset => {
            let mut lines = vec![Line::raw("Tu diseño actual queda guardado como copia y el asistente"), Line::raw("vuelve a los valores de una distro nueva."), Line::raw("")];
            for (from, to) in app.proj.reset_plan() {
                lines.push(Line::from(vec![
                    Span::styled(format!("  {}", rel(&app.proj, &from)), theme.text_muted()),
                    Span::styled(" → ", theme.fg(theme.accent)),
                    Span::raw(rel(&app.proj, &to)),
                ]));
            }
            if app.origin == Origin::File && app.dirty() {
                lines.push(Line::styled("  ▲ Los cambios sin guardar se pierden (la copia es de lo guardado).", theme.fg(theme.warn)));
            }
            lines.extend([
                Line::raw(""),
                Line::styled("build/ no se toca: la base en caché se reusa y tus ISOs quedan.", theme.text_muted()),
                Line::raw(""),
                k("s", "empezar de cero"),
                k("Esc", "volver"),
            ]);
            popup(f, area, "¿Empezar de cero?", theme.warn, lines, 70);
        }
        Modal::ConfirmCancel => {
            let lines = vec![
                Line::raw("Se cortan los procesos en curso y se desmonta el chroot."),
                Line::raw("La base en caché no se toca."),
                Line::raw(""),
                k("s", "cancelar la construcción"),
                k("Esc", "seguir construyendo"),
            ];
            popup(f, area, "¿Cancelar?", theme.bad, lines, 60);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::tui::app::App;
    use crate::tui::theme::ColorMode;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    pub fn render(w: u16, h: u16, app: &mut App) -> String {
        let theme = Theme::new(ColorMode::TrueColor);
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| draw(f, app, &theme)).unwrap();
        let buf = t.backend().buffer().clone();
        let mut out = String::new();
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                out.push_str(buf[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    fn app() -> App {
        crate::tui::app::tests::app()
    }

    /// La pantalla como HTML con colores (para mirarla en un navegador).
    fn html(w: u16, h: u16, app: &mut App) -> String {
        let theme = Theme::new(ColorMode::TrueColor);
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| draw(f, app, &theme)).unwrap();
        let buf = t.backend().buffer().clone();
        let hex = |c: Color, default: &str| match c {
            Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
            Color::Reset => default.to_string(),
            Color::White => "#ffffff".into(),
            Color::Black => "#000000".into(),
            Color::Gray => "#a9b1d6".into(),
            Color::DarkGray => "#565f89".into(),
            Color::Blue => "#7aa2f7".into(),
            Color::Magenta => "#bb9af7".into(),
            Color::Green => "#9ece6a".into(),
            Color::LightRed | Color::Red => "#f7768e".into(),
            Color::Yellow => "#e0af68".into(),
            Color::Cyan => "#7dcfff".into(),
            _ => default.to_string(),
        };
        let mut out = String::from("<html><body style='margin:0;background:#1a1b26'><pre style='margin:12px;font:15px/1.2 \"DejaVu Sans Mono\",monospace;color:#c0caf5'>");
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                let c = &buf[(x, y)];
                let (mut fg, mut bg) = (hex(c.fg, "#c0caf5"), hex(c.bg, "#1a1b26"));
                if c.modifier.contains(Modifier::REVERSED) {
                    std::mem::swap(&mut fg, &mut bg);
                }
                let weight = if c.modifier.contains(Modifier::BOLD) { "bold" } else { "normal" };
                let style = if c.modifier.contains(Modifier::ITALIC) { "italic" } else { "normal" };
                let sym = c.symbol().replace('&', "&amp;").replace('<', "&lt;");
                out.push_str(&format!("<span style='color:{fg};background:{bg};font-weight:{weight};font-style:{style}'>{sym}</span>"));
            }
            out.push('\n');
        }
        out.push_str("</pre></body></html>");
        out
    }

    /// LEXI_SNAP=dir cargo test captura -- --ignored: guarda HTML de algunas pantallas.
    #[test]
    #[ignore]
    fn captura() {
        let dir = std::path::PathBuf::from(std::env::var("LEXI_SNAP").expect("LEXI_SNAP"));
        let mut a = app();
        std::fs::write(dir.join("nueva-120x34.html"), html(120, 34, &mut a)).unwrap();
        std::fs::write(dir.join("nueva-84x30.html"), html(84, 30, &mut a)).unwrap();
        std::fs::write(dir.join("nueva-200x60.html"), html(200, 60, &mut a)).unwrap();
        std::fs::write(dir.join("nueva-80x24.html"), html(80, 24, &mut a)).unwrap();
        a.cfg.distro.name = "lexideb".into();
        a.cfg.branding.pretty_name = "LexiDeb".into();
        a.cfg.distro.version = "1".into();
        a.cfg.packages.profile = "full".into();
        a.cfg.packages.desktop = "xfce".into();
        a.origin = crate::config::Origin::File;
        a.saved = Some(a.cfg.clone());
        a.menu = 1;
        for (w, h) in [(120, 32), (80, 24), (60, 20)] {
            std::fs::write(dir.join(format!("inicio-{w}x{h}.html")), html(w, h, &mut a)).unwrap();
        }
        a.modal = Some(Modal::ConfirmReset);
        std::fs::write(dir.join("modal-reset.html"), html(100, 30, &mut a)).unwrap();
        a.modal = None;
        a.cfg.branding.color = "1;32".into();
        a.cfg.packages.desktop = "none".into();
        a.saved = Some(a.cfg.clone());
        a.menu = 0;
        std::fs::write(dir.join("inicio-verde.html"), html(100, 28, &mut a)).unwrap();
        for step in [Step::Users, Step::Image, Step::Summary] {
            a.open_wizard(Step::ALL.iter().position(|s| *s == step).unwrap());
            std::fs::write(dir.join(format!("paso-{}.html", step.title())), html(110, 32, &mut a)).unwrap();
        }
    }

    #[test]
    fn todas_las_pantallas_en_varios_tamanos() {
        for (w, h) in [(60, 20), (80, 24), (120, 40), (200, 60)] {
            let mut a = app();
            let s = render(w, h, &mut a);
            assert!(s.contains("lexibuilder") || s.contains("██"), "{w}x{h}\n{s}");
            for step in 0..Step::ALL.len() {
                a.open_wizard(step);
                let s = render(w, h, &mut a);
                assert!(s.contains(Step::ALL[step].title()), "paso {step} en {w}x{h}\n{s}");
            }
            for m in [Modal::Help, Modal::ConfirmQuit, Modal::NeedRoot(Job::Shell), Modal::ConfirmCancel, Modal::AfterShell, Modal::ConfirmReset] {
                a.modal = Some(m);
                render(w, h, &mut a);
            }
        }
    }

    #[test]
    fn pantalla_de_construccion() {
        use crate::build::{Event, Outcome, Stage};
        let mut a = app();
        let (tx, rx) = std::sync::mpsc::channel();
        a.build = Some(crate::tui::app::BuildView::new(Job::Build, &Stage::pipeline(false), rx, Default::default()));
        a.screen = Screen::Build;
        tx.send(Event::Stage(Stage::Check, StageState::Running)).unwrap();
        tx.send(Event::Stage(Stage::Check, StageState::Done)).unwrap();
        tx.send(Event::Stage(Stage::Bootstrap, StageState::Running)).unwrap();
        for i in 0..200 {
            tx.send(Event::Log(LogKind::Output, format!("línea {i}"))).unwrap();
        }
        tx.send(Event::Activity("Descargando libc6".into())).unwrap();
        tx.send(Event::Progress(Some(0.4))).unwrap();
        a.build.as_mut().unwrap().pump();
        for (w, h) in [(60, 20), (120, 40)] {
            let s = render(w, h, &mut a);
            assert!(s.contains("Descargando libc6"), "{s}");
            assert!(s.contains("línea 199"), "{s}");
        }
        tx.send(Event::Finished(Ok(Outcome { iso: Some("build/x.iso".into()), size: Some(400_000_000), elapsed: Default::default() }))).unwrap();
        a.build.as_mut().unwrap().pump();
        let s = render(120, 40, &mut a);
        assert!(s.contains("Listo"), "{s}");
    }

    #[test]
    #[ignore]
    fn preview() {
        let mut a = app();
        a.cfg.distro.name = "lexideb".into();
        println!("{}", render(120, 32, &mut a));
        a.cfg.packages.profile = "personalizada".into();
        a.cfg.packages.desktop = "xfce".into();
        a.cfg.branding.pretty_name = "LexiDeb".into();
        a.cfg.branding.motd = "Bienvenida a LexiDeb, hecha con cariño.".into();
        a.cfg.users.user = "live".into();
        a.cfg.users.user_password = "x".into();
        for step in [1, 9] {
            a.open_wizard(step);
            println!("{}", render(100, 30, &mut a));
        }
        a.screen = crate::tui::app::Screen::Welcome;
        a.menu = 1;
        println!("{}", render(80, 24, &mut a));
        println!("{}", render(60, 20, &mut a));
    }
}
