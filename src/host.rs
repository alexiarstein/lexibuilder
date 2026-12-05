//! Datos del sistema anfitrión: herramientas instaladas, root, sudo, KVM, OVMF.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const SBIN: &[&str] = &["/usr/local/sbin", "/usr/sbin", "/sbin"];

/// PATH para los comandos que se ejecutan (debootstrap y compañía viven en sbin).
pub const SAFE_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

/// Busca un ejecutable en PATH y en los sbin (que a usuarios comunes no les suelen estar en PATH).
pub fn which(cmd: &str) -> Option<PathBuf> {
    if cmd.contains('/') {
        return Some(PathBuf::from(cmd));
    }
    let path = env::var("PATH").unwrap_or_default();
    path.split(':')
        .filter(|d| !d.is_empty())
        .chain(SBIN.iter().copied())
        .map(|d| Path::new(d).join(cmd))
        .find(|p| is_executable(p))
}

fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(p).map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
}

/// UID efectivo, leído de /proc (sin depender de libc).
pub fn euid() -> Option<u32> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("Uid:"))?;
    line.split_whitespace().nth(2)?.parse().ok()
}

pub fn is_root() -> bool {
    euid() == Some(0)
}

/// Quién llamó a sudo, para devolverle la propiedad de lo que generamos.
pub fn invoker() -> Option<(u32, u32)> {
    let uid = env::var("SUDO_UID").ok()?.parse().ok()?;
    let gid = env::var("SUDO_GID").ok()?.parse().ok()?;
    (uid != 0).then_some((uid, gid))
}

/// Si corremos con sudo, el archivo pasa a ser del usuario que lo invocó.
pub fn give_to_invoker(path: &Path) {
    if let (true, Some((uid, gid))) = (is_root(), invoker()) {
        let _ = std::os::unix::fs::chown(path, Some(uid), Some(gid));
    }
}

#[derive(Debug, Clone)]
pub struct SystemInfo {
    pub host: String,
    pub user: String,
    pub root: bool,
}

impl SystemInfo {
    pub fn probe() -> Self {
        let host = fs::read_to_string("/proc/sys/kernel/hostname").map(|s| s.trim().to_string()).unwrap_or_else(|_| "?".into());
        let user = env::var("SUDO_USER")
            .ok()
            .filter(|u| !u.is_empty())
            .or_else(|| env::var("USER").ok())
            .unwrap_or_else(|| "?".into());
        SystemInfo { host, user, root: is_root() }
    }
}

#[derive(Debug, Clone)]
pub struct Tool {
    pub cmd: &'static str,
    pub package: &'static str,
    pub purpose: &'static str,
    /// Hace falta para construir (QEMU es opcional: solo para probar).
    pub required: bool,
    pub path: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct HostReport {
    pub tools: Vec<Tool>,
    pub grub_efi: bool,
    pub grub_bios: bool,
    pub ovmf: Option<PathBuf>,
    pub kvm: bool,
}

const TOOLS: &[(&str, &str, &str, bool)] = &[
    ("debootstrap", "debootstrap", "crear el sistema base", true),
    ("mksquashfs", "squashfs-tools", "comprimir el rootfs", true),
    ("xorriso", "xorriso", "armar la ISO", true),
    ("grub-mkrescue", "grub-common", "hacer la ISO booteable", true),
    ("mformat", "mtools", "partición EFI de la ISO", true),
    ("qemu-system-x86_64", "qemu-system-x86", "probar la ISO (opcional)", false),
];

pub const OVMF_PATHS: &[&str] = &["/usr/share/OVMF/OVMF_CODE_4M.fd", "/usr/share/ovmf/OVMF.fd", "/usr/share/qemu/OVMF.fd"];

impl HostReport {
    pub fn probe() -> Self {
        let tools = TOOLS
            .iter()
            .map(|&(cmd, package, purpose, required)| Tool { cmd, package, purpose, required, path: which(cmd) })
            .collect();
        HostReport {
            tools,
            grub_efi: Path::new("/usr/lib/grub/x86_64-efi").is_dir(),
            grub_bios: Path::new("/usr/lib/grub/i386-pc").is_dir(),
            ovmf: OVMF_PATHS.iter().map(PathBuf::from).find(|p| p.is_file()),
            kvm: Path::new("/dev/kvm").exists(),
        }
    }

    /// Paquetes que faltan para poder construir.
    pub fn missing_packages(&self) -> Vec<&'static str> {
        let mut v: Vec<&str> = self.tools.iter().filter(|t| t.required && t.path.is_none()).map(|t| t.package).collect();
        if !self.grub_efi {
            v.push("grub-efi-amd64-bin");
        }
        if !self.grub_efi && !self.grub_bios {
            v.push("grub-pc-bin");
        }
        v
    }

    pub fn install_hint(&self) -> Option<String> {
        let m = self.missing_packages();
        (!m.is_empty()).then(|| format!("sudo apt install -y {}", m.join(" ")))
    }

    pub fn qemu(&self) -> bool {
        self.tools.iter().any(|t| t.cmd == "qemu-system-x86_64" && t.path.is_some())
    }
}
