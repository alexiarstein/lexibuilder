//! Ejecución de comandos externos: salida línea por línea al registro, stdin opcional
//! y cancelación (mata a todo el grupo de procesos, así no quedan apt o dpkg sueltos).

use std::ffi::OsString;
use std::io::{BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};

use super::{Builder, LogKind};
use crate::host;

pub struct Cmd {
    program: String,
    args: Vec<OsString>,
    env: Vec<(String, String)>,
    stdin: Option<String>,
    /// Los comandos de limpieza (umount) corren aunque se haya cancelado.
    cleanup: bool,
    /// Sin el entorno del host (lo usan los comandos dentro del chroot).
    clean_env: bool,
}

/// Qué hacer con cada línea de salida.
pub enum Line {
    Show,
    Hide,
}

impl Cmd {
    pub fn new(program: &str) -> Self {
        Cmd { program: program.into(), args: Vec::new(), env: Vec::new(), stdin: None, cleanup: false, clean_env: false }
    }

    pub fn arg(mut self, a: impl Into<OsString>) -> Self {
        self.args.push(a.into());
        self
    }

    pub fn args<I, S>(mut self, it: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        self.args.extend(it.into_iter().map(Into::into));
        self
    }

    pub fn env(mut self, k: &str, v: &str) -> Self {
        self.env.push((k.into(), v.into()));
        self
    }

    pub fn stdin(mut self, data: String) -> Self {
        self.stdin = Some(data);
        self
    }

    pub fn cleanup(mut self) -> Self {
        self.cleanup = true;
        self
    }

    fn display(&self) -> String {
        let mut s = self.program.clone();
        for a in &self.args {
            let a = a.to_string_lossy();
            s.push(' ');
            if a.contains(char::is_whitespace) || a.is_empty() {
                s.push_str(&format!("'{a}'"));
            } else {
                s.push_str(&a);
            }
        }
        if s.chars().count() > 240 {
            s = s.chars().take(237).collect::<String>() + "…";
        }
        s
    }
}

impl Builder {
    /// Ejecuta y manda toda la salida al registro.
    pub fn exec(&self, cmd: Cmd) -> Result<()> {
        self.exec_with(cmd, |_| Line::Show)
    }

    /// Ejecuta; `on_line` ve cada línea (para calcular progreso) y decide si se muestra.
    pub fn exec_with(&self, cmd: Cmd, mut on_line: impl FnMut(&str) -> Line) -> Result<()> {
        if !cmd.cleanup {
            self.check_cancel()?;
        }
        let path = host::which(&cmd.program).ok_or_else(|| anyhow!("no se encontró el comando '{}'", cmd.program))?;
        self.log(LogKind::Cmd, cmd.display());
        let mut command = Command::new(&path);
        if cmd.clean_env {
            command.env_clear();
        }
        let mut child = command
            .args(&cmd.args)
            .env("PATH", host::SAFE_PATH)
            .env("LC_ALL", "C.UTF-8")
            .envs(cmd.env.iter().map(|(k, v)| (k, v)))
            .stdin(if cmd.stdin.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // grupo propio: Ctrl-C no le llega directo y lo podemos matar entero
            .process_group(0)
            .spawn()
            .with_context(|| format!("no se pudo ejecutar {}", path.display()))?;

        if let (Some(data), Some(mut stdin)) = (cmd.stdin, child.stdin.take()) {
            thread::spawn(move || {
                let _ = stdin.write_all(data.as_bytes());
            });
        }

        let (tx, rx) = mpsc::channel::<String>();
        let readers: Vec<_> = [child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>), child.stderr.take().map(|s| Box::new(s) as _)]
            .into_iter()
            .flatten()
            .map(|r| {
                let tx = tx.clone();
                thread::spawn(move || read_lines(r, &tx))
            })
            .collect();
        drop(tx);

        let pid = child.id();
        let mut killed_at: Option<Instant> = None;
        loop {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(line) => {
                    if let Line::Show = on_line(&line) {
                        if !line.trim().is_empty() {
                            self.log(LogKind::Output, line);
                        }
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            if !cmd.cleanup && self.cancelled() {
                match killed_at {
                    None => {
                        kill_group(pid, "TERM");
                        killed_at = Some(Instant::now());
                    }
                    Some(t) if t.elapsed() > Duration::from_secs(5) => kill_group(pid, "KILL"),
                    _ => {}
                }
            }
        }
        for r in readers {
            let _ = r.join();
        }
        let status = child.wait()?;
        if killed_at.is_some() {
            bail!("Cancelado.");
        }
        if !status.success() {
            match status.code() {
                Some(c) => bail!("{} terminó con error (código {c})", cmd.program),
                None => bail!("{} terminó por una señal", cmd.program),
            }
        }
        Ok(())
    }

    /// `chroot <rootfs> <comando…>` con un entorno controlado.
    /// Comando dentro del rootfs. Sin el entorno del host: si no, SUDO_USER y compañía
    /// terminan en la ISO (apt anota "Requested-By: <quien construyó>" en su historial).
    pub fn chroot(&self, args: &[&str]) -> Cmd {
        let mut cmd = Cmd::new("chroot")
            .arg(&self.proj.rootfs)
            .args(args.iter().copied())
            .env("DEBIAN_FRONTEND", "noninteractive")
            .env("LANG", "C.UTF-8")
            .env("HOME", "/root")
            .env("USER", "root")
            .env("LOGNAME", "root");
        cmd.clean_env = true;
        cmd
    }

    /// Ejecuta y devuelve si salió bien, sin registrar nada (para preguntas tipo `dpkg -s`).
    pub fn probe(&self, args: &[&str]) -> bool {
        let Some(chroot) = host::which("chroot") else { return false };
        Command::new(chroot)
            .arg(&self.proj.rootfs)
            .args(args)
            .env_clear()
            .env("PATH", host::SAFE_PATH)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
}

/// Corta por '\n' y también por '\r' (las barras de progreso reescriben la línea).
fn read_lines(r: Box<dyn Read + Send>, tx: &mpsc::Sender<String>) {
    let mut r = BufReader::new(r);
    let mut buf = [0u8; 8192];
    let mut cur: Vec<u8> = Vec::new();
    loop {
        match r.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                for &b in &buf[..n] {
                    if b == b'\n' || b == b'\r' {
                        if !cur.is_empty() {
                            let _ = tx.send(String::from_utf8_lossy(&cur).into_owned());
                            cur.clear();
                        }
                    } else {
                        cur.push(b);
                    }
                }
            }
        }
    }
    if !cur.is_empty() {
        let _ = tx.send(String::from_utf8_lossy(&cur).into_owned());
    }
}

fn kill_group(pid: u32, signal: &str) {
    let _ = Command::new("kill")
        .arg(format!("-{signal}"))
        .arg("--")
        .arg(format!("-{pid}"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}
