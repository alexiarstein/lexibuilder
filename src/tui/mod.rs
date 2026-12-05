//! Interfaz interactiva a pantalla completa. El build corre en otro hilo y manda eventos;
//! la interfaz los dibuja en vivo.

mod app;
mod form;
mod theme;
mod ui;
mod widgets;

pub use app::Job;
pub use theme::ColorMode;

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use anyhow::Result;
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode};
use ratatui::prelude::*;

use app::{Action, App, BuildView, Modal, Screen, ToastKind};
use form::RunOpts;
use crate::build::{Builder, Options, Stage};
use crate::config::Project;

/// true mientras la terminal está en modo raw + pantalla alternativa.
static ACTIVE: AtomicBool = AtomicBool::new(false);

/// Deja la terminal como estaba. Se puede llamar más de una vez.
pub fn restore_terminal() {
    if ACTIVE.swap(false, Ordering::SeqCst) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen, ratatui::crossterm::cursor::Show);
    }
}

fn enter_terminal() -> io::Result<()> {
    enable_raw_mode()?;
    ACTIVE.store(true, Ordering::SeqCst);
    execute!(io::stdout(), EnterAlternateScreen)?;
    Ok(())
}

struct Guard;
impl Drop for Guard {
    fn drop(&mut self) {
        restore_terminal();
    }
}

pub struct Start {
    pub proj: Project,
    pub color: ColorMode,
    /// Arrancar haciendo este trabajo (cuando se relanza con sudo).
    pub then: Option<Job>,
    pub force_bootstrap: bool,
    pub pause_shell: bool,
    /// Bandera de cancelación (también la activan SIGINT/SIGTERM).
    pub cancel: Arc<AtomicBool>,
}

pub enum Exit {
    Quit,
    /// Relanzar con sudo para hacer este trabajo.
    Elevate { then: Job, force_bootstrap: bool, pause_shell: bool },
}

fn start_job(app: &mut App, job: Job, cancel: &Arc<AtomicBool>) {
    cancel.store(false, Ordering::SeqCst);
    let stages = match job {
        Job::Build => Stage::pipeline(app.run.pause_shell),
        Job::Shell => vec![Stage::Check, Stage::Shell],
        Job::Iso => vec![Stage::Check, Stage::Iso],
    };
    let (tx, rx) = mpsc::channel();
    let opts = Options { force_bootstrap: app.run.force_bootstrap };
    let builder = Builder::new(app.cfg.clone(), app.proj.clone(), opts, tx, cancel.clone());
    let run_stages = stages.clone();
    std::thread::Builder::new()
        .name("lexibuilder-build".into())
        .spawn(move || {
            let _ = builder.run(&run_stages);
        })
        .expect("no se pudo crear el hilo de construcción");
    app.build = Some(BuildView::new(job, &stages, rx, cancel.clone()));
    app.run.force_bootstrap = false;
    app.screen = Screen::Build;
}

/// El build pidió la shell: se suelta la terminal, se abre la shell en el chroot y se vuelve.
fn run_shell(app: &mut App, done: mpsc::Sender<()>, terminal: &mut Terminal<CrosstermBackend<io::Stdout>>) -> io::Result<()> {
    restore_terminal();
    println!("{}", crate::build::shell_banner(&app.cfg));
    let status = crate::build::interactive_shell(&app.cfg, &app.proj);
    enter_terminal()?;
    terminal.clear()?;
    let _ = done.send(());
    if let Err(e) = status {
        app.notify(ToastKind::Error, format!("No se pudo abrir la shell: {e}"));
    }
    Ok(())
}

/// Sale de la TUI, corre QEMU en primer plano y vuelve.
fn run_qemu(app: &mut App, terminal: &mut Terminal<CrosstermBackend<io::Stdout>>) -> io::Result<()> {
    let iso = app.proj.iso_path(&app.cfg);
    let mut q = match crate::qemu::command(&app.cfg, &iso, &Default::default()) {
        Ok(q) => q,
        Err(e) => {
            app.notify(ToastKind::Error, format!("{e:#}"));
            return Ok(());
        }
    };
    restore_terminal();
    println!("◆ lexibuilder · arrancando QEMU: {}", q.summary);
    for n in &q.notes {
        println!("  ▲ {n}");
    }
    let status = q.cmd.status();
    enter_terminal()?;
    terminal.clear()?;
    match status {
        Ok(s) if s.success() => app.notify(ToastKind::Ok, "QEMU terminó"),
        Ok(s) => app.notify(ToastKind::Warn, format!("QEMU terminó con {s}")),
        Err(e) => app.notify(ToastKind::Error, format!("No se pudo ejecutar QEMU: {e}")),
    }
    Ok(())
}

pub fn run(start: Start) -> Result<Exit> {
    let Start { proj, color, then, force_bootstrap, pause_shell, cancel } = start;
    let (cfg, origin) = proj.load()?;
    let mut app = App::new(proj, cfg, origin);
    app.run = RunOpts { force_bootstrap, pause_shell };

    let theme = theme::Theme::new(color);
    enter_terminal()?;
    let _guard = Guard;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;

    if let Some(job) = then {
        if let Action::Start(job) = app.try_job(job) {
            start_job(&mut app, job, &cancel);
        }
    }

    let mut dirty = true;
    loop {
        if let Some(b) = app.build.as_mut() {
            let was_running = b.running();
            dirty |= b.pump();
            if let Some(done) = b.shell_request.take() {
                run_shell(&mut app, done, &mut terminal)?;
                dirty = true;
            } else if was_running && !b.running() && b.job == Job::Shell && matches!(b.finished, Some((_, Ok(_)))) {
                // retoque suelto terminado: ofrecer empaquetar sin rehacer el rootfs
                app.modal = Some(Modal::AfterShell);
            }
        }
        dirty |= app.expire_toast();
        let building = app.build.as_ref().is_some_and(BuildView::running) && app.screen == Screen::Build;
        let animate = building || (app.screen == Screen::Welcome && theme.mode == ColorMode::TrueColor);
        if dirty || animate {
            terminal.draw(|f| ui::draw(f, &mut app, &theme))?;
            dirty = false;
        }
        let wait = if animate { Duration::from_millis(80) } else { Duration::from_millis(250) };
        if !event::poll(wait)? {
            app.tick = app.tick.wrapping_add(1);
            continue;
        }
        app.tick = app.tick.wrapping_add(1);
        dirty = true;
        match event::read()? {
            Event::Key(k) if k.kind == KeyEventKind::Press => match app.on_key(k) {
                Action::None => {}
                Action::Quit => break,
                Action::Elevate(then) => {
                    return Ok(Exit::Elevate { then, force_bootstrap: app.run.force_bootstrap, pause_shell: app.run.pause_shell });
                }
                Action::Start(job) => start_job(&mut app, job, &cancel),
                Action::RunQemu => run_qemu(&mut app, &mut terminal)?,
            },
            _ => {}
        }
    }
    // si se sale con un build en curso (no debería: se pide confirmar), que termine limpio
    if let Some(b) = app.build.as_mut() {
        if b.running() {
            cancel.store(true, Ordering::SeqCst);
            while b.running() {
                b.pump();
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
    Ok(Exit::Quit)
}
