//! lexibuilder: armá tu propia distro Live basada en Debian.

mod build;
mod catalog;
mod cli;
mod config;
mod host;
mod qemu;
mod tui;

use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand, ValueEnum};

use build::{Options, Stage};
use config::{Origin, Project};

#[derive(Parser)]
#[command(name = "lexibuilder", version, about = "Armá tu propia distro Live basada en Debian", long_about = None)]
struct Args {
    /// Directorio del proyecto (config/, overlay/ y build/)
    #[arg(short, long, global = true, env = "LEXIBUILDER_DIR", default_value = ".")]
    dir: PathBuf,
    /// Sin colores
    #[arg(long, global = true)]
    no_color: bool,
    /// Modo de color de la TUI (por defecto se detecta)
    #[arg(long, global = true, hide = true)]
    color: Option<ColorArg>,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Clone, Copy, ValueEnum)]
enum ThenArg {
    Build,
    Shell,
    Iso,
}

#[derive(Clone, Copy, ValueEnum)]
enum ColorArg {
    Truecolor,
    Ansi,
    Mono,
}

#[derive(Subcommand)]
enum Cmd {
    /// Interfaz interactiva (es lo que corre sin argumentos)
    Tui {
        /// Arrancar haciendo un trabajo (lo usa el relanzamiento con sudo)
        #[arg(long, hide = true)]
        then: Option<ThenArg>,
        #[arg(long, hide = true)]
        force_bootstrap: bool,
        #[arg(long, hide = true)]
        pause_shell: bool,
    },
    /// Verifica las herramientas del host
    Check,
    /// Lista perfiles, grupos y escritorios
    Profiles,
    /// Muestra la configuración actual y los paquetes resultantes
    Show,
    /// Construye todo: check → bootstrap → configure → iso (requiere root)
    Build {
        /// Rehacer el sistema base aunque esté en caché
        #[arg(long)]
        force_bootstrap: bool,
        /// Pausar con una shell en el chroot antes de generar la ISO
        #[arg(long)]
        shell: bool,
    },
    /// Shell dentro del rootfs del último build (requiere root). Después: `iso`
    Shell,
    /// Solo el sistema base con debootstrap (requiere root)
    Bootstrap {
        #[arg(long)]
        force: bool,
    },
    /// Solo la configuración del rootfs (requiere root)
    Configure,
    /// Solo squashfs + ISO (requiere root)
    Iso,
    /// Prueba la ISO en QEMU
    Run {
        /// Arrancar con UEFI (OVMF)
        #[arg(long, conflicts_with = "bios")]
        uefi: bool,
        /// Arrancar con BIOS legacy
        #[arg(long)]
        bios: bool,
        /// Sin ventana: todo por la consola serie en esta terminal
        #[arg(long)]
        nographic: bool,
        /// Memoria en MB
        #[arg(long)]
        ram: Option<u32>,
    },
    /// Borra staging e ISOs (--all también la base, el rootfs y la caché de paquetes)
    Clean {
        #[arg(long)]
        all: bool,
    },
}

fn main() -> ExitCode {
    let args = Args::parse();
    let paint = cli::Paint::new(args.no_color);
    match run(args, &paint) {
        Ok(code) => code,
        Err(e) => {
            tui::restore_terminal();
            eprintln!("{} {e:#}", paint.red("✗"));
            ExitCode::FAILURE
        }
    }
}

fn run(args: Args, paint: &cli::Paint) -> Result<ExitCode> {
    let proj = Project::new(&args.dir)?;
    let cancel = Arc::new(AtomicBool::new(false));
    // Ctrl-C / SIGTERM: se marca la cancelación, el build mata lo que corre y desmonta.
    // (No hay "segundo Ctrl-C sale de una": dentro de la shell del chroot Ctrl-C es normal
    // y salir de golpe dejaría montajes colgados.)
    for sig in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM] {
        signal_hook::flag::register(sig, cancel.clone())?;
    }
    let color = match args.color {
        Some(ColorArg::Truecolor) => tui::ColorMode::TrueColor,
        Some(ColorArg::Ansi) => tui::ColorMode::Ansi,
        Some(ColorArg::Mono) => tui::ColorMode::Mono,
        None => tui::ColorMode::detect(args.no_color),
    };

    let load = || -> Result<config::Config> {
        let (cfg, origin) = proj.load()?;
        match origin {
            Origin::File => {}
            Origin::Default => bail!("no hay configuración en {}. Creala con: lexibuilder", proj.config.display()),
        }
        Ok(cfg)
    };

    let cmd = args.cmd.unwrap_or(Cmd::Tui { then: None, force_bootstrap: false, pause_shell: false });
    match cmd {
        Cmd::Tui { then, force_bootstrap, pause_shell } => {
            let then = then.map(|t| match t {
                ThenArg::Build => tui::Job::Build,
                ThenArg::Shell => tui::Job::Shell,
                ThenArg::Iso => tui::Job::Iso,
            });
            let exit = tui::run(tui::Start { proj: proj.clone(), color, then, force_bootstrap, pause_shell, cancel })?;
            match exit {
                tui::Exit::Quit => {}
                tui::Exit::Elevate { then, force_bootstrap, pause_shell } => {
                    // se reemplaza este proceso por `sudo lexibuilder … tui --then …`
                    let exe = std::env::current_exe()?;
                    let mut c = std::process::Command::new("sudo");
                    c.arg("--").arg(exe).arg("--dir").arg(&proj.root).arg("--color").arg(color.arg());
                    c.args(["tui", "--then"]);
                    c.arg(match then {
                        tui::Job::Build => "build",
                        tui::Job::Shell => "shell",
                        tui::Job::Iso => "iso",
                    });
                    if force_bootstrap {
                        c.arg("--force-bootstrap");
                    }
                    if pause_shell {
                        c.arg("--pause-shell");
                    }
                    println!("Esto necesita root: pidiendo permisos con sudo…");
                    let err = c.exec();
                    bail!("no se pudo ejecutar sudo: {err}");
                }
            }
        }
        Cmd::Check => {
            return Ok(if cli::check(paint) { ExitCode::SUCCESS } else { ExitCode::FAILURE });
        }
        Cmd::Profiles => cli::profiles(paint),
        Cmd::Show => cli::show(&load()?, &proj, paint),
        Cmd::Build { force_bootstrap, shell } => {
            cli::build(load()?, proj, &Stage::pipeline(shell), Options { force_bootstrap }, cancel, paint)?;
        }
        Cmd::Shell => {
            cli::build(load()?, proj.clone(), &[Stage::Check, Stage::Shell], Options::default(), cancel, paint)?;
            println!("\n{} Para empaquetar los cambios sin rehacer el rootfs: sudo lexibuilder iso", paint.blue("·"));
        }
        Cmd::Bootstrap { force } => {
            cli::build(load()?, proj, &[Stage::Bootstrap], Options { force_bootstrap: force }, cancel, paint)?;
        }
        Cmd::Configure => cli::build(load()?, proj, &[Stage::Configure], Options::default(), cancel, paint)?,
        Cmd::Iso => cli::build(load()?, proj, &[Stage::Iso], Options::default(), cancel, paint)?,
        Cmd::Run { uefi, bios, nographic, ram } => {
            let cfg = load()?;
            let opts = qemu::QemuOpts { uefi: if uefi { Some(true) } else if bios { Some(false) } else { None }, nographic, ram };
            let mut q = qemu::command(&cfg, &proj.iso_path(&cfg), &opts)?;
            for n in &q.notes {
                eprintln!("{} {n}", paint.yellow("▲"));
            }
            eprintln!("{} Arrancando QEMU: {}", paint.blue("·"), q.summary);
            let err = q.cmd.exec();
            bail!("no se pudo ejecutar QEMU: {err}");
        }
        Cmd::Clean { all } => clean(&proj, all, paint)?,
    }
    Ok(ExitCode::SUCCESS)
}

fn clean(proj: &Project, all: bool, paint: &cli::Paint) -> Result<()> {
    let hint = |e: anyhow::Error| {
        if host::is_root() { e } else { e.context("probá con sudo (lo generado por el build es de root)") }
    };
    build::safe_remove(&proj.staging).map_err(hint)?;
    if let Ok(rd) = std::fs::read_dir(&proj.build) {
        for e in rd.flatten() {
            if e.path().extension().is_some_and(|x| x == "iso") {
                std::fs::remove_file(e.path()).map_err(|e| hint(e.into()))?;
            }
        }
    }
    println!("{} Borrados staging e ISOs", paint.green("✓"));
    if all {
        for dir in [&proj.rootfs, &proj.base, &proj.build.join("cache")] {
            build::safe_remove(dir).map_err(hint)?;
        }
        let _ = std::fs::remove_file(&proj.base_stamp);
        println!("{} Borrados también la base, el rootfs y la caché de paquetes", paint.green("✓"));
    } else {
        println!("{} Se conservan la base y la caché de paquetes (--all para borrarlas)", paint.blue("·"));
    }
    Ok(())
}
