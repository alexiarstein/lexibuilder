//! Instalador dentro de la ISO: el de consola (`<distro>-install`) y, con escritorio,
//! Calamares con la marca de la distro. Los dos comparten `target-setup`, que convierte la
//! copia del sistema live en un sistema instalado (sin usuario live, sin live-boot).

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use anyhow::Result;

use super::{Builder, LogKind, png};
use crate::catalog;
use crate::config::Config;

const LIB: &str = "usr/lib/lexibuilder";
const SHARE: &str = "usr/share/lexibuilder";
const INSTALL_SH: &str = include_str!("assets/install.sh");
const TARGET_SETUP_SH: &str = include_str!("assets/target-setup.sh");

/// Comillas simples para shell: 'it'\''s'.
pub fn sq(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

fn write(path: &Path, text: &str, mode: u32) -> Result<()> {
    if let Some(d) = path.parent() {
        fs::create_dir_all(d)?;
    }
    fs::write(path, text)?;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    Ok(())
}

/// Datos de la distro que leen los scripts del instalador.
pub fn installer_conf(cfg: &Config) -> String {
    let live_user = cfg.live_user().unwrap_or_default();
    format!(
        "# Generado por lexibuilder: datos de la distro para el instalador.\n\
         DISTRO_ID={}\nDISTRO_NAME={}\nDISTRO_TITLE={}\nBRAND_COLOR={}\nLIVE_USER={}\nINSTALL_CMD={}\n",
        sq(&cfg.os_id()),
        sq(cfg.display_name()),
        sq(&cfg.display_title()),
        sq(if cfg.branding.color.is_empty() { "1" } else { &cfg.branding.color }),
        sq(live_user),
        sq(&cfg.install_command()),
    )
}

/// Aviso al iniciar sesión en consola, solo en la sesión live.
fn login_hint(cfg: &Config) -> String {
    format!(
        "# lexibuilder: en la sesión live, cómo instalar la distro en el disco.\n\
         if [ -d /run/live/medium ] && [ -t 1 ]; then\n\
         \x20   case $- in *i*)\n\
         \x20       if [ \"$(id -u)\" = 0 ]; then _cmd={cmd}; else _cmd=\"sudo \"{cmd}; fi\n\
         \x20       printf '\\n  Para instalar %s en el disco: \\033[1m%s\\033[0m\\n\\n' {title} \"$_cmd\"\n\
         \x20       unset _cmd ;;\n\
         \x20   esac\n\
         fi\n",
        cmd = sq(&cfg.install_command()),
        title = sq(&cfg.display_title()),
    )
}

pub fn install(b: &Builder) -> Result<()> {
    let cfg = &b.cfg;
    let r = &b.proj.rootfs;
    let what = if cfg.graphical_installer() { "Calamares + consola" } else { "consola" };
    b.log(LogKind::Step, format!("Instalador ({what}): {}", cfg.install_command()));

    write(&r.join(LIB).join("installer.conf"), &installer_conf(cfg), 0o644)?;
    write(&r.join(LIB).join("target-setup"), TARGET_SETUP_SH, 0o755)?;
    write(&r.join("usr/sbin").join(cfg.install_command()), INSTALL_SH, 0o755)?;
    write(&r.join("etc/profile.d/lexibuilder-install.sh"), &login_hint(cfg), 0o644)?;
    let logo = png::logo(catalog::color_rgb(&cfg.branding.color), 128);
    fs::create_dir_all(r.join(SHARE))?;
    fs::write(r.join(SHARE).join("logo.png"), &logo)?;

    // el paquete de GRUB de cada firmware (son chicos): el instalador pone el que corresponda,
    // así las actualizaciones de GRUB se reinstalan solas en el sistema instalado
    let debs = r.join(SHARE).join("debs");
    fs::create_dir_all(&debs)?;
    b.activity("Bajando grub-pc y grub-efi-amd64");
    b.exec(b.chroot(&["sh", "-c", "cd /usr/share/lexibuilder/debs && apt-get download grub-pc grub-efi-amd64"]))?;

    if cfg.graphical_installer() {
        calamares(b, &logo)?;
    }
    b.log(LogKind::Ok, format!("Para instalar desde la ISO: sudo {}", cfg.install_command()));
    Ok(())
}

// ───────────────────────────────────────────────────────────── Calamares

fn calamares(b: &Builder, logo: &[u8]) -> Result<()> {
    let cfg = &b.cfg;
    let r = &b.proj.rootfs;
    let etc = r.join("etc/calamares");
    let id = cfg.os_id();
    let brand = etc.join("branding").join(&id);
    fs::create_dir_all(&brand)?;
    fs::write(brand.join("logo.png"), logo)?;
    write(&brand.join("branding.desc"), &branding_desc(cfg), 0o644)?;
    write(&etc.join("settings.conf"), &settings_conf(cfg), 0o644)?;
    for (name, text) in module_confs(cfg) {
        write(&etc.join("modules").join(name), &text, 0o644)?;
    }

    // lanzador: el usuario de la sesión live lo abre desde el menú o el escritorio
    write(&r.join(LIB).join("calamares-root"), CALAMARES_ROOT, 0o755)?;
    write(&r.join(LIB).join("calamares-launch"), CALAMARES_LAUNCH, 0o755)?;
    write(&r.join(LIB).join("desktop-icon"), DESKTOP_ICON, 0o755)?;
    let launcher = format!(
        "[Desktop Entry]\nType=Application\nVersion=1.0\nName=Instalar {name}\nGenericName=Instalador\n\
         Comment=Instala {title} en el disco\nExec=/usr/lib/lexibuilder/calamares-launch\n\
         Icon=/usr/share/lexibuilder/logo.png\nTerminal=false\nCategories=System;\nStartupNotify=true\n",
        name = cfg.display_name(),
        title = cfg.display_title()
    );
    write(&r.join("usr/share/applications/lexibuilder-installer.desktop"), &launcher, 0o644)?;
    write(
        &r.join("etc/xdg/autostart/lexibuilder-installer.desktop"),
        "[Desktop Entry]\nType=Application\nName=Ícono del instalador\nExec=/usr/lib/lexibuilder/desktop-icon\n\
         NoDisplay=true\nX-GNOME-Autostart-Phase=Initialization\n",
        0o644,
    )?;
    b.log(LogKind::Ok, format!("Calamares con la marca {} (ícono \"Instalar {}\" en el escritorio)", cfg.display_title(), cfg.display_name()));
    Ok(())
}

const CALAMARES_ROOT: &str = r#"#!/bin/sh
# lexibuilder: Calamares como root. live-boot deja en /etc/fstab el overlay de la sesión
# live y eso confunde al particionador, así que se aparta mientras corre.
restore() { [ -f /etc/fstab.lexibuilder ] && mv /etc/fstab.lexibuilder /etc/fstab; }
if [ -f /etc/fstab ]; then
    mv /etc/fstab /etc/fstab.lexibuilder
    trap restore EXIT
    trap 'exit 130' INT TERM
fi
HOME=/root
export HOME
calamares "$@"
"#;

const CALAMARES_LAUNCH: &str = r#"#!/bin/sh
# lexibuilder: abre el instalador gráfico con permisos de root.
ROOT_CMD=/usr/lib/lexibuilder/calamares-root
[ "$(id -u)" = 0 ] && exec "$ROOT_CMD"
if [ -z "${XAUTHORITY:-}" ] && [ -f "$HOME/.Xauthority" ]; then
    XAUTHORITY=$HOME/.Xauthority
    export XAUTHORITY
fi
# la sesión live tiene permiso para esto sin contraseña (/etc/sudoers.d/lexibuilder-live)
if sudo -n -l "$ROOT_CMD" >/dev/null 2>&1; then
    exec sudo -n -E "$ROOT_CMD"
fi
exec pkexec env DISPLAY="${DISPLAY:-}" XAUTHORITY="${XAUTHORITY:-}" WAYLAND_DISPLAY="${WAYLAND_DISPLAY:-}" \
    XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-}" "$ROOT_CMD"
"#;

const DESKTOP_ICON: &str = r#"#!/bin/sh
# lexibuilder: en la sesión live, deja "Instalar …" en el escritorio.
[ -d /run/live/medium ] || exit 0
src=/usr/share/applications/lexibuilder-installer.desktop
[ -f "$src" ] || exit 0
dir=$(xdg-user-dir DESKTOP 2>/dev/null || true)
[ -n "$dir" ] || dir=$HOME/Desktop
mkdir -p "$dir"
cp "$src" "$dir/"
chmod +x "$dir/lexibuilder-installer.desktop"
# XFCE y otros piden marcarlo como confiable para poder abrirlo con doble clic
if command -v gio >/dev/null; then
    gio set "$dir/lexibuilder-installer.desktop" metadata::trusted true 2>/dev/null || true
    gio set -t string "$dir/lexibuilder-installer.desktop" metadata::xfce-exe-checksum \
        "$(sha256sum "$dir/lexibuilder-installer.desktop" | cut -d' ' -f1)" 2>/dev/null || true
fi
"#;

/// Comillas dobles de YAML (la validación ya sacó comillas y barras de los nombres).
fn yq(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

pub fn branding_desc(cfg: &Config) -> String {
    let (r, g, b) = catalog::color_rgb(&cfg.branding.color);
    let dark = |t: f64| {
        let m = |c: u8| (f64::from(c) * t).round() as u8;
        format!("#{:02x}{:02x}{:02x}", m(r), m(g), m(b))
    };
    let url = if cfg.branding.url.is_empty() { String::new() } else { format!("    productUrl:          {0}\n    supportUrl:          {0}\n", yq(&cfg.branding.url)) };
    format!(
        "---\n# Generado por lexibuilder para {title}.\ncomponentName:  {id}\n\n\
         welcomeStyleCalamares: false\nwelcomeExpandingLogo: true\nwindowExpanding: normal\nwindowSize: 860px,600px\nwindowPlacement: center\n\n\
         strings:\n    productName:         {name}\n    shortProductName:    {name}\n    version:             {version}\n    shortVersion:        {version}\n\
         \x20   versionedName:       {vtitle}\n    shortVersionedName:  {vtitle}\n    bootloaderEntryName: {name}\n{url}\n\
         images:\n    productLogo:         \"logo.png\"\n    productIcon:         \"logo.png\"\n    productWelcome:      \"logo.png\"\n\n\
         slideshow: [ \"logo.png\" ]\n\n\
         style:\n    SidebarBackground:        \"{side}\"\n    SidebarText:              \"#ffffff\"\n    SidebarTextCurrent:       \"#ffffff\"\n    SidebarBackgroundCurrent: \"{current}\"\n",
        title = cfg.display_title(),
        id = cfg.os_id(),
        name = yq(cfg.display_name()),
        version = yq(&cfg.distro.version),
        vtitle = yq(&cfg.display_title()),
        side = dark(0.30),
        current = dark(0.55),
    )
}

pub fn settings_conf(cfg: &Config) -> String {
    format!(
        "---\n# Generado por lexibuilder para {title}.\nmodules-search: [ local, /usr/lib/calamares/modules ]\n\n\
         instances:\n\
         - id: prepare\n  module: shellprocess\n  config: shellprocess-prepare.conf\n\
         - id: grubpkg\n  module: shellprocess\n  config: shellprocess-grubpkg.conf\n\
         - id: finish\n  module: shellprocess\n  config: shellprocess-finish.conf\n\n\
         sequence:\n\
         - show:\n  - welcome\n  - locale\n  - keyboard\n  - partition\n  - users\n  - summary\n\
         - exec:\n  - partition\n  - mount\n  - unpackfs\n  - machineid\n  - fstab\n  - locale\n  - keyboard\n  - localecfg\n\
         \x20 - shellprocess@prepare\n  - users\n  - displaymanager\n  - networkcfg\n  - hwclock\n  - shellprocess@grubpkg\n\
         \x20 - grubcfg\n  - bootloader\n  - initramfscfg\n  - initramfs\n  - shellprocess@finish\n  - umount\n\
         - show:\n  - finished\n\n\
         branding: {id}\nprompt-install: true\ndont-chroot: false\noem-setup: false\n\
         disable-cancel: false\ndisable-cancel-during-exec: false\nquit-at-end: false\n",
        title = cfg.display_title(),
        id = cfg.os_id(),
    )
}

/// Configuración de cada módulo de Calamares (nombre de archivo, contenido).
pub fn module_confs(cfg: &Config) -> Vec<(&'static str, String)> {
    let shell = |name: &str, cmd: &str| {
        format!("---\ndontChroot: false\ntimeout: 900\nverbose: true\nscript:\n    - \"/usr/lib/lexibuilder/target-setup {cmd}\"\ni18n:\n    name: {}\n", yq(name))
    };
    let support = !cfg.branding.url.is_empty();
    vec![
        (
            "welcome.conf",
            format!(
                "---\nshowSupportUrl: {support}\nshowKnownIssuesUrl: false\nshowReleaseNotesUrl: false\nshowDonateUrl: false\n\
                 requirements:\n    requiredStorage: 8\n    requiredRam: 1.0\n    check: [ storage, ram, root ]\n    required: [ storage, root ]\n"
            ),
        ),
        (
            "partition.conf",
            "---\nefiSystemPartition: \"/boot/efi\"\nefiSystemPartitionSize: 512M\nefiSystemPartitionName: EFI\n\
             userSwapChoices: [ none, small, file ]\ninitialSwapChoice: none\ndrawNestedPartitions: false\n\
             alwaysShowPartitionLabels: true\ndefaultFileSystemType: \"ext4\"\navailableFileSystemTypes: [ \"ext4\" ]\n\
             enableLuksAutomatedPartitioning: false\n"
                .into(),
        ),
        (
            "users.conf",
            "---\ndefaultGroups:\n    - users\n    - cdrom\n    - sudo\n    - audio\n    - dip\n    - video\n    - plugdev\n\
             \x20   - netdev\n    - lpadmin\n    - scanner\n    - bluetooth\nautologinGroup: autologin\ndoAutologin: false\n\
             sudoersGroup: sudo\nsetRootPassword: false\ndoReusePassword: false\npasswordRequirements:\n    nonempty: true\n\
             allowWeakPasswords: true\nallowWeakPasswordsDefault: true\nuser:\n    shell: /bin/bash\n    forbidden_names: [ root ]\n\
             hostname:\n    location: EtcFile\n    writeHostsFile: true\n"
                .into(),
        ),
        ("unpackfs.conf", "---\nunpack:\n    - source: \"/run/live/medium/live/filesystem.squashfs\"\n      sourcefs: \"squashfs\"\n      destination: \"\"\n".into()),
        (
            "mount.conf",
            "---\nextraMounts:\n    - device: proc\n      fs: proc\n      mountPoint: /proc\n    - device: sys\n      fs: sysfs\n      mountPoint: /sys\n\
             \x20   - device: /dev\n      mountPoint: /dev\n      options: [ bind ]\n    - device: /dev/pts\n      mountPoint: /dev/pts\n      options: [ bind ]\n\
             \x20   - device: tmpfs\n      fs: tmpfs\n      mountPoint: /run\n    - device: /run/udev\n      mountPoint: /run/udev\n      options: [ bind ]\n\
             \x20   - device: efivarfs\n      fs: efivarfs\n      mountPoint: /sys/firmware/efi/efivars\n      efi: true\n"
                .into(),
        ),
        ("fstab.conf", "---\ncrypttabOptions: luks\ntmpOptions:\n    default:\n        tmpfs: false\n    ssd:\n        tmpfs: false\n".into()),
        ("machineid.conf", "---\nsystemd: true\ndbus: true\ndbus-symlink: true\n".into()),
        ("displaymanager.conf", "---\ndisplaymanagers: [ lightdm, gdm, sddm ]\nbasicSetup: false\nsysconfigSetup: false\n".into()),
        (
            "bootloader.conf",
            "---\nefiBootLoader: \"grub\"\nkernelSearchPath: \"/boot\"\ngrubInstall: \"grub-install\"\ngrubMkconfig: \"grub-mkconfig\"\n\
             grubCfg: \"/boot/grub/grub.cfg\"\ngrubProbe: \"grub-probe\"\nefiBootMgr: \"efibootmgr\"\ninstallEFIFallback: true\n"
                .into(),
        ),
        ("initramfs.conf", "---\nkernel: \"all\"\n".into()),
        ("finished.conf", "---\nrestartNowMode: user-unchecked\nrestartNowCommand: \"systemctl -i reboot\"\nnotifyOnFinished: false\n".into()),
        ("shellprocess-prepare.conf", shell("Quitando lo que solo sirve en la sesión live", "prepare")),
        ("shellprocess-grubpkg.conf", shell("Preparando GRUB", "grub-package")),
        ("shellprocess-finish.conf", shell("Borrando el instalador del sistema instalado", "finish")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        let mut c = Config::default();
        c.distro.name = "lexideb".into();
        c.distro.version = "1".into();
        c.branding.pretty_name = "Lexi's Deb".into();
        c
    }

    #[test]
    fn comillas_de_shell() {
        assert_eq!(sq("Lexi's"), r"'Lexi'\''s'");
        let conf = installer_conf(&cfg());
        assert!(conf.contains("DISTRO_NAME='Lexi'\\''s Deb'\n"), "{conf}");
        assert!(conf.contains("INSTALL_CMD='lexideb-install'\n"));
        assert!(conf.contains("LIVE_USER='live'\n"));
    }

    #[test]
    fn calamares_con_la_marca() {
        let c = cfg();
        let b = branding_desc(&c);
        assert!(b.contains("componentName:  lexideb\n"));
        assert!(b.contains("bootloaderEntryName: \"Lexi's Deb\""));
        assert!(!b.to_lowercase().contains("debian"));
        let s = settings_conf(&c);
        assert!(s.contains("branding: lexideb\n"));
        // live-boot se saca antes de generar el initramfs del sistema instalado
        let pos = |m: &str| s.find(m).unwrap();
        assert!(pos("shellprocess@prepare") < pos("  - users\n  - displaymanager"));
        assert!(pos("shellprocess@grubpkg") < pos("  - bootloader"));
        assert!(pos("  - initramfs\n") < pos("shellprocess@finish"));
        let names: Vec<_> = module_confs(&c).into_iter().map(|(n, _)| n).collect();
        assert!(names.contains(&"shellprocess-prepare.conf") && names.contains(&"unpackfs.conf"));
    }

    #[test]
    fn scripts_con_sintaxis_valida() {
        for (name, text) in [("install.sh", INSTALL_SH), ("target-setup.sh", TARGET_SETUP_SH)] {
            let out = std::process::Command::new("bash").args(["-n", "-c", text]).output().unwrap();
            assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stderr));
        }
        for (name, text) in [("calamares-root", CALAMARES_ROOT), ("calamares-launch", CALAMARES_LAUNCH), ("desktop-icon", DESKTOP_ICON)] {
            let out = std::process::Command::new("sh").args(["-n", "-c", text]).output().unwrap();
            assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stderr));
        }
        let hint = login_hint(&cfg());
        let out = std::process::Command::new("sh").args(["-n", "-c", &hint]).output().unwrap();
        assert!(out.status.success(), "{hint}");
    }
}
