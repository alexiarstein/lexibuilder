//! Estado de la interfaz y manejo del teclado.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::form::{Field, Kind, RunOpts, Step};
use crate::build::{Event, LogKind, Outcome, Stage, StageState};
use crate::config::{Config, Origin, Project};
use crate::host::{HostReport, SystemInfo};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Welcome,
    Wizard,
    Build,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modal {
    Help,
    /// Salir con cambios sin guardar.
    ConfirmQuit,
    /// Hace falta root: ofrecer relanzar con sudo para hacer esto.
    NeedRoot(Job),
    /// Cancelar el build en curso.
    ConfirmCancel,
    /// Después de la shell suelta: ¿regenerar solo la ISO?
    AfterShell,
    /// Empezar de cero: apartar el diseño actual y volver a una distro nueva.
    ConfirmReset,
}

/// Trabajos que necesitan root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Job {
    /// Build completo (con pausa para la shell si está marcado).
    Build,
    /// Shell en el rootfs del último build.
    Shell,
    /// Solo squashfs + ISO, sobre el rootfs como está.
    Iso,
}

pub enum Action {
    None,
    Quit,
    /// Guardar y relanzar con sudo para hacer este trabajo.
    Elevate(Job),
    Start(Job),
    RunQemu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Ok,
    Warn,
    Error,
}

pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub until: Instant,
}

/// Opciones de la bienvenida: (tecla, título, descripción).
pub const MENU: [(&str, &str, &str); 5] = [
    ("d", "Diseñar", "Asistente: marca, base, paquetes, usuarios…"),
    ("c", "Construir", "debootstrap → chroot → squashfs → ISO"),
    ("t", "Retocar a mano", "Shell en el rootfs; después, solo la ISO"),
    ("p", "Probar", "La ISO en QEMU, con KVM y UEFI"),
    ("n", "Empezar de cero", "Copia tu diseño y arranca una distro nueva"),
];

pub struct Wizard {
    pub step: usize,
    pub focus: usize,
    /// Texto en edición del campo con foco (así se puede escribir "htop " con el espacio).
    pub buf: String,
    pub cursor: usize,
    pub reveal: bool,
    pub visited: [bool; Step::ALL.len()],
}

impl Wizard {
    pub fn new() -> Self {
        Wizard { step: 0, focus: 0, buf: String::new(), cursor: 0, reveal: false, visited: [false; Step::ALL.len()] }
    }
}

pub struct StageRow {
    pub stage: Stage,
    pub state: StageState,
    pub started: Option<Instant>,
    pub took: Option<Duration>,
}

pub struct BuildView {
    pub stages: Vec<StageRow>,
    pub logs: Vec<(LogKind, String)>,
    /// Líneas desde el final (0 = siguiendo lo último).
    pub scroll: usize,
    pub activity: String,
    pub progress: Option<f64>,
    pub started: Instant,
    pub finished: Option<(Instant, Result<Outcome, String>)>,
    pub rx: mpsc::Receiver<Event>,
    pub cancel: Arc<AtomicBool>,
    pub job: Job,
    /// El build pidió la shell interactiva: la abre el bucle principal y avisa por acá.
    pub shell_request: Option<mpsc::Sender<()>>,
}

const MAX_LOG: usize = 8000;

impl BuildView {
    pub fn new(job: Job, stages: &[Stage], rx: mpsc::Receiver<Event>, cancel: Arc<AtomicBool>) -> Self {
        BuildView {
            job,
            shell_request: None,
            stages: stages.iter().map(|&stage| StageRow { stage, state: StageState::Pending, started: None, took: None }).collect(),
            logs: Vec::new(),
            scroll: 0,
            activity: String::new(),
            progress: None,
            started: Instant::now(),
            finished: None,
            rx,
            cancel,
        }
    }

    pub fn running(&self) -> bool {
        self.finished.is_none()
    }

    /// Avance total ponderado por etapa.
    pub fn overall(&self) -> f64 {
        let total: f64 = self.stages.iter().map(|s| s.stage.weight()).sum();
        let done: f64 = self.stages
            .iter()
            .map(|s| {
                let w = s.stage.weight();
                match s.state {
                    StageState::Done | StageState::Skipped(_) => w,
                    StageState::Running => w * self.progress.unwrap_or(0.0),
                    _ => 0.0,
                }
            })
            .sum::<f64>();
        (done / total.max(f64::EPSILON)).min(1.0)
    }

    pub fn elapsed(&self) -> Duration {
        self.finished.as_ref().map_or(Instant::now(), |(t, _)| *t).duration_since(self.started)
    }

    /// Procesa los eventos pendientes. Devuelve true si hubo alguno.
    pub fn pump(&mut self) -> bool {
        let mut any = false;
        while let Ok(ev) = self.rx.try_recv() {
            any = true;
            match ev {
                Event::Stage(stage, state) => {
                    if let Some(row) = self.stages.iter_mut().find(|r| r.stage == stage) {
                        match state {
                            StageState::Running => row.started = Some(Instant::now()),
                            _ => row.took = row.started.map(|t| t.elapsed()),
                        }
                        row.state = state;
                    }
                }
                Event::Log(kind, text) => {
                    self.logs.push((kind, text));
                    if self.scroll > 0 {
                        self.scroll += 1;
                    }
                    if self.logs.len() > MAX_LOG {
                        self.logs.drain(..self.logs.len() - MAX_LOG);
                    }
                }
                Event::Activity(a) => self.activity = a,
                Event::Progress(p) => self.progress = p,
                Event::Shell(tx) => self.shell_request = Some(tx),
                Event::Finished(r) => {
                    self.finished = Some((Instant::now(), r));
                    self.scroll = 0;
                }
            }
        }
        any
    }
}

pub struct App {
    pub screen: Screen,
    pub proj: Project,
    pub cfg: Config,
    /// Última versión guardada (para saber si hay cambios).
    pub saved: Option<Config>,
    pub origin: Origin,
    pub system: SystemInfo,
    pub host: HostReport,
    pub menu: usize,
    pub wiz: Wizard,
    pub build: Option<BuildView>,
    pub run: RunOpts,
    pub modal: Option<Modal>,
    pub toast: Option<Toast>,
    pub tick: u64,
    /// Alto visible del registro (lo actualiza el dibujo; sirve para PgUp/PgDn).
    pub log_height: usize,
}

impl App {
    pub fn new(proj: Project, cfg: Config, origin: Origin) -> Self {
        let saved = (origin == Origin::File).then(|| cfg.clone());
        let mut app = App {
            screen: Screen::Welcome,
            proj,
            cfg,
            saved,
            origin,
            system: SystemInfo::probe(),
            host: HostReport::probe(),
            menu: 0,
            wiz: Wizard::new(),
            build: None,
            run: RunOpts::default(),
            modal: None,
            toast: None,
            tick: 0,
            log_height: 10,
        };
        // con config existente, lo natural es construir; sin config, diseñar
        if app.origin == Origin::File && app.cfg.validate().is_empty() {
            app.menu = 1;
        }
        app
    }

    pub fn dirty(&self) -> bool {
        self.saved.as_ref() != Some(&self.cfg)
    }

    /// Distro nueva sin tocar: no hay nada que apartar.
    pub fn is_fresh(&self) -> bool {
        self.origin == Origin::Default && self.cfg == Config::default() && self.proj.reset_plan().is_empty()
    }

    /// Aparta el diseño guardado y vuelve a los valores de una distro nueva.
    /// build/ no se toca: la base en caché se reusa y las ISOs hechas quedan.
    pub fn start_over(&mut self) {
        match self.proj.reset() {
            Ok(moved) => {
                self.cfg = Config::default();
                self.saved = None;
                self.origin = Origin::Default;
                self.wiz = Wizard::new();
                self.run = RunOpts::default();
                self.menu = 0;
                let msg = match moved.first() {
                    Some(p) => format!("Distro nueva. Tu diseño anterior quedó en {}", rel(&self.proj, p)),
                    None => "Distro nueva: empezá por Diseñar".to_string(),
                };
                self.notify(ToastKind::Ok, msg);
            }
            Err(e) => self.notify(ToastKind::Error, format!("No se pudo empezar de cero: {e:#}")),
        }
    }

    pub fn iso_exists(&self) -> bool {
        self.proj.iso_path(&self.cfg).is_file()
    }

    pub fn notify(&mut self, kind: ToastKind, text: impl Into<String>) {
        let secs = if kind == ToastKind::Ok { 3 } else { 6 };
        self.toast = Some(Toast { text: text.into(), kind, until: Instant::now() + Duration::from_secs(secs) });
    }

    pub fn expire_toast(&mut self) -> bool {
        if self.toast.as_ref().is_some_and(|t| Instant::now() >= t.until) {
            self.toast = None;
            return true;
        }
        false
    }

    pub fn save(&mut self) {
        match self.proj.save(&self.cfg) {
            Ok(()) => {
                self.saved = Some(self.cfg.clone());
                self.origin = Origin::File;
                self.notify(ToastKind::Ok, format!("Guardado en {}", rel(&self.proj, &self.proj.config)));
            }
            Err(e) => self.notify(ToastKind::Error, format!("No se pudo guardar: {e:#}")),
        }
    }

    // ───────────────────────────────────────────────────────── asistente

    pub fn step(&self) -> Step {
        Step::ALL[self.wiz.step]
    }

    pub fn fields(&self) -> Vec<Field> {
        self.step().fields(&self.cfg)
    }

    pub fn focused(&self) -> Option<Field> {
        self.fields().get(self.wiz.focus).copied()
    }

    pub fn open_wizard(&mut self, step: usize) {
        self.screen = Screen::Wizard;
        self.go_step(step);
    }

    pub fn go_step(&mut self, step: usize) {
        self.wiz.visited[self.wiz.step] = true;
        self.wiz.step = step.min(Step::ALL.len() - 1);
        // en los pasos de "elegir uno" el foco arranca en lo elegido
        let fields = self.fields();
        self.wiz.focus = fields.iter().position(|f| f.kind() == Kind::Radio && f.is_on(&self.cfg, &RunOpts::default())).unwrap_or(0);
        self.wiz.reveal = false;
        self.load_buf();
    }

    fn load_buf(&mut self) {
        let f = self.focused();
        self.wiz.buf = f.map(|f| f.text(&self.cfg)).unwrap_or_default();
        self.wiz.cursor = self.wiz.buf.chars().count();
    }

    fn move_focus(&mut self, delta: i32) {
        let n = self.fields().len() as i32;
        if n == 0 {
            return;
        }
        self.wiz.focus = (self.wiz.focus as i32 + delta).clamp(0, n - 1) as usize;
        self.load_buf();
    }

    /// ↑↓ recorren los campos y, al llegar al borde, pasan al paso de al lado
    /// (al anterior se entra por su último campo, como si se volviera caminando).
    fn walk(&mut self, delta: i32) {
        let n = self.fields().len();
        let step = self.wiz.step;
        if delta < 0 && self.wiz.focus == 0 && step > 0 {
            self.go_step(step - 1);
            self.wiz.focus = self.fields().len().saturating_sub(1);
            self.load_buf();
        } else if delta > 0 && self.wiz.focus + 1 >= n && step + 1 < Step::ALL.len() {
            self.go_step(step + 1);
        } else {
            self.move_focus(delta);
        }
    }

    /// Enter: siguiente campo, o siguiente paso si era el último.
    fn advance(&mut self) {
        if self.wiz.focus + 1 < self.fields().len() {
            self.move_focus(1);
        } else if self.wiz.step + 1 < Step::ALL.len() {
            self.go_step(self.wiz.step + 1);
        }
    }

    fn edit(&mut self, f: impl FnOnce(&mut String, &mut usize)) {
        let Some(field) = self.focused() else { return };
        f(&mut self.wiz.buf, &mut self.wiz.cursor);
        field.set_text(&mut self.cfg, &self.wiz.buf.clone());
    }

    // ───────────────────────────────────────────────────────── teclado

    pub fn on_key(&mut self, k: KeyEvent) -> Action {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        if let Some(m) = self.modal {
            return self.on_modal(m, k);
        }
        if ctrl && k.code == KeyCode::Char('c') {
            return self.request_quit();
        }
        if k.code == KeyCode::F(1) {
            self.modal = Some(Modal::Help);
            return Action::None;
        }
        match self.screen {
            Screen::Welcome => self.on_welcome(k),
            Screen::Wizard => self.on_wizard(k, ctrl),
            Screen::Build => self.on_build(k),
        }
    }

    fn request_quit(&mut self) -> Action {
        if self.build.as_ref().is_some_and(BuildView::running) {
            self.modal = Some(Modal::ConfirmCancel);
            return Action::None;
        }
        if self.dirty() {
            self.modal = Some(Modal::ConfirmQuit);
            return Action::None;
        }
        Action::Quit
    }

    fn on_modal(&mut self, m: Modal, k: KeyEvent) -> Action {
        let yes = matches!(k.code, KeyCode::Char('s' | 'S' | 'y' | 'Y') | KeyCode::Enter);
        let no = matches!(k.code, KeyCode::Char('n' | 'N'));
        let esc = matches!(k.code, KeyCode::Esc | KeyCode::Char('q'));
        match m {
            Modal::Help => {
                self.modal = None;
                Action::None
            }
            Modal::ConfirmQuit => {
                if yes {
                    self.modal = None;
                    self.save();
                    if !self.dirty() {
                        return Action::Quit;
                    }
                } else if no {
                    return Action::Quit;
                } else if esc {
                    self.modal = None;
                }
                Action::None
            }
            Modal::NeedRoot(job) => {
                if yes {
                    self.modal = None;
                    self.save();
                    if !self.dirty() {
                        return Action::Elevate(job);
                    }
                } else if esc || no {
                    self.modal = None;
                }
                Action::None
            }
            Modal::ConfirmCancel => {
                if yes {
                    if let Some(b) = &self.build {
                        b.cancel.store(true, Ordering::SeqCst);
                    }
                    self.modal = None;
                    self.notify(ToastKind::Warn, "Cancelando: terminando procesos y desmontando el chroot…");
                } else if esc || no {
                    self.modal = None;
                }
                Action::None
            }
            Modal::ConfirmReset => {
                if yes {
                    self.modal = None;
                    self.start_over();
                } else if esc || no {
                    self.modal = None;
                }
                Action::None
            }
            Modal::AfterShell => {
                if yes {
                    self.modal = None;
                    return self.try_job(Job::Iso);
                } else if esc || no {
                    self.modal = None;
                    self.notify(ToastKind::Ok, "Cuando quieras: «Construir» rehace todo, o sudo lexibuilder iso empaqueta lo retocado");
                }
                Action::None
            }
        }
    }

    fn on_welcome(&mut self, k: KeyEvent) -> Action {
        match k.code {
            KeyCode::Char('q') | KeyCode::Esc => return self.request_quit(),
            KeyCode::Left | KeyCode::Up | KeyCode::Char('h' | 'k') | KeyCode::BackTab => self.menu = self.menu.saturating_sub(1),
            KeyCode::Right | KeyCode::Down | KeyCode::Char('l' | 'j') | KeyCode::Tab => self.menu = (self.menu + 1).min(MENU.len() - 1),
            KeyCode::Char('?') => self.modal = Some(Modal::Help),
            KeyCode::Char('r') => {
                self.host = HostReport::probe();
                self.notify(ToastKind::Ok, "Herramientas del host verificadas de nuevo");
            }
            // cada opción tiene su tecla: la elige y la abre
            KeyCode::Char(c) if MENU.iter().any(|(k, ..)| k.starts_with(c)) => {
                self.menu = MENU.iter().position(|(k, ..)| k.starts_with(c)).unwrap_or(0);
                return self.open_menu();
            }
            KeyCode::Enter | KeyCode::Char(' ') => return self.open_menu(),
            _ => {}
        }
        Action::None
    }

    fn open_menu(&mut self) -> Action {
        match self.menu {
            0 => self.open_wizard(0),
            1 => return self.try_job(Job::Build),
            2 => return self.try_job(Job::Shell),
            4 => {
                if self.is_fresh() {
                    self.notify(ToastKind::Ok, "Ya es una distro nueva: empezá por Diseñar");
                } else {
                    self.modal = Some(Modal::ConfirmReset);
                }
            }
            _ => {
                if self.iso_exists() {
                    return Action::RunQemu;
                }
                self.notify(ToastKind::Warn, "Todavía no hay ISO: construila primero.");
            }
        }
        Action::None
    }

    pub fn try_build(&mut self) -> Action {
        self.try_job(Job::Build)
    }

    /// Antes de un trabajo con root: valida, revisa herramientas y, si no somos root,
    /// ofrece relanzar con sudo.
    pub fn try_job(&mut self, job: Job) -> Action {
        if job != Job::Build && !self.proj.rootfs_ready() {
            self.notify(ToastKind::Warn, "Todavía no hay un rootfs construido: hacé primero un build completo.");
            return Action::None;
        }

        let issues = self.cfg.validate();
        if let Some(first) = issues.first() {
            let step = Step::ALL.iter().position(|s| s.section() == Some(first.section)).unwrap_or(0);
            self.open_wizard(step);
            self.notify(ToastKind::Error, format!("Antes de construir: {}", first.msg));
            return Action::None;
        }
        if let Some(hint) = self.host.install_hint() {
            self.notify(ToastKind::Error, format!("Faltan herramientas en el host: {hint}"));
            return Action::None;
        }
        if !self.system.root {
            self.modal = Some(Modal::NeedRoot(job));
            return Action::None;
        }
        if self.dirty() {
            self.save();
            if self.dirty() {
                return Action::None;
            }
        }
        Action::Start(job)
    }

    fn on_wizard(&mut self, k: KeyEvent, ctrl: bool) -> Action {
        let field = self.focused();
        let kind = field.map(Field::kind);
        let text = field.is_some_and(Field::is_text);

        // teclas globales del asistente
        match k.code {
            KeyCode::Char('s') if ctrl => {
                self.save();
                return Action::None;
            }
            KeyCode::Char('b') if ctrl => return self.try_build(),
            KeyCode::Char('r') if ctrl => {
                self.wiz.reveal = !self.wiz.reveal;
                return Action::None;
            }
            KeyCode::Char('u') if ctrl && text => {
                self.edit(|b, c| {
                    b.clear();
                    *c = 0;
                });
                return Action::None;
            }
            KeyCode::Esc => {
                self.wiz.visited[self.wiz.step] = true;
                self.screen = Screen::Welcome;
                return Action::None;
            }
            KeyCode::Tab | KeyCode::PageDown => {
                self.go_step((self.wiz.step + 1).min(Step::ALL.len() - 1));
                return Action::None;
            }
            KeyCode::BackTab | KeyCode::PageUp => {
                self.go_step(self.wiz.step.saturating_sub(1));
                return Action::None;
            }
            KeyCode::Up => {
                self.walk(-1);
                return Action::None;
            }
            KeyCode::Down => {
                self.walk(1);
                return Action::None;
            }
            // número de paso (0 = el 10): directo si no se está escribiendo, si no con Alt
            KeyCode::Char(c @ '0'..='9') if !ctrl && (!text || k.modifiers.contains(KeyModifiers::ALT)) => {
                let n = c.to_digit(10).unwrap_or(0) as usize;
                let step = if n == 0 { 9 } else { n - 1 };
                if step < Step::ALL.len() {
                    self.go_step(step);
                }
                return Action::None;
            }
            _ => {}
        }

        let Some(field) = field else { return Action::None };
        let summary = self.step() == Step::Summary;
        match (kind.unwrap(), k.code) {
            (_, KeyCode::Enter) if summary => return self.try_build(),
            (Kind::Text | Kind::Secret, code) => match code {
                KeyCode::Enter => self.advance(),
                KeyCode::Char(c) if !ctrl => self.edit(|b, cur| {
                    let at = byte_at(b, *cur);
                    b.insert(at, c);
                    *cur += 1;
                }),
                KeyCode::Backspace => self.edit(|b, cur| {
                    if *cur > 0 {
                        *cur -= 1;
                        let at = byte_at(b, *cur);
                        b.remove(at);
                    }
                }),
                KeyCode::Delete => self.edit(|b, cur| {
                    if *cur < b.chars().count() {
                        let at = byte_at(b, *cur);
                        b.remove(at);
                    }
                }),
                KeyCode::Left => self.wiz.cursor = self.wiz.cursor.saturating_sub(1),
                KeyCode::Right => self.wiz.cursor = (self.wiz.cursor + 1).min(self.wiz.buf.chars().count()),
                KeyCode::Home => self.wiz.cursor = 0,
                KeyCode::End => self.wiz.cursor = self.wiz.buf.chars().count(),
                _ => {}
            },
            (Kind::Choice, code) => match code {
                KeyCode::Left | KeyCode::Char('h') => field.cycle(&mut self.cfg, -1),
                KeyCode::Right | KeyCode::Char('l' | ' ') => field.cycle(&mut self.cfg, 1),
                KeyCode::Enter => self.advance(),
                _ => {}
            },
            (Kind::Toggle | Kind::Check, code) => match code {
                KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right => field.toggle(&mut self.cfg, &mut self.run),
                KeyCode::Char('a') if kind == Some(Kind::Check) => {
                    self.cfg.packages.groups = crate::catalog::GROUPS.iter().map(|g| g.id.to_string()).collect();
                }
                KeyCode::Char('n') if kind == Some(Kind::Check) => self.cfg.packages.groups.clear(),
                KeyCode::Enter => self.advance(),
                _ => {}
            },
            (Kind::Radio, code) => match code {
                KeyCode::Char(' ') => field.toggle(&mut self.cfg, &mut self.run),
                KeyCode::Enter => {
                    field.toggle(&mut self.cfg, &mut self.run);
                    self.go_step(self.wiz.step + 1);
                }
                _ => {}
            },
        }
        Action::None
    }

    fn on_build(&mut self, k: KeyEvent) -> Action {
        let Some(b) = self.build.as_mut() else {
            self.screen = Screen::Welcome;
            return Action::None;
        };
        let running = b.running();
        let page = self.log_height.max(2) - 1;
        let max = b.logs.len().saturating_sub(1);
        match k.code {
            KeyCode::Up | KeyCode::Char('k') => b.scroll = (b.scroll + 1).min(max),
            KeyCode::Down | KeyCode::Char('j') => b.scroll = b.scroll.saturating_sub(1),
            KeyCode::PageUp => b.scroll = (b.scroll + page).min(max),
            KeyCode::PageDown => b.scroll = b.scroll.saturating_sub(page),
            KeyCode::Home | KeyCode::Char('g') => b.scroll = max,
            KeyCode::End | KeyCode::Char('G') => b.scroll = 0,
            KeyCode::Char('?') => self.modal = Some(Modal::Help),
            KeyCode::Char('q') | KeyCode::Esc if running => self.modal = Some(Modal::ConfirmCancel),
            KeyCode::Char('q') => return Action::Quit,
            KeyCode::Esc => self.screen = Screen::Welcome,
            KeyCode::Char('r') if !running => {
                let ok = matches!(b.finished, Some((_, Ok(_))));
                let job = b.job;
                if ok && job != Job::Shell {
                    return Action::RunQemu;
                }
                // reintentar
                return self.try_job(job);
            }
            KeyCode::Char('t') if !running => return self.try_job(Job::Shell),
            _ => {}
        }
        Action::None
    }
}

/// Índice en bytes de la posición `chars` (para editar texto con acentos).
fn byte_at(s: &str, chars: usize) -> usize {
    s.char_indices().nth(chars).map_or(s.len(), |(i, _)| i)
}

/// Ruta relativa al proyecto, para mostrar.
pub fn rel(proj: &Project, p: &std::path::Path) -> String {
    p.strip_prefix(&proj.root).map(|r| r.display().to_string()).unwrap_or_else(|_| p.display().to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ratatui::crossterm::event::KeyEvent;

    pub fn app() -> App {
        let proj = Project::new(std::path::Path::new(".")).unwrap();
        App::new(proj, Config::default(), Origin::Default)
    }

    #[test]
    fn empezar_de_cero_desde_el_menu() {
        let dir = std::env::temp_dir().join(format!("lexibuilder-app-reset-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("config")).unwrap();
        std::fs::write(dir.join("config/lexibuilder.toml"), "[distro]\nname = \"vieja\"\n").unwrap();
        let proj = Project::new(&dir).unwrap();
        let (cfg, origin) = proj.load().unwrap();
        let mut a = App::new(proj, cfg, origin);
        assert_eq!(a.cfg.distro.name, "vieja");
        key(&mut a, KeyCode::Char('n'));
        assert!(matches!(a.modal, Some(Modal::ConfirmReset)));
        key(&mut a, KeyCode::Esc);
        assert!(a.modal.is_none() && a.cfg.distro.name == "vieja");
        key(&mut a, KeyCode::Char('n'));
        key(&mut a, KeyCode::Char('s'));
        assert_eq!(a.cfg, Config::default());
        assert_eq!(a.origin, Origin::Default);
        assert!(dir.join("config/lexibuilder.toml.bak").is_file());
        assert!(!dir.join("config/lexibuilder.toml").exists());
        // ya es nueva: no hay nada que apartar
        key(&mut a, KeyCode::Char('n'));
        assert!(a.modal.is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn volver_atras_en_el_asistente() {
        let mut a = app();
        a.open_wizard(2); // Base Debian
        key(&mut a, KeyCode::Up);
        assert_eq!(a.step(), Step::Branding);
        assert_eq!(a.wiz.focus, a.fields().len() - 1, "entra por el último campo");
        key(&mut a, KeyCode::Down);
        assert_eq!(a.step(), Step::Base);
        // número de paso, salvo mientras se escribe en un campo de texto
        a.go_step(Step::ALL.iter().position(|s| *s == Step::Summary).unwrap());
        key(&mut a, KeyCode::Char('3'));
        assert_eq!(a.step(), Step::Base);
        a.go_step(0); // Identidad: el foco está en el nombre (texto)
        key(&mut a, KeyCode::Char('7'));
        assert_eq!(a.step(), Step::Identity);
        a.on_key(KeyEvent::new(KeyCode::Char('0'), KeyModifiers::ALT));
        assert_eq!(a.step(), Step::Summary);
    }

    fn key(app: &mut App, code: KeyCode) {
        app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    fn typ(app: &mut App, s: &str) {
        for c in s.chars() {
            key(app, KeyCode::Char(c));
        }
    }

    #[test]
    fn escribir_extras_con_espacios_y_acentos() {
        let mut a = app();
        a.open_wizard(Step::ALL.iter().position(|s| *s == Step::Packages).unwrap());
        assert_eq!(a.focused(), Some(Field::Extra));
        typ(&mut a, "htop ");
        typ(&mut a, "git");
        assert_eq!(a.cfg.packages.extra, vec!["htop", "git"]);
        assert_eq!(a.wiz.buf, "htop git");
        key(&mut a, KeyCode::Home);
        typ(&mut a, "ñ");
        key(&mut a, KeyCode::Backspace);
        assert_eq!(a.wiz.buf, "htop git");
    }

    #[test]
    fn radio_elige_y_avanza() {
        let mut a = app();
        a.open_wizard(Step::ALL.iter().position(|s| *s == Step::Desktop).unwrap());
        key(&mut a, KeyCode::Down);
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.cfg.packages.desktop, "xfce");
        assert_eq!(a.step(), Step::Packages);
    }

    #[test]
    fn construir_con_errores_lleva_al_paso() {
        let mut a = app();
        a.cfg.distro.hostname = "mal host".into();
        a.try_build();
        assert_eq!(a.screen, Screen::Wizard);
        assert_eq!(a.step(), Step::Identity);
        assert!(a.toast.is_some());
    }
}
