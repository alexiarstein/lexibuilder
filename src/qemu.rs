//! Arma la línea de QEMU para probar la ISO.

use std::path::Path;
use std::process::Command;

use anyhow::{Result, bail};

use crate::config::Config;
use crate::host::{self, HostReport};

#[derive(Debug, Clone, Default)]
pub struct QemuOpts {
    /// Some(true) = UEFI, Some(false) = BIOS, None = UEFI si hay OVMF.
    pub uefi: Option<bool>,
    pub nographic: bool,
    pub ram: Option<u32>,
}

pub struct Qemu {
    pub cmd: Command,
    pub notes: Vec<String>,
    pub summary: String,
}

pub fn has_display() -> bool {
    std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some()
}

pub fn command(cfg: &Config, iso: &Path, opts: &QemuOpts) -> Result<Qemu> {
    if !iso.is_file() {
        bail!("no existe la ISO {}: construila primero", iso.display());
    }
    let Some(bin) = host::which("qemu-system-x86_64") else {
        bail!("no está QEMU. Instalalo con: sudo apt install -y qemu-system-x86");
    };
    let h = HostReport::probe();
    let mut notes = Vec::new();
    let ram = opts.ram.unwrap_or(if cfg.has_desktop() { 2048 } else { 1024 });
    let mut cmd = Command::new(bin);
    cmd.args(["-m", &ram.to_string(), "-smp", "2", "-boot", "d", "-nic", "user,model=virtio-net-pci"]);
    cmd.arg("-cdrom").arg(iso);

    let nographic = opts.nographic || !has_display();
    if !opts.nographic && nographic {
        notes.push("No hay pantalla gráfica (DISPLAY/WAYLAND_DISPLAY): QEMU corre en esta terminal.".into());
    }
    if cfg.has_desktop() && !nographic {
        cmd.args(["-vga", "virtio"]);
    }
    let kvm = std::fs::OpenOptions::new().read(true).write(true).open("/dev/kvm").is_ok();
    if kvm {
        cmd.args(["-enable-kvm", "-cpu", "host"]);
    } else {
        notes.push("/dev/kvm no accesible: sin aceleración, va a andar lento.".into());
    }
    let uefi = match opts.uefi {
        Some(u) => u,
        None => h.ovmf.is_some(),
    };
    if uefi {
        match &h.ovmf {
            Some(p) if p.ends_with("OVMF_CODE_4M.fd") => {
                cmd.arg("-drive").arg(format!("if=pflash,format=raw,readonly=on,file={}", p.display()));
            }
            Some(p) => {
                cmd.arg("-bios").arg(p);
            }
            None => bail!("no se encontró firmware OVMF para UEFI. Instalalo con: sudo apt install -y ovmf"),
        }
    }
    if nographic {
        cmd.arg("-nographic");
        notes.push("Elegí la opción \"consola serie\" en GRUB. Para salir de QEMU: Ctrl-A y después X.".into());
    }
    let summary = format!(
        "{} · {} MB · {}{}",
        iso.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(),
        ram,
        if uefi { "UEFI" } else { "BIOS" },
        if kvm { " · KVM" } else { "" }
    );
    Ok(Qemu { cmd, notes, summary })
}
