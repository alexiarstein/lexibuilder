//! Comandos sin interfaz: salida de texto con colores (si la terminal los soporta).

use std::io::IsTerminal;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, mpsc};

use anyhow::{Result, bail};

use crate::build::{self, Builder, Event, LogKind, Options, Stage, StageState};
use crate::catalog;
use crate::config::{Config, Project};
use crate::host::{self, HostReport};

pub struct Paint {
    on: bool,
}

impl Paint {
    pub fn new(no_color: bool) -> Self {
        Paint { on: !no_color && std::env::var_os("NO_COLOR").is_none() && std::io::stdout().is_terminal() }
    }
    fn c(&self, code: &str, s: &str) -> String {
        if self.on { format!("\x1b[{code}m{s}\x1b[0m") } else { s.to_string() }
    }
    pub fn bold(&self, s: &str) -> String {
        self.c("1", s)
    }
    pub fn dim(&self, s: &str) -> String {
        self.c("2", s)
    }
    pub fn blue(&self, s: &str) -> String {
        self.c("1;34", s)
    }
    pub fn green(&self, s: &str) -> String {
        self.c("1;32", s)
    }
    pub fn yellow(&self, s: &str) -> String {
        self.c("1;33", s)
    }
    pub fn red(&self, s: &str) -> String {
        self.c("1;31", s)
    }
    pub fn magenta(&self, s: &str) -> String {
        self.c("35", s)
    }
}

/// Corre etapas imprimiendo el registro. Ctrl-C cancela y desmonta antes de salir.
pub fn build(cfg: Config, proj: Project, stages: &[Stage], opts: Options, cancel: Arc<AtomicBool>, paint: &Paint) -> Result<()> {
    if !host::is_root() {
        bail!("este comando necesita root. Ejecutá: sudo {}", std::env::args().collect::<Vec<_>>().join(" "));
    }
    let (tx, rx) = mpsc::channel();
    let (shell_cfg, shell_proj) = (cfg.clone(), proj.clone());
    let builder = Builder::new(cfg, proj, opts, tx, cancel);
    let stages = stages.to_vec();
    let worker = std::thread::spawn(move || builder.run(&stages));
    for ev in rx {
        match ev {
            Event::Stage(s, StageState::Running) => {
                println!("\n{} {}", paint.blue("━━"), paint.bold(&format!("{} · {}", s.title(), s.detail())));
            }
            Event::Stage(s, StageState::Skipped(why)) => println!("{} {} ({why})", paint.dim("↷"), s.title()),
            Event::Stage(..) | Event::Activity(_) | Event::Progress(_) => {}
            Event::Shell(done) => {
                println!("{}", build::shell_banner(&shell_cfg));
                if let Err(e) = build::interactive_shell(&shell_cfg, &shell_proj) {
                    eprintln!("{} no se pudo abrir la shell: {e}", paint.red("✗"));
                }
                let _ = done.send(());
            }
            Event::Log(kind, text) => match kind {
                LogKind::Step => println!("{} {}", paint.blue("▸"), paint.bold(&text)),
                LogKind::Info => println!("{} {text}", paint.blue("·")),
                LogKind::Ok => println!("{} {text}", paint.green("✓")),
                LogKind::Warn => println!("{} {text}", paint.yellow("▲")),
                LogKind::Error => eprintln!("{} {text}", paint.red("✗")),
                LogKind::Cmd => println!("{}", paint.magenta(&format!("$ {text}"))),
                LogKind::Output => println!("  {}", paint.dim(&text)),
            },
            Event::Finished(Ok(o)) => {
                println!();
                match (&o.iso, o.size) {
                    (Some(iso), Some(size)) => println!(
                        "{} ISO lista en {}: {} ({})",
                        paint.green("✓"),
                        build::human_duration(o.elapsed),
                        paint.bold(&iso.display().to_string()),
                        build::human_size(size)
                    ),
                    _ => println!("{} Listo en {}", paint.green("✓"), build::human_duration(o.elapsed)),
                }
            }
            Event::Finished(Err(_)) => {}
        }
    }
    match worker.join() {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(e)) => bail!("{e}"),
        Err(_) => bail!("el proceso de construcción terminó inesperadamente"),
    }
}

pub fn check(paint: &Paint) -> bool {
    let h = HostReport::probe();
    println!("{}", paint.bold("Herramientas del host"));
    for t in &h.tools {
        match &t.path {
            Some(p) => println!("  {}  {:<20} {}", paint.green("✓"), t.cmd, paint.dim(&p.display().to_string())),
            None if t.required => println!("  {}  {:<20} falta · paquete {}", paint.red("✗"), t.cmd, t.package),
            None => println!("  {}  {:<20} opcional · paquete {} ({})", paint.yellow("▲"), t.cmd, t.package, t.purpose),
        }
    }
    let mark = |ok: bool| if ok { paint.green("✓") } else { paint.yellow("▲") };
    println!("  {}  {:<20} arranque UEFI", mark(h.grub_efi), "grub-efi-amd64-bin");
    println!("  {}  {:<20} arranque BIOS legacy (opcional)", mark(h.grub_bios), "grub-pc-bin");
    println!("  {}  {:<20} UEFI en QEMU (opcional)", mark(h.ovmf.is_some()), "ovmf");
    println!("  {}  {:<20} aceleración de QEMU", mark(h.kvm), "/dev/kvm");
    println!();
    match h.install_hint() {
        Some(hint) => {
            println!("{} Faltan paquetes. Instalalos con:\n\n    {}\n", paint.yellow("▲"), paint.bold(&hint));
            false
        }
        None => {
            println!("{} Todo listo para construir.", paint.green("✓"));
            true
        }
    }
}

pub fn profiles(paint: &Paint) {
    println!("{}", paint.bold("Perfiles de paquetes"));
    for p in catalog::PROFILES {
        println!("  {} {:<14} {}", p.icon, paint.green(p.id), p.desc);
        if !p.packages.is_empty() {
            println!("    {}", paint.dim(&p.packages.join(" ")));
        }
    }
    println!("\n{}", paint.bold("Grupos del perfil personalizada"));
    for g in catalog::GROUPS {
        println!("  {:<16} {:<42} {}", paint.green(g.id), g.desc, paint.dim(&g.packages.join(" ")));
    }
    println!("\n{}", paint.bold("Escritorios"));
    for d in catalog::DESKTOPS {
        println!("  {:<14} {}", paint.blue(d.id), d.desc);
        if !d.packages.is_empty() {
            println!("    {}", paint.dim(&d.packages.join(" ")));
        }
    }
    println!("\n{} {}", paint.bold("Núcleo (siempre):"), catalog::core_packages("amd64").join(" "));
}

pub fn show(cfg: &Config, proj: &Project, paint: &Paint) {
    println!("{}  {}", paint.bold(&cfg.tech_summary()), paint.dim(&proj.config.display().to_string()));
    for s in cfg.package_sets() {
        if !s.packages.is_empty() {
            println!("  {:<11} {}", paint.blue(s.label), s.packages.join(" "));
        }
    }
    println!("  {:<11} {} paquetes", paint.blue("Total"), cfg.all_packages().len());
    println!("  {:<11} {}", paint.blue("ISO"), proj.iso_path(cfg).display());
    let installer = match cfg.image.installer.as_str() {
        "grafico" => format!("Calamares + sudo {}", cfg.install_command()),
        "consola" => format!("sudo {}", cfg.install_command()),
        _ => "ninguno (solo live)".into(),
    };
    println!("  {:<11} {installer}", paint.blue("Instalar"));
    let privacy = if cfg.passwordless() { "para compartir: sin contraseñas" } else { "lleva contraseñas: no la compartas" };
    println!("  {:<11} {privacy}", paint.blue("Privacidad"));
    let issues = cfg.validate();
    for i in &issues {
        println!("  {} {}", paint.red("✗"), i.msg);
    }
}
