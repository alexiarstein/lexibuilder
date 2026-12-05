//! Montajes del chroot (se desmontan solos al salir del alcance, también si algo falla)
//! y borrado seguro: nunca se borra un directorio que tenga algo montado adentro.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

use super::exec::Cmd;
use super::{Builder, LogKind};

pub struct Mounts<'a> {
    b: &'a Builder,
    points: Vec<PathBuf>,
}

impl<'a> Mounts<'a> {
    pub fn new(b: &'a Builder) -> Self {
        Mounts { b, points: Vec::new() }
    }

    fn add(&mut self, cmd: Cmd, target: PathBuf) -> Result<()> {
        fs::create_dir_all(&target)?;
        self.b.exec(cmd.arg(&target))?;
        self.points.push(target);
        Ok(())
    }

    pub fn mount_all(&mut self) -> Result<()> {
        let r = &self.b.proj.rootfs;
        self.b.log(LogKind::Step, "Montando /dev, /proc, /sys y /run en el chroot");
        self.add(Cmd::new("mount").args(["--bind", "/dev"]), r.join("dev"))?;
        self.add(Cmd::new("mount").args(["--bind", "/dev/pts"]), r.join("dev/pts"))?;
        self.add(Cmd::new("mount").args(["-t", "proc", "proc"]), r.join("proc"))?;
        self.add(Cmd::new("mount").args(["-t", "sysfs", "sysfs"]), r.join("sys"))?;
        self.add(Cmd::new("mount").args(["-t", "tmpfs", "tmpfs"]), r.join("run"))?;
        // caché de .deb compartida entre builds: la segunda vez no se descarga de nuevo
        fs::create_dir_all(&self.b.proj.apt_cache)?;
        self.add(Cmd::new("mount").arg("--bind").arg(&self.b.proj.apt_cache), r.join("var/cache/apt/archives"))?;
        Ok(())
    }

    pub fn unmount_all(&mut self) {
        if self.points.is_empty() {
            return;
        }
        self.b.log(LogKind::Step, "Desmontando el chroot");
        while let Some(p) = self.points.pop() {
            if let Err(e) = self.b.exec(Cmd::new("umount").arg("--lazy").arg(&p).cleanup()) {
                self.b.log(LogKind::Warn, format!("no se pudo desmontar {}: {e:#}", p.display()));
            }
        }
    }
}

impl Drop for Mounts<'_> {
    fn drop(&mut self) {
        self.unmount_all();
    }
}

/// Puntos de montaje activos dentro de `path` (incluido `path`).
fn mounts_under(path: &Path) -> Vec<PathBuf> {
    let Ok(text) = fs::read_to_string("/proc/self/mounts") else { return Vec::new() };
    text.lines()
        .filter_map(|l| l.split_whitespace().nth(1))
        .map(|m| PathBuf::from(unescape_mount(m)))
        .filter(|m| m.starts_with(path))
        .collect()
}

/// /proc/self/mounts escapa espacios y demás como \040.
fn unescape_mount(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() && b[i + 1..=i + 3].iter().all(|c| (b'0'..=b'7').contains(c)) {
            let d = |k: usize| u32::from(b[i + k] - b'0');
            out.push((d(1) * 64 + d(2) * 8 + d(3)) as u8);
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Borra un directorio solo si no hay nada montado adentro (un `rm -rf` sobre un /dev
/// montado con --bind borraría los dispositivos del host).
pub fn safe_remove(path: &Path) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let active = mounts_under(path);
    if !active.is_empty() {
        let list: Vec<String> = active.iter().map(|p| p.display().to_string()).collect();
        bail!(
            "hay montajes activos dentro de {}: {}. Desmontalos con: sudo umount -l {}",
            path.display(),
            list.join(", "),
            list.join(" ")
        );
    }
    fs::remove_dir_all(path).map_err(|e| anyhow::anyhow!("no se pudo borrar {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desescapa_montajes() {
        assert_eq!(unescape_mount("/mnt/mi\\040disco"), "/mnt/mi disco");
        assert_eq!(unescape_mount("/sin/escape"), "/sin/escape");
    }
}
