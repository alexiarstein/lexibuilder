//! Configuración de la distro (config/lexibuilder.toml), rutas del proyecto y validación.

use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::catalog;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub distro: Distro,
    pub branding: Branding,
    pub base: Base,
    pub packages: Packages,
    pub locale: Locale,
    pub users: Users,
    pub image: Image,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Distro {
    pub name: String,
    pub version: String,
    pub hostname: String,
}

/// Cómo se presenta la distro: os-release, GRUB, /etc/issue y /etc/motd.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Branding {
    /// Nombre para mostrar ("LexiDeb"). Vacío = el nombre de la distro.
    pub pretty_name: String,
    /// Color ANSI del nombre al bootear (ANSI_COLOR de os-release), ej. "1;34".
    pub color: String,
    /// Sitio web (HOME_URL de os-release). Opcional.
    pub url: String,
    /// Mensaje de bienvenida para /etc/motd. Vacío = sin mensaje.
    pub motd: String,
}

impl Default for Branding {
    fn default() -> Self {
        Branding { pretty_name: "Mi Distro".into(), color: "1;34".into(), url: String::new(), motd: String::new() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Base {
    pub release: String,
    pub arch: String,
    pub mirror: String,
    pub components: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Packages {
    /// minima | full | personalizada
    pub profile: String,
    /// none | xfce | lxqt | i3 | gnome | kde
    pub desktop: String,
    /// Grupos elegidos (solo con el perfil personalizada).
    pub groups: Vec<String>,
    /// Paquetes extra, se suman a todo lo demás.
    pub extra: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Locale {
    pub lang: String,
    pub timezone: String,
    pub keyboard: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Users {
    /// ISO para compartir: usuario live sin contraseña, root bloqueado y nada tuyo adentro.
    /// En un archivo viejo que no lo tiene vale false, así no cambia lo que ya construía.
    #[serde(default)]
    pub public: bool,
    /// Vacía = root bloqueado (se administra con sudo).
    pub root_password: String,
    /// Inicio automático: el usuario normal (o root si no hay) entra solo, en tty1 o en el escritorio.
    pub autologin: bool,
    pub user: String,
    pub user_password: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Image {
    /// ninguno | consola | grafico
    pub installer: String,
    /// zstd | xz | gzip
    pub compression: String,
    pub strip_docs: bool,
}

impl Default for Distro {
    fn default() -> Self {
        Distro { name: "midistro".into(), version: "0.1".into(), hostname: "midistro".into() }
    }
}

impl Default for Base {
    fn default() -> Self {
        Base {
            release: "trixie".into(),
            arch: "amd64".into(),
            mirror: "http://deb.debian.org/debian".into(),
            components: vec!["main".into(), "non-free-firmware".into()],
        }
    }
}

impl Default for Packages {
    fn default() -> Self {
        Packages { profile: "minima".into(), desktop: "none".into(), groups: Vec::new(), extra: Vec::new() }
    }
}

impl Default for Locale {
    fn default() -> Self {
        Locale { lang: "C.UTF-8".into(), timezone: "Etc/UTC".into(), keyboard: "us".into() }
    }
}

impl Default for Users {
    fn default() -> Self {
        Users { public: true, root_password: String::new(), autologin: true, user: "live".into(), user_password: String::new() }
    }
}

impl Default for Image {
    fn default() -> Self {
        Image { installer: "consola".into(), compression: "zstd".into(), strip_docs: true }
    }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            distro: Distro::default(),
            branding: Branding::default(),
            base: Base::default(),
            packages: Packages::default(),
            locale: Locale::default(),
            users: Users::default(),
            image: Image::default(),
        }
    }
}

/// Sección de la configuración: la usa la validación para decir dónde está el problema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Identity,
    Branding,
    Base,
    Profile,
    Desktop,
    Packages,
    Locale,
    Users,
    Image,
}

#[derive(Debug, Clone)]
pub struct Issue {
    pub section: Section,
    pub msg: String,
}

/// Grupo de paquetes con su origen, para mostrar de dónde sale cada cosa.
pub struct PackageSet {
    pub label: &'static str,
    pub packages: Vec<String>,
}

impl Config {
    pub fn has_desktop(&self) -> bool {
        self.packages.desktop != "none"
    }

    pub fn is_custom(&self) -> bool {
        self.packages.profile == "personalizada"
    }

    /// Usuario normal de la ISO, si hay (en modo para compartir es el de la sesión live).
    pub fn live_user(&self) -> Option<&str> {
        let u = self.users.user.trim();
        if u.is_empty() { None } else { Some(u) }
    }

    /// La ISO no lleva ninguna contraseña: se puede compartir tranquila.
    pub fn passwordless(&self) -> bool {
        self.users.public || (self.users.root_password.is_empty() && self.live_user().is_none())
    }

    pub fn has_installer(&self) -> bool {
        self.image.installer != "ninguno"
    }

    pub fn graphical_installer(&self) -> bool {
        self.image.installer == "grafico"
    }

    /// Comando del instalador de consola dentro de la ISO: lexideb-install.
    pub fn install_command(&self) -> String {
        format!("{}-install", self.os_id())
    }

    /// Paquetes según su origen (núcleo, perfil, escritorio, región, extras).
    pub fn package_sets(&self) -> Vec<PackageSet> {
        let own = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut sets = vec![PackageSet { label: "Núcleo", packages: catalog::core_packages(&self.base.arch) }];

        let profile_pkgs: Vec<String> = if self.is_custom() {
            catalog::GROUPS
                .iter()
                .filter(|g| self.packages.groups.iter().any(|id| id == g.id))
                .flat_map(|g| own(g.packages))
                .collect()
        } else {
            catalog::profile(&self.packages.profile).map(|p| own(p.packages)).unwrap_or_default()
        };
        sets.push(PackageSet { label: "Perfil", packages: profile_pkgs });

        let desktop = catalog::desktop(&self.packages.desktop).map(|d| own(d.packages)).unwrap_or_default();
        sets.push(PackageSet { label: "Escritorio", packages: desktop });

        let mut system = Vec::new();
        if self.live_user().is_some() {
            system.push("sudo".to_string());
        }
        if !matches!(self.locale.lang.as_str(), "C.UTF-8" | "C" | "POSIX") {
            system.push("locales".into());
        }
        if self.locale.timezone != "Etc/UTC" {
            system.push("tzdata".into());
        }
        if self.locale.keyboard != "us" {
            system.push("keyboard-configuration".into());
            system.push("console-setup".into());
        }
        // lo que ya aportan el perfil o el escritorio no se repite
        system.retain(|p| !sets.iter().any(|s| s.packages.contains(p)));
        sets.push(PackageSet { label: "Sistema", packages: system });

        let mut installer: Vec<String> = Vec::new();
        if self.has_installer() {
            installer.extend(own(catalog::INSTALLER_PACKAGES));
        }
        if self.graphical_installer() {
            installer.extend(own(catalog::INSTALLER_GRAPHICAL_PACKAGES));
        }
        installer.retain(|p| !sets.iter().any(|s| s.packages.contains(p)));
        sets.push(PackageSet { label: "Instalador", packages: installer });
        sets.push(PackageSet { label: "Extras", packages: self.packages.extra.clone() });

        // NetworkManager trae su propio DHCP; en sid dhcpcd además declara conflicto con él
        if sets.iter().any(|s| s.packages.iter().any(|p| p == "network-manager")) {
            for s in &mut sets {
                s.packages.retain(|p| p != "dhcpcd");
            }
        }
        sets
    }

    /// Lista final de paquetes a instalar, sin repetidos y en orden.
    pub fn all_packages(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for p in self.package_sets().into_iter().flat_map(|s| s.packages) {
            if !out.contains(&p) {
                out.push(p);
            }
        }
        out
    }

    pub fn iso_name(&self) -> String {
        format!("{}-{}-{}.iso", self.distro.name, self.distro.version, self.base.arch)
    }

    /// Etiqueta de volumen de la ISO: mayúsculas, sin guiones ni puntos, hasta 32 caracteres.
    pub fn volume_id(&self) -> String {
        format!("{}_{}", self.distro.name, self.distro.version)
            .chars()
            .map(|c| match c {
                '-' | '.' => '_',
                c => c.to_ascii_uppercase(),
            })
            .take(32)
            .collect()
    }

    /// Nombre para mostrar: el visible si hay, si no el identificador.
    pub fn display_name(&self) -> &str {
        let p = self.branding.pretty_name.trim();
        if p.is_empty() { &self.distro.name } else { p }
    }

    /// Lo que ve la gente: GRUB, /etc/issue, PRETTY_NAME. Solo la marca, nada de Debian.
    pub fn display_title(&self) -> String {
        format!("{} {}", self.display_name(), self.distro.version)
    }

    /// Resumen técnico para la TUI y el registro (acá sí importa de qué Debian parte).
    pub fn tech_summary(&self) -> String {
        format!(
            "{} · base Debian {} {} · {}/{}",
            self.display_title(),
            self.base.release,
            self.base.arch,
            self.packages.profile,
            self.packages.desktop
        )
    }

    /// ID de os-release: minúsculas, [a-z0-9._-].
    pub fn os_id(&self) -> String {
        self.distro.name.to_ascii_lowercase()
    }

    /// /usr/lib/os-release. ID_LIKE=debian y VERSION_CODENAME mantienen andando a los scripts
    /// que deciden qué hacer según la distro (instaladores de terceros, etc.).
    pub fn os_release(&self) -> String {
        let b = &self.branding;
        let mut s = format!(
            "PRETTY_NAME=\"{title}\"\nNAME=\"{name}\"\nVERSION_ID=\"{v}\"\nVERSION=\"{v}\"\n\
             VERSION_CODENAME={codename}\nID={id}\nID_LIKE=debian\n",
            title = self.display_title(),
            name = self.display_name(),
            v = self.distro.version,
            codename = self.base.release,
            id = self.os_id(),
        );
        if !b.color.is_empty() {
            s.push_str(&format!("ANSI_COLOR=\"{}\"\n", b.color));
        }
        if !b.url.is_empty() {
            s.push_str(&format!("HOME_URL=\"{}\"\n", b.url));
        }
        s
    }

    /// /etc/motd: el nombre y el mensaje elegido.
    pub fn motd(&self) -> String {
        let msg = self.branding.motd.trim();
        if msg.is_empty() {
            return String::new();
        }
        format!("\n  {}\n  {}\n\n", self.display_title(), msg)
    }

    /// Lo que identifica a la base de debootstrap: si cambia, hay que rehacerla.
    pub fn base_stamp(&self) -> String {
        format!("{} {} {}", self.base.release, self.base.arch, self.base.mirror)
    }

    pub fn validate(&self) -> Vec<Issue> {
        let mut v = Vec::new();
        let mut bad = |section, msg: String| v.push(Issue { section, msg });
        let d = &self.distro;

        if !is_slug(&d.name, 32) {
            bad(Section::Identity, "Nombre: usá letras, números, '.', '_' o '-' (hasta 32, sin espacios).".into());
        }
        if !is_slug(&d.version, 16) {
            bad(Section::Identity, "Versión: usá letras, números, '.', '_' o '-' (hasta 16).".into());
        }
        if !is_hostname(&d.hostname) {
            bad(Section::Identity, "Hostname: letras, números y '-' (hasta 63, sin '-' en las puntas).".into());
        }

        let br = &self.branding;
        let quote_safe = |s: &str| !s.chars().any(|c| c.is_control() || "\"\\$`".contains(c));
        if br.pretty_name.chars().count() > 40 || !quote_safe(&br.pretty_name) {
            bad(Section::Branding, "Nombre visible: hasta 40 caracteres, sin comillas, '\\', '$' ni '`'.".into());
        }
        if !br.color.is_empty() && !br.color.chars().all(|c| c.is_ascii_digit() || c == ';') {
            bad(Section::Branding, "Color: código ANSI como 1;34.".into());
        }
        if !br.url.is_empty() && (!(br.url.starts_with("http://") || br.url.starts_with("https://")) || br.url.contains(char::is_whitespace) || !quote_safe(&br.url)) {
            bad(Section::Branding, "Sitio web: una URL http:// o https:// sin espacios.".into());
        }
        if br.motd.chars().count() > 160 || br.motd.chars().any(char::is_control) {
            bad(Section::Branding, "Mensaje de bienvenida: una línea de hasta 160 caracteres.".into());
        }

        let b = &self.base;
        if b.release.is_empty() || !b.release.chars().all(|c| c.is_ascii_lowercase()) {
            bad(Section::Base, "Release: tiene que ser un nombre en minúsculas (trixie, forky, sid…).".into());
        }
        if !(b.mirror.starts_with("http://") || b.mirror.starts_with("https://")) || b.mirror.contains(char::is_whitespace) {
            bad(Section::Base, "Mirror: tiene que ser una URL http:// o https:// sin espacios.".into());
        }
        if !b.components.iter().any(|c| c == "main") {
            bad(Section::Base, "Componentes: 'main' es obligatorio.".into());
        }
        if b.arch != "amd64" {
            bad(Section::Base, format!("Arquitectura '{}': por ahora solo se soporta amd64.", b.arch));
        }

        if catalog::profile(&self.packages.profile).is_none() {
            bad(Section::Profile, format!("Perfil desconocido: '{}'.", self.packages.profile));
        }
        if catalog::desktop(&self.packages.desktop).is_none() {
            bad(Section::Desktop, format!("Escritorio desconocido: '{}'.", self.packages.desktop));
        }
        let wrong: Vec<&str> = self.packages.extra.iter().filter(|p| !is_package_name(p)).map(String::as_str).collect();
        if !wrong.is_empty() {
            bad(Section::Packages, format!("Nombres de paquete inválidos: {}.", wrong.join(", ")));
        }

        let l = &self.locale;
        if !(l.lang == "C.UTF-8" || l.lang.ends_with(".UTF-8")) || l.lang.contains(char::is_whitespace) {
            bad(Section::Locale, "Idioma: tiene que ser un locale UTF-8 (ej: es_AR.UTF-8).".into());
        }
        if l.timezone.is_empty()
            || l.timezone.contains("..")
            || !l.timezone.chars().all(|c| c.is_ascii_alphanumeric() || "/_+-".contains(c))
        {
            bad(Section::Locale, "Zona horaria inválida (ej: America/Argentina/Buenos_Aires).".into());
        }
        if l.keyboard.is_empty() || !l.keyboard.chars().all(|c| c.is_ascii_lowercase()) {
            bad(Section::Locale, "Teclado: código de distribución en minúsculas (ej: latam, es, us).".into());
        }

        let u = &self.users;
        let check_name = |bad: &mut dyn FnMut(Section, String), name: &str| {
            if !is_username(name) {
                bad(Section::Users, "Usuario: minúsculas, números, '_' o '-', empezando con letra (hasta 32).".into());
            }
            if name == "root" {
                bad(Section::Users, "El usuario normal no puede llamarse root.".into());
            }
        };
        if u.public {
            // las contraseñas no se usan: la sesión live no tiene y root queda bloqueado
            match self.live_user() {
                None => bad(Section::Users, "Para compartir hace falta un usuario para la sesión live (ej: live).".into()),
                Some(name) => check_name(&mut bad, name),
            }
        } else {
            if !is_chpasswd_safe(&u.root_password) {
                bad(Section::Users, "La contraseña de root no puede tener ':' ni saltos de línea.".into());
            }
            match self.live_user() {
                None if self.has_desktop() => {
                    bad(Section::Users, "Con escritorio hace falta un usuario normal para iniciar sesión.".into());
                }
                None if u.root_password.is_empty() && !u.autologin => {
                    bad(Section::Users, "Sin contraseña de root ni usuario nadie puede entrar: creá un usuario o activá el inicio automático.".into());
                }
                None => {}
                Some(name) => {
                    check_name(&mut bad, name);
                    if u.user_password.is_empty() {
                        bad(Section::Users, "El usuario normal necesita contraseña (o activá \"Para compartir\").".into());
                    } else if !is_chpasswd_safe(&u.user_password) {
                        bad(Section::Users, "La contraseña del usuario no puede tener ':' ni saltos de línea.".into());
                    }
                }
            }
        }

        if !catalog::INSTALLERS.iter().any(|(i, _)| *i == self.image.installer) {
            bad(Section::Image, "Instalador: ninguno, consola o grafico.".into());
        } else if self.graphical_installer() && !self.has_desktop() {
            bad(Section::Image, "El instalador gráfico necesita un escritorio: elegí uno o usá el de consola.".into());
        }
        if !catalog::COMPRESSIONS.iter().any(|(c, _)| *c == self.image.compression) {
            bad(Section::Image, "Compresión: zstd, xz o gzip.".into());
        }
        v
    }
}

fn is_slug(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && !s.starts_with(['-', '.'])
        && s.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

fn is_hostname(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 63
        && !s.starts_with('-')
        && !s.ends_with('-')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn is_username(s: &str) -> bool {
    s.len() <= 32
        && s.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
        && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_-".contains(c))
}

/// Nombre de paquete Debian (policy §5.6.1).
pub fn is_package_name(s: &str) -> bool {
    s.len() >= 2
        && s.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "+-.".contains(c))
}

fn is_chpasswd_safe(s: &str) -> bool {
    !s.contains([':', '\n', '\r'])
}

// ───────────────────────────────────────────────────────────── proyecto

/// Rutas del proyecto. Todo lo generado vive en build/.
#[derive(Debug, Clone)]
pub struct Project {
    pub root: PathBuf,
    pub config: PathBuf,
    pub overlay: PathBuf,
    /// Scripts que corren dentro del chroot en cada build.
    pub hooks: PathBuf,
    pub build: PathBuf,
    /// Resultado de debootstrap, intacto (caché).
    pub base: PathBuf,
    pub base_stamp: PathBuf,
    /// Copia de trabajo: se rehace desde `base` en cada build.
    pub rootfs: PathBuf,
    pub staging: PathBuf,
    pub apt_cache: PathBuf,
    pub log: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    File,
    Default,
}

impl Project {
    pub fn new(root: &Path) -> Result<Self> {
        let root = root.canonicalize().with_context(|| format!("no existe el directorio {}", root.display()))?;
        let build = root.join("build");
        Ok(Project {
            config: root.join("config/lexibuilder.toml"),
            overlay: root.join("overlay"),
            hooks: root.join("hooks"),
            base: build.join("base"),
            base_stamp: build.join("base.stamp"),
            rootfs: build.join("rootfs"),
            staging: build.join("staging"),
            apt_cache: build.join("cache/apt"),
            log: build.join("lexibuilder.log"),
            build,
            root,
        })
    }

    /// hooks/*.sh en orden alfabético (10-algo.sh, 20-otro.sh…).
    pub fn hook_files(&self) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = fs::read_dir(&self.hooks)
            .map(|rd| {
                rd.flatten()
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                    .map(|e| e.path())
                    .filter(|p| {
                        let n = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        !n.starts_with('.') && n.ends_with(".sh")
                    })
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    }

    /// Hay un rootfs ya configurado (con kernel) para retocar o empaquetar.
    pub fn rootfs_ready(&self) -> bool {
        fs::read_dir(self.rootfs.join("boot"))
            .map(|rd| rd.flatten().any(|e| e.file_name().to_string_lossy().starts_with("vmlinuz-")))
            .unwrap_or(false)
    }

    pub fn iso_path(&self, cfg: &Config) -> PathBuf {
        self.build.join(cfg.iso_name())
    }

    pub fn load(&self) -> Result<(Config, Origin)> {
        if self.config.exists() {
            let text = fs::read_to_string(&self.config).with_context(|| format!("no se pudo leer {}", self.config.display()))?;
            let cfg = toml::from_str(&text).with_context(|| format!("{} tiene errores", self.config.display()))?;
            return Ok((cfg, Origin::File));
        }
        Ok((Config::default(), Origin::Default))
    }

    /// Guarda con permisos 0600: el archivo tiene contraseñas.
    pub fn save(&self, cfg: &Config) -> Result<()> {
        if let Some(dir) = self.config.parent() {
            fs::create_dir_all(dir)?;
        }
        let body = toml::to_string_pretty(cfg)?;
        let text = format!(
            "# Configuración de lexibuilder. Se puede editar a mano o desde la TUI (lexibuilder).\n\
             # Tiene contraseñas en texto plano: no la subas a un repositorio público.\n\n{body}"
        );
        let tmp = self.config.with_extension("toml.tmp");
        {
            let mut f = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
            f.write_all(text.as_bytes())?;
        }
        fs::rename(&tmp, &self.config).with_context(|| format!("no se pudo guardar {}", self.config.display()))?;
        crate::host::give_to_invoker(&self.config);
        Ok(())
    }

    /// Empezar de cero: aparta el diseño actual agregándole .bak. Devuelve dónde quedó la copia.
    pub fn reset(&self) -> Result<Vec<PathBuf>> {
        let mut moved = Vec::new();
        if self.config.exists() {
            let dest = backup_path(&self.config);
            fs::rename(&self.config, &dest).with_context(|| format!("no se pudo apartar {}", self.config.display()))?;
            moved.push(dest);
        }
        Ok(moved)
    }

    /// Adónde iría la copia de cada archivo si se empieza de cero (para avisar antes).
    pub fn reset_plan(&self) -> Vec<(PathBuf, PathBuf)> {
        if self.config.exists() { vec![(self.config.clone(), backup_path(&self.config))] } else { Vec::new() }
    }

    /// Cantidad de archivos en overlay/ (para mostrarlo en el resumen).
    pub fn overlay_files(&self) -> usize {
        fn count(p: &Path) -> usize {
            fs::read_dir(p)
                .map(|rd| {
                    rd.flatten()
                        .map(|e| match e.file_type() {
                            Ok(t) if t.is_dir() => count(&e.path()),
                            _ => 1,
                        })
                        .sum()
                })
                .unwrap_or(0)
        }
        count(&self.overlay)
    }
}

/// archivo.bak, o archivo.bak.1, .bak.2… si ya hay copias (nunca se pisa una).
fn backup_path(p: &Path) -> PathBuf {
    let base = format!("{}.bak", p.display());
    let mut dest = PathBuf::from(&base);
    let mut n = 1;
    while dest.exists() {
        dest = PathBuf::from(format!("{base}.{n}"));
        n += 1;
    }
    dest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_manager_reemplaza_a_dhcpcd() {
        let mut c = Config::default();
        assert!(c.all_packages().contains(&"dhcpcd".to_string()));
        c.packages.profile = "full".into();
        let pkgs = c.all_packages();
        assert!(pkgs.contains(&"network-manager".to_string()));
        assert!(!pkgs.contains(&"dhcpcd".to_string()));
    }

    #[test]
    fn validaciones() {
        let mut c = Config::default();
        assert!(c.validate().is_empty(), "{:?}", c.validate());
        assert!(c.passwordless());
        c.packages.desktop = "xfce".into();
        assert!(c.validate().is_empty(), "{:?}", c.validate());
        // modo personal: el usuario necesita contraseña
        c.users.public = false;
        assert!(c.validate().iter().any(|i| i.section == Section::Users));
        c.users.user_password = "a:b".into();
        assert!(c.validate().iter().any(|i| i.msg.contains("':'")));
        c.users.user_password = "live".into();
        assert!(!c.passwordless());
        c.packages.extra = vec!["ok-pkg".into(), "Mal paquete".into()];
        assert_eq!(c.validate().len(), 1);
    }

    #[test]
    fn root_sin_contrasena_y_sin_usuario() {
        let mut c = Config::default();
        c.users.public = false;
        c.users.user.clear();
        c.users.autologin = true;
        assert!(c.validate().is_empty(), "{:?}", c.validate());
        c.users.autologin = false;
        assert!(c.validate().iter().any(|i| i.msg.contains("nadie puede entrar")));
    }

    #[test]
    fn instalador() {
        let mut c = Config::default();
        assert_eq!(c.install_command(), "midistro-install");
        assert!(c.all_packages().contains(&"grub-efi-amd64-bin".to_string()));
        assert!(!c.all_packages().contains(&"calamares".to_string()));
        c.image.installer = "grafico".into();
        assert!(c.validate().iter().any(|i| i.section == Section::Image));
        c.packages.desktop = "xfce".into();
        assert!(c.validate().is_empty(), "{:?}", c.validate());
        assert!(c.all_packages().contains(&"calamares".to_string()));
        c.image.installer = "ninguno".into();
        assert!(!c.all_packages().contains(&"squashfs-tools".to_string()));
    }

    #[test]
    fn archivo_viejo_no_pasa_a_modo_para_compartir() {
        let c: Config = toml::from_str("[users]\nroot_password = \"x\"\nuser = \"\"\n").unwrap();
        assert!(!c.users.public);
        assert!(Config::default().users.public);
    }

    #[test]
    fn marca_sin_debian() {
        let mut c = Config::default();
        c.distro.name = "lexideb".into();
        c.distro.version = "1".into();
        c.branding.pretty_name = "LexiDeb".into();
        c.branding.url = "https://lexiworks.dev".into();
        assert_eq!(c.display_title(), "LexiDeb 1");
        assert_eq!(c.iso_name(), "lexideb-1-amd64.iso");
        let os = c.os_release();
        assert!(os.contains("PRETTY_NAME=\"LexiDeb 1\"\n"));
        assert!(os.contains("ID=lexideb\nID_LIKE=debian\n"));
        assert!(os.contains("HOME_URL=\"https://lexiworks.dev\"\n"));
        assert!(!os.to_lowercase().contains("debian 13"));
        assert!(c.validate().is_empty());
        c.branding.pretty_name = "Mal \"nombre\"".into();
        assert!(c.validate().iter().any(|i| i.section == Section::Branding));
        // sin nombre visible se usa el identificador
        c.branding.pretty_name.clear();
        assert_eq!(c.display_title(), "lexideb 1");
        assert_eq!(c.motd(), "");
        c.branding.motd = "Hola!".into();
        assert!(c.motd().contains("lexideb 1\n  Hola!"));
    }

    #[test]
    fn empezar_de_cero_aparta_sin_pisar() {
        let dir = std::env::temp_dir().join(format!("lexibuilder-reset-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("config")).unwrap();
        let p = Project::new(&dir).unwrap();
        fs::write(&p.config, "[distro]\nname = \"a\"\n").unwrap();
        fs::write(dir.join("config/lexibuilder.toml.bak"), "copia anterior").unwrap();
        assert_eq!(p.reset_plan().len(), 1);
        let moved = p.reset().unwrap();
        assert_eq!(moved, vec![dir.join("config/lexibuilder.toml.bak.1")]);
        assert_eq!(fs::read_to_string(dir.join("config/lexibuilder.toml.bak")).unwrap(), "copia anterior");
        // el diseño no vuelve: arranca una distro nueva
        assert_eq!(p.load().unwrap().1, Origin::Default);
        assert!(p.reset().unwrap().is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn volumen_iso() {
        let mut c = Config::default();
        c.distro.name = "lexi-deb".into();
        c.distro.version = "1.0".into();
        assert_eq!(c.volume_id(), "LEXI_DEB_1_0");
    }

    #[test]
    fn toml_ida_y_vuelta() {
        let c = Config::default();
        let t = toml::to_string_pretty(&c).unwrap();
        assert_eq!(toml::from_str::<Config>(&t).unwrap(), c);
        // un archivo parcial completa con valores por defecto
        let p: Config = toml::from_str("[distro]\nname = \"x\"\n").unwrap();
        assert_eq!(p.distro.name, "x");
        assert_eq!(p.base.release, "trixie");
    }
}
