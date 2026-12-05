//! Motor de construcción. Corre en su propio hilo y avisa todo por un canal de eventos,
//! que consumen la TUI o la salida de texto plano.

mod chroot;
mod exec;
mod installer;
mod png;
mod progress;
mod steps;

use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Result, bail};

pub use chroot::safe_remove;

use crate::config::{Config, Project};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Check,
    Bootstrap,
    Configure,
    /// Pausa con una shell interactiva dentro del chroot.
    Shell,
    Iso,
}

impl Stage {
    /// Build completo; con `shell`, pausa para retocar a mano antes de la ISO.
    pub fn pipeline(shell: bool) -> Vec<Stage> {
        let mut v = vec![Stage::Check, Stage::Bootstrap, Stage::Configure];
        if shell {
            v.push(Stage::Shell);
        }
        v.push(Stage::Iso);
        v
    }

    pub fn title(self) -> &'static str {
        match self {
            Stage::Check => "Verificar host",
            Stage::Bootstrap => "Sistema base",
            Stage::Configure => "Configurar rootfs",
            Stage::Shell => "Retoques a mano",
            Stage::Iso => "Generar ISO",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Stage::Check => "herramientas y permisos",
            Stage::Bootstrap => "debootstrap --variant=minbase",
            Stage::Configure => "paquetes, usuarios y ajustes",
            Stage::Shell => "shell dentro del chroot",
            Stage::Iso => "squashfs + GRUB",
        }
    }

    /// Peso aproximado en el tiempo total, para la barra general.
    pub fn weight(self) -> f64 {
        match self {
            Stage::Check => 0.01,
            Stage::Bootstrap => 0.24,
            Stage::Configure => 0.50,
            Stage::Shell => 0.02,
            Stage::Iso => 0.25,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum StageState {
    Pending,
    Running,
    Done,
    Skipped(String),
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogKind {
    /// Paso del proceso (▸).
    Step,
    Info,
    Ok,
    Warn,
    Error,
    /// Comando que se ejecuta ($).
    Cmd,
    /// Salida de los comandos.
    Output,
}

#[derive(Debug, Clone)]
pub struct Outcome {
    pub iso: Option<PathBuf>,
    pub size: Option<u64>,
    pub elapsed: Duration,
}

#[derive(Debug)]
pub enum Event {
    Stage(Stage, StageState),
    Log(LogKind, String),
    /// Qué está pasando ahora (una línea corta).
    Activity(String),
    /// Avance dentro de la etapa actual, 0..1 (None = indeterminado).
    Progress(Option<f64>),
    /// El build está listo para la shell interactiva: quien tenga la terminal la abre
    /// (con `interactive_shell`) y avisa por el canal cuando termina.
    Shell(Sender<()>),
    Finished(std::result::Result<Outcome, String>),
}

#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Rehacer la base con debootstrap aunque esté en caché.
    pub force_bootstrap: bool,
}

pub struct Builder {
    pub cfg: Config,
    pub proj: Project,
    pub opts: Options,
    tx: Sender<Event>,
    cancel: Arc<AtomicBool>,
    log: Mutex<Option<File>>,
}

impl Builder {
    pub fn new(cfg: Config, proj: Project, opts: Options, tx: Sender<Event>, cancel: Arc<AtomicBool>) -> Self {
        Builder { cfg, proj, opts, tx, cancel, log: Mutex::new(None) }
    }

    pub fn send(&self, e: Event) {
        let _ = self.tx.send(e);
    }

    pub fn log(&self, kind: LogKind, text: impl Into<String>) {
        let text = text.into();
        if let Some(f) = self.log.lock().ok().as_mut().and_then(|g| g.as_mut()) {
            let prefix = match kind {
                LogKind::Step => "==> ",
                LogKind::Info => "[*] ",
                LogKind::Ok => "[+] ",
                LogKind::Warn => "[!] ",
                LogKind::Error => "[x] ",
                LogKind::Cmd => "$ ",
                LogKind::Output => "    ",
            };
            let _ = writeln!(f, "{prefix}{text}");
        }
        self.send(Event::Log(kind, text));
    }

    pub fn activity(&self, text: impl Into<String>) {
        self.send(Event::Activity(text.into()));
    }

    pub fn progress(&self, p: Option<f64>) {
        self.send(Event::Progress(p.map(|p| p.clamp(0.0, 1.0))));
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    /// Un Ctrl-C dentro de la shell interactiva no tiene que cancelar el build.
    pub fn reset_cancel(&self) {
        self.cancel.store(false, Ordering::SeqCst);
    }

    pub fn check_cancel(&self) -> Result<()> {
        if self.cancelled() {
            bail!("Cancelado.");
        }
        Ok(())
    }

    fn open_log(&self) {
        if std::fs::create_dir_all(&self.proj.build).is_err() {
            return;
        }
        if let Ok(f) = File::create(&self.proj.log) {
            crate::host::give_to_invoker(&self.proj.log);
            *self.log.lock().unwrap() = Some(f);
        }
    }

    /// Corre las etapas en orden y manda `Finished` al final (también si falla).
    pub fn run(&self, stages: &[Stage]) -> std::result::Result<Outcome, String> {
        let started = Instant::now();
        self.open_log();
        self.log(LogKind::Info, format!("lexibuilder {} · {}", env!("CARGO_PKG_VERSION"), self.cfg.tech_summary()));
        let mut iso = None;
        let mut result = Ok(());
        for &stage in stages {
            self.send(Event::Stage(stage, StageState::Running));
            self.progress(Some(0.0));
            self.activity(stage.detail());
            let r = match stage {
                Stage::Check => steps::check(self).map(|_| None),
                Stage::Bootstrap => steps::bootstrap(self),
                Stage::Configure => steps::configure(self).map(|_| None),
                Stage::Shell => steps::shell(self).map(|_| None),
                Stage::Iso => steps::iso(self).map(|p| {
                    iso = Some(p);
                    None
                }),
            };
            match r {
                Ok(skipped) => {
                    let state = skipped.map_or(StageState::Done, StageState::Skipped);
                    self.send(Event::Stage(stage, state));
                }
                Err(e) => {
                    self.send(Event::Stage(stage, StageState::Failed));
                    result = Err(e);
                    break;
                }
            }
        }
        let outcome = result.map(|_| Outcome {
            size: iso.as_ref().and_then(|p: &PathBuf| std::fs::metadata(p).ok()).map(|m| m.len()),
            iso,
            elapsed: started.elapsed(),
        });
        let outcome = outcome.map_err(|e| {
            let msg = format!("{e:#}");
            self.log(LogKind::Error, &msg);
            self.log(LogKind::Info, format!("Registro completo en {}", self.proj.log.display()));
            msg
        });
        self.send(Event::Finished(outcome.clone()));
        outcome
    }
}

/// Abre una shell interactiva dentro del rootfs con la terminal actual. Los montajes
/// los tiene que haber hecho la etapa Shell (que espera a que esto termine).
pub fn interactive_shell(cfg: &Config, proj: &Project) -> std::io::Result<std::process::ExitStatus> {
    let chroot = crate::host::which("chroot").unwrap_or_else(|| "chroot".into());
    let term = std::env::var("TERM").unwrap_or_else(|_| "xterm-256color".into());
    std::process::Command::new(chroot)
        .arg(&proj.rootfs)
        .args(["/bin/bash", "--login"])
        .env_clear()
        .env("TERM", term)
        .env("HOME", "/root")
        .env("USER", "root")
        .env("SHELL", "/bin/bash")
        .env("LANG", "C.UTF-8")
        .env("PATH", crate::host::SAFE_PATH)
        // el bash.bashrc de Debian lo muestra en el prompt: (lexideb-chroot)root@…
        .env("debian_chroot", format!("{}-chroot", cfg.distro.name))
        .status()
}

/// Lo que se muestra antes de entrar a la shell.
pub fn shell_banner(cfg: &Config) -> String {
    format!(
        "\n◆ lexibuilder · estás dentro del rootfs de {name}\n\n         \x20 Cambiá lo que quieras: apt install, editar /etc, crear archivos…\n         \x20 La red y APT funcionan. Cuando termines: exit (o Ctrl-D).\n\n         \x20 Ojo: un build completo rehace el rootfs desde cero y estos cambios se pierden.\n         \x20 Para que queden siempre: archivos en overlay/ o scripts en hooks/*.sh.\n",
        name = cfg.display_title()
    )
}

/// Tamaño legible (1.2 GB, 830 MB…).
pub fn human_size(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        format!("{:.2} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.0} MB", b / 1e6)
    } else {
        format!("{:.0} KB", b / 1e3)
    }
}

pub fn human_duration(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}
