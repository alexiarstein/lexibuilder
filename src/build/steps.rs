//! Las cuatro etapas: verificar el host, crear la base, configurar el rootfs y generar la ISO.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use super::chroot::{Mounts, safe_remove};
use super::exec::{Cmd, Line};
use super::installer;
use super::progress::{self, Apt, Debootstrap};
use super::{Builder, LogKind, human_size};
use crate::catalog;
use crate::host::{self, HostReport};

// ───────────────────────────────────────────────────────────── check

pub fn check(b: &Builder) -> Result<()> {
    b.log(LogKind::Step, "Verificando el host");
    if !host::is_root() {
        bail!("construir necesita root (debootstrap, chroot y mount). Ejecutá: sudo lexibuilder");
    }
    let issues = b.cfg.validate();
    if !issues.is_empty() {
        for i in &issues {
            b.log(LogKind::Error, &i.msg);
        }
        bail!("la configuración tiene {} problema(s): corregilos en el asistente", issues.len());
    }
    let h = HostReport::probe();
    for t in &h.tools {
        match &t.path {
            Some(p) => b.log(LogKind::Ok, format!("{:<20} {}", t.cmd, p.display())),
            None if t.required => b.log(LogKind::Error, format!("{:<20} falta (paquete {})", t.cmd, t.package)),
            None => b.log(LogKind::Warn, format!("{:<20} no está ({}): no vas a poder probar la ISO", t.cmd, t.package)),
        }
    }
    let grub = |ok: bool, name: &str, what: &str| {
        if ok {
            b.log(LogKind::Ok, format!("{name:<20} {what}"));
        } else {
            b.log(LogKind::Warn, format!("{name:<20} no está: sin {what}"));
        }
    };
    grub(h.grub_efi, "grub-efi-amd64-bin", "arranque UEFI");
    grub(h.grub_bios, "grub-pc-bin", "arranque BIOS legacy");
    if let Some(hint) = h.install_hint() {
        bail!("faltan herramientas. Instalalas con: {hint}");
    }
    b.progress(Some(1.0));
    Ok(())
}

// ───────────────────────────────────────────────────────────── bootstrap

/// Devuelve `Some(motivo)` si se salteó porque la base ya estaba en caché.
pub fn bootstrap(b: &Builder) -> Result<Option<String>> {
    let p = &b.proj;
    let c = &b.cfg.base;
    let stamp = b.cfg.base_stamp();
    let cached = p.base.join("etc/debian_version").is_file();
    let same = fs::read_to_string(&p.base_stamp).map(|s| s.trim() == stamp).unwrap_or(false);
    // una base copiada sin ser root pierde dueños y permisos (ej. /tmp sin el 1777): apt falla adentro
    let owned_by_root = |rel: &str| fs::symlink_metadata(p.base.join(rel)).is_ok_and(|m| m.uid() == 0);
    let intact = ["", "usr", "tmp"].iter().all(|rel| owned_by_root(rel));

    if cached && same && intact && !b.opts.force_bootstrap {
        b.log(LogKind::Ok, format!("Sistema base en caché ({}): no hace falta debootstrap", p.base.display()));
        b.progress(Some(1.0));
        return Ok(Some("en caché".into()));
    }
    if cached {
        let why = if b.opts.force_bootstrap {
            "se pidió rehacerla"
        } else if !same {
            "cambió el release, la arquitectura o el mirror"
        } else {
            "sus archivos no son de root (¿se copió o movió como usuario?)"
        };
        b.log(LogKind::Info, format!("Rehaciendo la base: {why}"));
    }
    safe_remove(&p.base)?;
    let _ = fs::remove_file(&p.base_stamp);
    fs::create_dir_all(&p.build)?;

    b.log(LogKind::Step, format!("debootstrap de Debian {} ({}) desde {}", c.release, c.arch, c.mirror));
    let mut parser = Debootstrap::default();
    let cmd = Cmd::new("debootstrap")
        .arg(format!("--arch={}", c.arch))
        .arg("--variant=minbase")
        .arg(&c.release)
        .arg(&p.base)
        .arg(&c.mirror);
    let r = b.exec_with(cmd, |line| {
        if let Some((act, f)) = parser.feed(line) {
            b.activity(act);
            b.progress(Some(f));
        }
        Line::Show
    });
    if let Err(e) = r {
        // una base a medio hacer no sirve: que la próxima vez arranque de cero
        let _ = safe_remove(&p.base);
        return Err(e);
    }
    fs::write(&p.base_stamp, format!("{stamp}\n"))?;
    b.log(LogKind::Ok, "Sistema base listo");
    Ok(None)
}

// ───────────────────────────────────────────────────────────── configure

fn write(path: &Path, text: &str) -> Result<()> {
    if let Some(d) = path.parent() {
        fs::create_dir_all(d)?;
    }
    fs::write(path, text).with_context(|| format!("no se pudo escribir {}", path.display()))
}

pub fn configure(b: &Builder) -> Result<()> {
    let p = &b.proj;
    let cfg = &b.cfg;
    let r = &p.rootfs;
    if !p.base.join("etc/debian_version").is_file() {
        bail!("no hay sistema base en {}. Corré primero la etapa de bootstrap", p.base.display());
    }

    // 1. copia limpia de la base: cada build parte de cero, sin restos del anterior
    b.log(LogKind::Step, "Preparando una copia limpia del sistema base");
    b.activity("Copiando la base");
    safe_remove(r)?;
    b.exec(Cmd::new("cp").args(["-a", "--reflink=auto"]).arg(&p.base).arg(r))?;
    b.progress(Some(0.03));

    let mounts = enter_chroot(b)?;
    b.progress(Some(0.05));

    // 2. archivos de sistema
    b.log(LogKind::Step, "Escribiendo configuración del sistema");
    let host = &cfg.distro.hostname;
    write(&r.join("etc/hostname"), &format!("{host}\n"))?;
    write(
        &r.join("etc/hosts"),
        &format!("127.0.0.1   localhost\n127.0.1.1   {host}\n::1         localhost ip6-localhost ip6-loopback\n"),
    )?;
    write_sources(b)?;
    let nodoc = r.join("etc/dpkg/dpkg.cfg.d/01-nodoc");
    if cfg.image.strip_docs {
        write(
            &nodoc,
            "path-exclude /usr/share/doc/*\npath-include /usr/share/doc/*/copyright\npath-exclude /usr/share/man/*\n\
             path-exclude /usr/share/info/*\npath-exclude /usr/share/groff/*\npath-exclude /usr/share/lintian/*\n\
             path-exclude /usr/share/linda/*\n",
        )?;
    } else {
        let _ = fs::remove_file(&nodoc);
    }
    write_branding(b)?;
    // keyboard-configuration respeta este archivo si ya existe al instalarse
    if cfg.locale.keyboard != "us" {
        write(
            &r.join("etc/default/keyboard"),
            &format!(
                "XKBMODEL=\"pc105\"\nXKBLAYOUT=\"{}\"\nXKBVARIANT=\"\"\nXKBOPTIONS=\"\"\nBACKSPACE=\"guess\"\n",
                cfg.locale.keyboard
            ),
        )?;
    }
    b.progress(Some(0.07));

    // 3. paquetes
    let packages = cfg.all_packages();
    b.log(LogKind::Step, format!("Instalando {} paquetes (--no-install-recommends)", packages.len()));
    b.log(LogKind::Info, packages.join(" "));
    b.activity("Actualizando índices de APT");
    b.exec(b.chroot(&["apt-get", "update"]))?;
    b.progress(Some(0.12));
    let mut apt = Apt::default();
    let mut args = vec!["apt-get", "install", "-y", "--no-install-recommends", "-o", "Dpkg::Use-Pty=0"];
    args.extend(packages.iter().map(String::as_str));
    b.exec_with(b.chroot(&args), |line| {
        if let Some((act, f)) = apt.feed(line) {
            b.activity(act);
            b.progress(Some(0.12 + 0.68 * f));
        }
        Line::Show
    })?;
    b.progress(Some(0.80));

    // 4. red: NetworkManager si está, si no dhcpcd (los dos juntos se pisan)
    if b.probe(&["dpkg", "-s", "network-manager"]) {
        b.log(LogKind::Step, "Red: NetworkManager (dhcpcd deshabilitado)");
        b.exec(b.chroot(&["systemctl", "enable", "NetworkManager.service"]))?;
        let _ = b.exec(b.chroot(&["systemctl", "disable", "dhcpcd.service"]));
    } else {
        b.log(LogKind::Step, "Red: dhcpcd");
        b.exec(b.chroot(&["systemctl", "enable", "dhcpcd.service"]))?;
    }

    // 5. idioma, zona horaria y teclado
    configure_locale(b)?;
    b.progress(Some(0.83));

    // 6. usuarios, inicio automático y claves SSH
    configure_users(b)?;
    autologin(b)?;
    ssh_host_keys(b)?;
    b.progress(Some(0.85));

    // 7. instalador (antes del overlay, así se puede pisar el logo o la config de Calamares)
    if cfg.has_installer() {
        installer::install(b)?;
    }
    b.progress(Some(0.87));

    // 8. overlay
    if p.overlay.is_dir() {
        b.log(LogKind::Step, format!("Copiando overlay/ ({} archivos)", p.overlay_files()));
        b.exec(Cmd::new("cp").arg("-a").arg(p.overlay.join(".")).arg(format!("{}/", r.display())))?;
    }

    run_hooks(b)?;

    // 9. initramfs con los hooks de live-boot
    b.log(LogKind::Step, "Regenerando initramfs");
    b.activity("update-initramfs");
    b.exec(b.chroot(&["update-initramfs", "-u", "-k", "all"]))?;
    b.progress(Some(0.95));

    // 10. limpieza: más chico y sin rastros del build
    b.log(LogKind::Step, "Limpiando cachés y temporales");
    b.activity("Limpiando");
    b.exec(b.chroot(&["apt-get", "autoremove", "-y", "--purge"]))?;
    leave_chroot(b, mounts)?;
    if cfg.image.strip_docs {
        strip_docs(r)?;
    }
    b.progress(Some(1.0));
    b.log(LogKind::Ok, "Rootfs configurado");
    Ok(())
}

/// Monta lo necesario y deja el chroot listo para usar apt: DNS del host y sin arrancar servicios.
fn enter_chroot(b: &Builder) -> Result<Mounts<'_>> {
    let r = &b.proj.rootfs;
    let mut mounts = Mounts::new(b);
    mounts.mount_all()?;
    let policy = r.join("usr/sbin/policy-rc.d");
    write(&policy, "#!/bin/sh\nexit 101\n")?;
    fs::set_permissions(&policy, fs::Permissions::from_mode(0o755))?;
    let _ = fs::remove_file(r.join("etc/resolv.conf"));
    fs::copy("/etc/resolv.conf", r.join("etc/resolv.conf")).context("no se pudo copiar /etc/resolv.conf")?;
    Ok(mounts)
}

/// Desmonta y limpia lo temporal: listas de apt, caché, /tmp y el resolv.conf del host
/// (el gestor de red genera uno al bootear).
fn leave_chroot(b: &Builder, mut mounts: Mounts<'_>) -> Result<()> {
    let r = &b.proj.rootfs;
    let _ = fs::remove_file(r.join("usr/sbin/policy-rc.d"));
    mounts.unmount_all();
    for dir in ["var/lib/apt/lists", "var/cache/apt/archives", "tmp", "var/tmp"] {
        empty_dir(&r.join(dir))?;
    }
    let _ = fs::create_dir_all(r.join("var/lib/apt/lists/partial"));
    let _ = fs::create_dir_all(r.join("var/cache/apt/archives/partial"));
    let _ = fs::remove_file(r.join("etc/resolv.conf"));
    scrub(r)
}

/// Lo que no tiene que viajar en la ISO: historiales (también los de "Retocar a mano"),
/// logs del build y lo que tiene que ser propio de cada máquina (machine-id, semilla
/// aleatoria, claves de host SSH).
fn scrub(r: &Path) -> Result<()> {
    let mut homes = vec![r.join("root")];
    if let Ok(rd) = fs::read_dir(r.join("home")) {
        homes.extend(rd.flatten().map(|e| e.path()));
    }
    for h in &homes {
        for f in [".bash_history", ".lesshst", ".viminfo", ".wget-hsts", ".python_history", ".sudo_as_admin_successful", ".local/share/nano/search_history"] {
            let _ = fs::remove_file(h.join(f));
        }
    }
    truncate_logs(&r.join("var/log"))?;
    for f in [
        "var/lib/systemd/random-seed",
        "var/cache/debconf/config.dat-old",
        "var/cache/debconf/templates.dat-old",
        "var/lib/dpkg/status-old",
        "var/cache/apt/pkgcache.bin",
        "var/cache/apt/srcpkgcache.bin",
    ] {
        let _ = fs::remove_file(r.join(f));
    }
    if let Ok(rd) = fs::read_dir(r.join("etc/ssh")) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with("ssh_host_") {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    // machine-id vacío = uno nuevo en cada arranque (el de dbus suele ser un enlace a este)
    fs::write(r.join("etc/machine-id"), "")?;
    let dbus = r.join("var/lib/dbus/machine-id");
    if fs::symlink_metadata(&dbus).is_ok_and(|m| m.is_file()) {
        fs::remove_file(&dbus)?;
    }
    Ok(())
}

/// Vacía los logs (los servicios esperan que los archivos existan) y borra los rotados.
fn truncate_logs(dir: &Path) -> Result<()> {
    let Ok(rd) = fs::read_dir(dir) else { return Ok(()) };
    for e in rd.flatten() {
        let path = e.path();
        let t = e.file_type()?;
        let name = e.file_name().to_string_lossy().into_owned();
        if t.is_dir() {
            truncate_logs(&path)?;
        } else if t.is_file() {
            let rotated = name.ends_with(".gz") || name.ends_with(".old") || name.ends_with(".journal") || name.ends_with(".journal~")
                || name.rsplit_once('.').is_some_and(|(_, n)| n.parse::<u32>().is_ok());
            if rotated {
                fs::remove_file(&path)?;
            } else {
                fs::OpenOptions::new().write(true).truncate(true).open(&path)?;
            }
        }
    }
    Ok(())
}

/// Grupos que se suman al usuario normal (los que existan).
const USER_GROUPS: &[&str] = &["sudo", "users", "audio", "video", "plugdev", "netdev", "cdrom", "dip", "bluetooth", "lpadmin", "scanner"];

fn configure_users(b: &Builder) -> Result<()> {
    let cfg = &b.cfg;
    let u = &cfg.users;
    let r = &b.proj.rootfs;
    b.log(LogKind::Step, if u.public { "Usuarios: ISO para compartir, sin contraseñas" } else { "Configurando usuarios" });
    if u.public || u.root_password.is_empty() {
        b.exec(b.chroot(&["usermod", "-p", "!", "root"]))?;
        b.log(LogKind::Ok, "root bloqueado: se administra con sudo");
    } else {
        b.exec(b.chroot(&["chpasswd"]).stdin(format!("root:{}\n", u.root_password)))?;
    }
    let Some(user) = cfg.live_user() else { return Ok(()) };
    if !b.probe(&["id", user]) {
        b.exec(b.chroot(&["useradd", "-m", "-s", "/bin/bash", user]))?;
    }
    if u.public {
        b.exec(b.chroot(&["passwd", "-d", user]))?;
    } else {
        b.exec(b.chroot(&["chpasswd"]).stdin(format!("{user}:{}\n", u.user_password)))?;
    }
    let groups: Vec<&str> = USER_GROUPS.iter().copied().filter(|g| b.probe(&["getent", "group", g])).collect();
    if !groups.is_empty() {
        b.exec(b.chroot(&["usermod", "-aG", &groups.join(","), user]))?;
    }
    // sudo sin contraseña: la sesión live entera (para compartir) o solo el instalador gráfico
    let rule = if u.public {
        Some(format!("{user} ALL=(ALL:ALL) NOPASSWD: ALL\n"))
    } else if cfg.graphical_installer() {
        Some(format!("{user} ALL=(root) NOPASSWD:SETENV: /usr/lib/lexibuilder/calamares-root\n"))
    } else {
        None
    };
    if let Some(rule) = rule {
        let sudoers = r.join("etc/sudoers.d/lexibuilder-live");
        write(&sudoers, &format!("# lexibuilder: solo para la sesión live (el instalador lo borra)\n{rule}"))?;
        fs::set_permissions(&sudoers, fs::Permissions::from_mode(0o440))?;
    }
    if u.public {
        b.log(LogKind::Ok, format!("Usuario {user} sin contraseña, con sudo ({})", groups.join(" ")));
    } else {
        b.log(LogKind::Ok, format!("Usuario {user} creado ({})", groups.join(" ")));
    }
    Ok(())
}

/// Inicio automático: el usuario normal (o root si no hay) en tty1, o en el gestor de sesiones.
fn autologin(b: &Builder) -> Result<()> {
    let cfg = &b.cfg;
    if !cfg.users.autologin {
        return Ok(());
    }
    let r = &b.proj.rootfs;
    let who = cfg.live_user().unwrap_or("root");
    let d = catalog::desktop(&cfg.packages.desktop);
    match d.map(|d| (d.dm, d.session)) {
        Some(("lightdm", session)) => write(
            &r.join("etc/lightdm/lightdm.conf.d/50-lexibuilder-autologin.conf"),
            &format!("[Seat:*]\nautologin-user={who}\nautologin-user-timeout=0\nautologin-session={session}\n"),
        )?,
        Some(("sddm", session)) => {
            write(&r.join("etc/sddm.conf.d/50-lexibuilder-autologin.conf"), &format!("[Autologin]\nUser={who}\nSession={session}.desktop\n"))?
        }
        Some(("gdm3", _)) => {
            let path = r.join("etc/gdm3/daemon.conf");
            let block = format!("# lexibuilder-live: inicio automático de la sesión live\nAutomaticLoginEnable=true\nAutomaticLogin={who}\n# /lexibuilder-live\n");
            let text = fs::read_to_string(&path).unwrap_or_default();
            let text = match text.find("[daemon]\n") {
                Some(i) => format!("{}{block}{}", &text[..i + 9], &text[i + 9..]),
                None => format!("{text}\n[daemon]\n{block}"),
            };
            write(&path, &text)?;
        }
        _ => write(
            &r.join("etc/systemd/system/getty@tty1.service.d/lexibuilder-autologin.conf"),
            &format!("[Service]\nExecStart=\nExecStart=-/sbin/agetty -o '-p -f -- \\\\u' --noclear --autologin {who} %I $TERM\n"),
        )?,
    }
    let place = d.filter(|d| !d.dm.is_empty()).map_or("tty1".to_string(), |d| d.dm.to_string());
    b.log(LogKind::Ok, format!("Inicio automático: {who} en {place}"));
    Ok(())
}

/// Las claves de host SSH se generan en cada máquina al arrancar: si viajaran en la ISO,
/// todas las copias tendrían las mismas.
fn ssh_host_keys(b: &Builder) -> Result<()> {
    let r = &b.proj.rootfs;
    if !r.join("usr/sbin/sshd").exists() {
        return Ok(());
    }
    write(
        &r.join("etc/systemd/system/lexibuilder-ssh-keys.service"),
        "[Unit]\nDescription=Claves de host SSH propias de esta máquina\nConditionPathExists=!/etc/ssh/ssh_host_ed25519_key\n\
         Before=ssh.service sshd.service ssh.socket\n\n[Service]\nType=oneshot\nExecStart=/usr/bin/ssh-keygen -A\n\n\
         [Install]\nWantedBy=multi-user.target ssh.service ssh.socket\n",
    )?;
    b.exec(b.chroot(&["systemctl", "enable", "lexibuilder-ssh-keys.service"]))?;
    b.log(LogKind::Ok, "SSH: las claves de host se generan en cada máquina, no viajan en la ISO");
    Ok(())
}

/// os-release, issue y motd con la marca de la distro (nada de "Debian GNU/Linux 13").
fn write_branding(b: &Builder) -> Result<()> {
    let cfg = &b.cfg;
    let r = &b.proj.rootfs;
    b.log(LogKind::Step, format!("Marca: {}", cfg.display_title()));
    // base-files es dueño de /usr/lib/os-release: con un diversion sus actualizaciones
    // van a os-release.distrib y no pisan el nuestro
    b.exec(b.chroot(&["dpkg-divert", "--local", "--rename", "--add", "/usr/lib/os-release"]))?;
    write(&r.join("usr/lib/os-release"), &cfg.os_release())?;
    let etc = r.join("etc/os-release");
    if fs::symlink_metadata(&etc).is_err() {
        std::os::unix::fs::symlink("../usr/lib/os-release", &etc)?;
    }
    let title = cfg.display_title();
    write(&r.join("etc/issue"), &format!("{title} \\n \\l\n\n"))?;
    write(&r.join("etc/issue.net"), &format!("{title}\n"))?;
    // reemplaza el texto legal de Debian; overlay/etc/motd (si existe) lo pisa después
    write(&r.join("etc/motd"), &cfg.motd())?;
    Ok(())
}

/// hooks/*.sh: se copian al chroot y se ejecutan en orden, con datos de la distro en el entorno.
fn run_hooks(b: &Builder) -> Result<()> {
    let hooks = b.proj.hook_files();
    if hooks.is_empty() {
        return Ok(());
    }
    let cfg = &b.cfg;
    let dir = b.proj.rootfs.join("tmp/lexibuilder-hooks");
    fs::create_dir_all(&dir)?;
    b.log(LogKind::Step, format!("Corriendo {} hook(s) de hooks/", hooks.len()));
    for h in &hooks {
        let name = h.file_name().unwrap_or_default().to_string_lossy().into_owned();
        b.activity(format!("hook {name}"));
        let dest = dir.join(&name);
        fs::copy(h, &dest).with_context(|| format!("no se pudo copiar {}", h.display()))?;
        fs::set_permissions(&dest, fs::Permissions::from_mode(0o755))?;
        let inside = format!("/tmp/lexibuilder-hooks/{name}");
        let cmd = b
            .chroot(&[inside.as_str()])
            .env("DISTRO_NAME", &cfg.distro.name)
            .env("DISTRO_PRETTY_NAME", cfg.display_name())
            .env("DISTRO_VERSION", &cfg.distro.version)
            .env("DISTRO_HOSTNAME", &cfg.distro.hostname)
            .env("DISTRO_PROFILE", &cfg.packages.profile)
            .env("DISTRO_DESKTOP", &cfg.packages.desktop)
            .env("DISTRO_USER", &cfg.users.user)
            .env("DEBIAN_RELEASE", &cfg.base.release);
        b.exec(cmd).with_context(|| format!("falló el hook {name}"))?;
    }
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

/// Pausa del build: shell interactiva dentro del chroot (la abre quien tenga la terminal).
pub fn shell(b: &Builder) -> Result<()> {
    if !b.proj.rootfs_ready() {
        bail!("no hay un rootfs configurado en {}: hacé primero un build completo", b.proj.rootfs.display());
    }
    let mounts = enter_chroot(b)?;
    b.log(LogKind::Step, "Shell abierta dentro del chroot: los cambios van a la ISO");
    b.activity("Esperando que salgas de la shell (exit)");
    b.progress(None);
    let (tx, rx) = std::sync::mpsc::channel();
    b.send(super::Event::Shell(tx));
    let _ = rx.recv();
    b.reset_cancel();
    b.log(LogKind::Ok, "Saliste de la shell");
    leave_chroot(b, mounts)?;
    b.progress(Some(1.0));
    Ok(())
}

fn write_sources(b: &Builder) -> Result<()> {
    let c = &b.cfg.base;
    let r = &b.proj.rootfs;
    let comps = c.components.join(" ");
    let suites = if catalog::has_updates(&c.release) { format!("{0} {0}-updates", c.release) } else { c.release.clone() };
    let mut text = format!(
        "Types: deb\nURIs: {}\nSuites: {suites}\nComponents: {comps}\nSigned-By: /usr/share/keyrings/debian-archive-keyring.gpg\n",
        c.mirror
    );
    if catalog::has_updates(&c.release) {
        text.push_str(&format!(
            "\nTypes: deb\nURIs: http://security.debian.org/debian-security\nSuites: {}-security\nComponents: {comps}\n\
             Signed-By: /usr/share/keyrings/debian-archive-keyring.gpg\n",
            c.release
        ));
    }
    let _ = fs::remove_file(r.join("etc/apt/sources.list"));
    write(&r.join("etc/apt/sources.list.d/debian.sources"), &text)?;
    b.log(LogKind::Info, format!("Repositorios APT: {suites} ({comps})"));
    Ok(())
}

fn configure_locale(b: &Builder) -> Result<()> {
    let l = &b.cfg.locale;
    let r = &b.proj.rootfs;
    b.log(LogKind::Step, format!("Región: {} · {} · teclado {}", l.lang, l.timezone, l.keyboard));
    if l.lang != "C.UTF-8" {
        let locale_gen = r.join("etc/locale.gen");
        let mut text = fs::read_to_string(&locale_gen).unwrap_or_default();
        let line = format!("{} UTF-8", l.lang);
        if !text.lines().any(|x| x.trim() == line) {
            text.push_str(&format!("{line}\n"));
        }
        write(&locale_gen, &text)?;
        b.activity("Generando locales");
        b.exec(b.chroot(&["locale-gen"]))?;
    }
    write(&r.join("etc/default/locale"), &format!("LANG={}\n", l.lang))?;

    let zone = Path::new("/usr/share/zoneinfo").join(&l.timezone);
    if r.join(zone.strip_prefix("/").unwrap_or(&zone)).is_file() {
        let lt = r.join("etc/localtime");
        let _ = fs::remove_file(&lt);
        std::os::unix::fs::symlink(&zone, &lt)?;
        write(&r.join("etc/timezone"), &format!("{}\n", l.timezone))?;
    } else {
        b.log(LogKind::Warn, format!("No existe la zona horaria {}: queda UTC", l.timezone));
    }
    if l.keyboard != "us" && b.probe(&["test", "-x", "/usr/bin/setupcon"]) {
        // deja la consola lista con el mapa de teclado y la fuente al bootear
        let _ = b.exec(b.chroot(&["setupcon", "--save-only"]));
    }
    Ok(())
}

/// Vacía un directorio sin borrarlo (no sigue enlaces simbólicos).
fn empty_dir(dir: &Path) -> Result<()> {
    let Ok(rd) = fs::read_dir(dir) else { return Ok(()) };
    for e in rd.flatten() {
        let path = e.path();
        if e.file_type()?.is_dir() {
            fs::remove_dir_all(&path)?;
        } else {
            fs::remove_file(&path)?;
        }
    }
    Ok(())
}

fn strip_docs(r: &Path) -> Result<()> {
    let doc = r.join("usr/share/doc");
    if let Ok(rd) = fs::read_dir(&doc) {
        for pkg in rd.flatten() {
            let path = pkg.path();
            if !pkg.file_type()?.is_dir() {
                continue;
            }
            for f in fs::read_dir(&path)?.flatten() {
                if f.file_name() != "copyright" {
                    let fp = f.path();
                    if f.file_type()?.is_dir() { fs::remove_dir_all(fp)? } else { fs::remove_file(fp)? }
                }
            }
        }
    }
    empty_dir(&r.join("usr/share/man"))?;
    empty_dir(&r.join("usr/share/info"))?;
    Ok(())
}

// ───────────────────────────────────────────────────────────── iso

/// El archivo más nuevo de `dir` que empieza con `prefix` (orden de versiones, como `sort -V`).
fn newest(dir: &Path, prefix: &str) -> Option<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(prefix))
        .map(|e| e.path())
        .collect();
    v.sort_by(|a, b| version_cmp(&a.to_string_lossy(), &b.to_string_lossy()));
    v.pop()
}

fn version_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    fn chunks(s: &str) -> Vec<Result<u64, String>> {
        let mut out = Vec::new();
        let mut cur = String::new();
        let mut digit = None;
        for c in s.chars() {
            let d = c.is_ascii_digit();
            if digit.is_some_and(|x| x != d) {
                out.push(if digit == Some(true) { Ok(cur.parse().unwrap_or(0)) } else { Err(cur.clone()) });
                cur.clear();
            }
            digit = Some(d);
            cur.push(c);
        }
        if !cur.is_empty() {
            out.push(if digit == Some(true) { Ok(cur.parse().unwrap_or(0)) } else { Err(cur) });
        }
        out
    }
    chunks(a).cmp(&chunks(b))
}

pub fn iso(b: &Builder) -> Result<PathBuf> {
    let p = &b.proj;
    let cfg = &b.cfg;
    let boot = p.rootfs.join("boot");
    let vmlinuz = newest(&boot, "vmlinuz-");
    let initrd = newest(&boot, "initrd.img-");
    let (Some(vmlinuz), Some(initrd)) = (vmlinuz, initrd) else {
        bail!("no hay kernel ni initrd en {}: corré primero la etapa de configuración", boot.display());
    };

    safe_remove(&p.staging)?;
    fs::create_dir_all(p.staging.join("live"))?;
    fs::create_dir_all(p.staging.join("boot/grub"))?;
    b.log(LogKind::Step, "Copiando kernel e initrd");
    fs::copy(&vmlinuz, p.staging.join("live/vmlinuz"))?;
    fs::copy(&initrd, p.staging.join("live/initrd.img"))?;

    let comp: &[&str] = match cfg.image.compression.as_str() {
        "zstd" => &["-comp", "zstd", "-Xcompression-level", "19"],
        "xz" => &["-comp", "xz", "-Xbcj", "x86"],
        "gzip" => &["-comp", "gzip"],
        other => bail!("compresión SquashFS inválida: {other}"),
    };
    b.log(LogKind::Step, format!("Comprimiendo el rootfs en filesystem.squashfs ({})", cfg.image.compression));
    b.activity(format!("mksquashfs · {}", cfg.image.compression));
    let squash = p.staging.join("live/filesystem.squashfs");
    // el kernel y el initrd ya van sueltos en live/; el instalador necesita el kernel adentro
    // (el initrd del sistema instalado se genera de nuevo, sin live-boot)
    let mut excludes = vec!["-wildcards", "-e", "boot/initrd.img-*"];
    if !cfg.has_installer() {
        excludes.extend(["-e", "boot/vmlinuz-*"]);
    }
    let mut cmd = Cmd::new("mksquashfs").arg(&p.rootfs).arg(&squash).args(comp.iter().copied()).args(excludes).arg("-noappend");
    let percentage = mksquashfs_has_percentage();
    if percentage {
        cmd = cmd.arg("-percentage");
    }
    b.exec_with(cmd, |line| match progress::squashfs_percent(line) {
        Some(f) if percentage => {
            b.progress(Some(0.85 * f));
            b.activity(format!("Comprimiendo · {:.0}%", f * 100.0));
            Line::Hide
        }
        _ => Line::Show,
    })?;
    if let Ok(m) = fs::metadata(&squash) {
        b.log(LogKind::Info, format!("filesystem.squashfs: {}", human_size(m.len())));
    }

    let title = cfg.display_title();
    let name = &title;
    // GRUB también en el puerto serie: así se puede usar con qemu -nographic
    let grub = format!(
        "serial --unit=0 --speed=115200\nterminal_input console serial\nterminal_output console serial\n\n\
         set timeout=5\nset default=0\n\n\
         menuentry \"{title}\" {{\n    linux /live/vmlinuz boot=live quiet\n    initrd /live/initrd.img\n}}\n\n\
         menuentry \"{name} (modo texto + consola serie)\" {{\n    linux /live/vmlinuz boot=live console=tty0 console=ttyS0,115200\n    initrd /live/initrd.img\n}}\n\n\
         menuentry \"{name} (todo en RAM)\" {{\n    linux /live/vmlinuz boot=live toram quiet\n    initrd /live/initrd.img\n}}\n\n\
         menuentry \"{name} (con persistencia)\" {{\n    linux /live/vmlinuz boot=live persistence quiet\n    initrd /live/initrd.img\n}}\n"
    );
    write(&p.staging.join("boot/grub/grub.cfg"), &grub)?;

    let iso = p.iso_path(cfg);
    let _ = fs::remove_file(&iso);
    b.log(LogKind::Step, "Generando la ISO booteable (grub-mkrescue)");
    b.activity("grub-mkrescue");
    b.progress(Some(0.86));
    let cmd = Cmd::new("grub-mkrescue").arg("-o").arg(&iso).arg(&p.staging).args(["--", "-volid"]).arg(cfg.volume_id());
    b.exec_with(cmd, |line| {
        if let Some(f) = progress::xorriso_percent(line) {
            b.progress(Some(0.86 + 0.14 * f));
            Line::Hide
        } else {
            Line::Show
        }
    })?;
    host::give_to_invoker(&iso);
    let size = fs::metadata(&iso).map(|m| human_size(m.len())).unwrap_or_default();
    b.progress(Some(1.0));
    b.log(LogKind::Ok, format!("ISO lista: {} ({size})", iso.display()));
    Ok(iso)
}

fn mksquashfs_has_percentage() -> bool {
    let Some(path) = host::which("mksquashfs") else { return false };
    std::process::Command::new(path)
        .arg("-help")
        .output()
        .map(|o| {
            let all = [o.stdout, o.stderr].concat();
            String::from_utf8_lossy(&all).contains("-percentage")
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering;

    #[test]
    fn orden_de_versiones() {
        assert_eq!(version_cmp("vmlinuz-6.12.9-amd64", "vmlinuz-6.12.10-amd64"), Ordering::Less);
        assert_eq!(version_cmp("vmlinuz-6.12.10", "vmlinuz-6.1.10"), Ordering::Greater);
    }
}
