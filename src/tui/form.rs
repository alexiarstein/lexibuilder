//! Pasos del asistente y sus campos. Los valores viven en `Config`: cada campo sabe
//! leerse, escribirse y describirse.

use crate::catalog;
use crate::config::{Config, Section};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Identity,
    Branding,
    Base,
    Profile,
    Desktop,
    Packages,
    Locale,
    Users,
    Image,
    Summary,
}

impl Step {
    pub const ALL: [Step; 10] =
        [Step::Identity, Step::Branding, Step::Base, Step::Profile, Step::Desktop, Step::Packages, Step::Locale, Step::Users, Step::Image, Step::Summary];

    pub fn title(self) -> &'static str {
        match self {
            Step::Identity => "Identidad",
            Step::Branding => "Marca",
            Step::Base => "Base Debian",
            Step::Profile => "Perfil",
            Step::Desktop => "Escritorio",
            Step::Packages => "Paquetes",
            Step::Locale => "Idioma y región",
            Step::Users => "Usuarios",
            Step::Image => "Imagen",
            Step::Summary => "Resumen",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Step::Identity => "Cómo se llama tu distro por dentro.",
            Step::Branding => "Cómo se presenta: GRUB, arranque, login y bienvenida.",
            Step::Base => "De qué Debian parte y de dónde baja los paquetes.",
            Step::Profile => "El punto de partida de paquetes.",
            Step::Desktop => "Opcional: un entorno gráfico.",
            Step::Packages => "Ajustá exactamente qué se instala.",
            Step::Locale => "Idioma del sistema, hora y distribución del teclado.",
            Step::Users => "Quién entra a la sesión live y qué viaja en la ISO.",
            Step::Image => "Instalador y compresión de la ISO.",
            Step::Summary => "Revisá todo y construí.",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Step::Identity => "✎",
            Step::Branding => "✧",
            Step::Base => "◎",
            Step::Profile => "◆",
            Step::Desktop => "▣",
            Step::Packages => "▤",
            Step::Locale => "◍",
            Step::Users => "☺",
            Step::Image => "◈",
            Step::Summary => "✓",
        }
    }

    pub fn section(self) -> Option<Section> {
        Some(match self {
            Step::Identity => Section::Identity,
            Step::Branding => Section::Branding,
            Step::Base => Section::Base,
            Step::Profile => Section::Profile,
            Step::Desktop => Section::Desktop,
            Step::Packages => Section::Packages,
            Step::Locale => Section::Locale,
            Step::Users => Section::Users,
            Step::Image => Section::Image,
            Step::Summary => return None,
        })
    }

    pub fn fields(self, cfg: &Config) -> Vec<Field> {
        match self {
            Step::Identity => vec![Field::Name, Field::Version, Field::Hostname],
            Step::Branding => vec![Field::PrettyName, Field::Color, Field::Url, Field::Motd],
            Step::Base => {
                let mut v = vec![Field::Release, Field::Mirror];
                v.extend((0..catalog::COMPONENTS.len()).map(Field::Component));
                v
            }
            Step::Profile => (0..catalog::PROFILES.len()).map(Field::Profile).collect(),
            Step::Desktop => (0..catalog::DESKTOPS.len()).map(Field::Desktop).collect(),
            Step::Packages => {
                let mut v: Vec<Field> = if cfg.is_custom() { (0..catalog::GROUPS.len()).map(Field::Group).collect() } else { vec![] };
                v.push(Field::Extra);
                v
            }
            Step::Locale => vec![Field::Lang, Field::Timezone, Field::Keyboard],
            Step::Users if cfg.users.public => vec![Field::Public, Field::User, Field::Autologin],
            Step::Users => vec![Field::Public, Field::User, Field::UserPassword, Field::RootPassword, Field::Autologin],
            Step::Image => vec![Field::Installer, Field::Compression, Field::StripDocs],
            Step::Summary => vec![Field::PauseShell, Field::ForceBootstrap],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Name,
    Version,
    Hostname,
    PrettyName,
    Color,
    Url,
    Motd,
    Release,
    Mirror,
    Component(usize),
    Profile(usize),
    Desktop(usize),
    Group(usize),
    Extra,
    Lang,
    Timezone,
    Keyboard,
    Public,
    RootPassword,
    Autologin,
    User,
    UserPassword,
    Installer,
    Compression,
    StripDocs,
    /// No son de la config: opciones del build.
    ForceBootstrap,
    PauseShell,
}

/// Opciones del próximo build (no se guardan en la config).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunOpts {
    pub force_bootstrap: bool,
    pub pause_shell: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Secret,
    Choice,
    Toggle,
    Radio,
    Check,
}

impl Field {
    pub fn kind(self) -> Kind {
        match self {
            Field::Name | Field::Version | Field::Hostname | Field::Mirror | Field::Extra | Field::User => Kind::Text,
            Field::PrettyName | Field::Url | Field::Motd => Kind::Text,
            Field::Color => Kind::Choice,
            Field::RootPassword | Field::UserPassword => Kind::Secret,
            Field::Release | Field::Lang | Field::Timezone | Field::Keyboard | Field::Compression | Field::Installer => Kind::Choice,
            Field::Public | Field::Autologin | Field::StripDocs | Field::ForceBootstrap | Field::PauseShell | Field::Component(_) => Kind::Toggle,
            Field::Profile(_) | Field::Desktop(_) => Kind::Radio,
            Field::Group(_) => Kind::Check,
        }
    }

    pub fn is_text(self) -> bool {
        matches!(self.kind(), Kind::Text | Kind::Secret)
    }

    pub fn label(self, cfg: &Config) -> String {
        match self {
            Field::Name => "Nombre (ID)".into(),
            Field::PrettyName => "Nombre visible".into(),
            Field::Color => "Color".into(),
            Field::Url => "Sitio web".into(),
            Field::Motd => "Bienvenida".into(),
            Field::Version => "Versión".into(),
            Field::Hostname => "Hostname".into(),
            Field::Release => "Release".into(),
            Field::Mirror => "Mirror".into(),
            Field::Component(i) => catalog::COMPONENTS[i].0.into(),
            Field::Profile(i) => catalog::PROFILES[i].name.into(),
            Field::Desktop(i) => catalog::DESKTOPS[i].name.into(),
            Field::Group(i) => catalog::GROUPS[i].packages.join(" "),
            Field::Extra => "Paquetes extra".into(),
            Field::Lang => "Idioma".into(),
            Field::Timezone => "Zona horaria".into(),
            Field::Keyboard => "Teclado".into(),
            Field::Public => "Para compartir".into(),
            Field::RootPassword => "Contraseña de root".into(),
            Field::Autologin => "Inicio automático".into(),
            Field::User if cfg.users.public => "Usuario live".into(),
            Field::User => "Usuario".into(),
            Field::UserPassword => "Contraseña del usuario".into(),
            Field::Installer => "Instalador".into(),
            Field::Compression => "Compresión".into(),
            Field::StripDocs => "Omitir documentación".into(),
            Field::ForceBootstrap => "Rehacer el sistema base".into(),
            Field::PauseShell => "Pausar para retocar a mano".into(),
        }
    }

    pub fn help(self, cfg: &Config) -> String {
        match self {
            Field::Name => "Identificador corto: nombre del archivo ISO, etiqueta del volumen e ID de os-release.".into(),
            Field::PrettyName => "Como lo ve la gente: GRUB, \"Welcome to …\" al bootear, login y escritorios. Vacío = el ID.".into(),
            Field::Color => "Color del nombre de la distro en los mensajes de arranque (ANSI_COLOR).".into(),
            Field::Url => "Opcional: HOME_URL en os-release (lo muestran algunos escritorios).".into(),
            Field::Motd => "Lo que se ve después de iniciar sesión (/etc/motd). Vacío = nada. overlay/etc/motd tiene prioridad.".into(),
            Field::Version => "Cualquier cosa corta: 1, 0.1, 2026.12…".into(),
            Field::Hostname => "El nombre de la máquina cuando arranca la distro.".into(),
            Field::Release => "stable es lo recomendado. testing y unstable traen software más nuevo.".into(),
            Field::Mirror => "Servidor de paquetes. deb.debian.org elige el más cercano solo.".into(),
            Field::Component(i) => catalog::COMPONENTS[i].1.into(),
            Field::Profile(i) => catalog::PROFILES[i].desc.into(),
            Field::Desktop(i) => catalog::DESKTOPS[i].desc.into(),
            Field::Group(i) => catalog::GROUPS[i].desc.into(),
            Field::Extra => "Separados por espacio, ej: neofetch git mc. Se suman a todo lo demás.".into(),
            Field::Lang => "Idioma de los mensajes del sistema (locale).".into(),
            Field::Timezone => "Hora local de la distro.".into(),
            Field::Keyboard => "Distribución del teclado en consola y en el escritorio.".into(),
            Field::Public => "Sin contraseñas ni datos tuyos adentro: la sesión live entra sin contraseña y root queda bloqueado. Ideal para distribuirla.".into(),
            Field::RootPassword => "Vacía = root bloqueado (se administra con sudo). Se guarda en texto plano en config/lexibuilder.toml (permisos 600).".into(),
            Field::Autologin => {
                let who = cfg.live_user().unwrap_or("root");
                match catalog::desktop(&cfg.packages.desktop).filter(|d| !d.dm.is_empty()) {
                    Some(d) => format!("Al arrancar, {who} entra solo al escritorio (sin pasar por {}).", d.dm),
                    None => format!("Al arrancar, {who} entra solo en la primera consola (tty1)."),
                }
            }
            Field::User if cfg.users.public => "El usuario de la sesión live: sin contraseña y con sudo. Al instalar, se reemplaza por el de quien instala.".into(),
            Field::User => {
                if cfg.has_desktop() {
                    "Con escritorio hace falta: es quien inicia sesión. Va al grupo sudo.".into()
                } else {
                    "Opcional (vacío = solo root). Va al grupo sudo.".into()
                }
            }
            Field::UserPassword => "Contraseña para el usuario normal.".into(),
            Field::Installer => match cfg.image.installer.as_str() {
                "grafico" => format!("Ícono \"Instalar {}\" en el escritorio (Calamares) y, en la terminal, sudo {}.", cfg.display_name(), cfg.install_command()),
                "consola" => format!("En la sesión live: sudo {}. Pregunta disco, usuario y contraseña, y deja GRUB para UEFI y BIOS.", cfg.install_command()),
                _ => "La ISO solo arranca en vivo: no se puede instalar en un disco.".into(),
            },
            Field::Compression => catalog::COMPRESSIONS
                .iter()
                .find(|(c, _)| *c == cfg.image.compression)
                .map(|(_, d)| d.to_string())
                .unwrap_or_default(),
            Field::StripDocs => "Saca /usr/share/doc, man e info: la ISO queda bastante más chica.".into(),
            Field::ForceBootstrap => "Vuelve a correr debootstrap aunque la base esté en caché.".into(),
            Field::PauseShell => "Después de configurar, te deja en una shell dentro del chroot; al salir (exit) sigue con la ISO.".into(),
        }
    }

    /// Valor como texto (campos de texto y opciones).
    pub fn text(self, cfg: &Config) -> String {
        match self {
            Field::Name => cfg.distro.name.clone(),
            Field::Version => cfg.distro.version.clone(),
            Field::Hostname => cfg.distro.hostname.clone(),
            Field::PrettyName => cfg.branding.pretty_name.clone(),
            Field::Color => cfg.branding.color.clone(),
            Field::Url => cfg.branding.url.clone(),
            Field::Motd => cfg.branding.motd.clone(),
            Field::Release => cfg.base.release.clone(),
            Field::Mirror => cfg.base.mirror.clone(),
            Field::Extra => cfg.packages.extra.join(" "),
            Field::Lang => cfg.locale.lang.clone(),
            Field::Timezone => cfg.locale.timezone.clone(),
            Field::Keyboard => cfg.locale.keyboard.clone(),
            Field::RootPassword => cfg.users.root_password.clone(),
            Field::User => cfg.users.user.clone(),
            Field::UserPassword => cfg.users.user_password.clone(),
            Field::Compression => cfg.image.compression.clone(),
            Field::Installer => cfg.image.installer.clone(),
            _ => String::new(),
        }
    }

    pub fn set_text(self, cfg: &mut Config, v: &str) {
        let v = v.to_string();
        match self {
            Field::Name => cfg.distro.name = v,
            Field::Version => cfg.distro.version = v,
            Field::Hostname => cfg.distro.hostname = v,
            Field::PrettyName => cfg.branding.pretty_name = v,
            Field::Color => cfg.branding.color = v,
            Field::Url => cfg.branding.url = v.trim().to_string(),
            Field::Motd => cfg.branding.motd = v,
            Field::Release => cfg.base.release = v,
            Field::Mirror => cfg.base.mirror = v.trim().to_string(),
            Field::Extra => cfg.packages.extra = v.split_whitespace().map(String::from).collect(),
            Field::Lang => cfg.locale.lang = v,
            Field::Timezone => cfg.locale.timezone = v,
            Field::Keyboard => cfg.locale.keyboard = v,
            Field::RootPassword => cfg.users.root_password = v,
            Field::User => cfg.users.user = v.trim().to_string(),
            Field::UserPassword => cfg.users.user_password = v,
            Field::Compression => cfg.image.compression = v,
            Field::Installer => cfg.image.installer = v,
            _ => {}
        }
    }

    /// Opciones (valor, descripción) de un campo de tipo Choice. Si el valor actual no está
    /// en la lista (editado a mano en el TOML) se agrega para no perderlo.
    pub fn options(self, cfg: &Config) -> Vec<(String, String)> {
        let list: Vec<(String, String)> = match self {
            Field::Release => catalog::RELEASES.iter().map(|r| (r.id.to_string(), r.label.to_string())).collect(),
            Field::Lang => pairs(catalog::LOCALES),
            Field::Timezone => pairs(catalog::TIMEZONES),
            Field::Keyboard => pairs(catalog::KEYBOARDS),
            Field::Compression => pairs(catalog::COMPRESSIONS),
            Field::Color => pairs(catalog::COLORS),
            // sin escritorio no hay instalador gráfico
            Field::Installer => pairs(catalog::INSTALLERS).into_iter().filter(|(v, _)| v != "grafico" || cfg.has_desktop()).collect(),
            _ => return Vec::new(),
        };
        let cur = self.text(cfg);
        let mut list = list;
        if !cur.is_empty() && !list.iter().any(|(v, _)| *v == cur) {
            list.insert(0, (cur, "personalizado".into()));
        }
        list
    }

    /// Avanza (o retrocede) una opción.
    pub fn cycle(self, cfg: &mut Config, delta: i32) {
        let opts = self.options(cfg);
        if opts.is_empty() {
            return;
        }
        let cur = self.text(cfg);
        let i = opts.iter().position(|(v, _)| *v == cur).unwrap_or(0) as i32;
        let n = opts.len() as i32;
        let next = (i + delta).rem_euclid(n) as usize;
        self.set_text(cfg, &opts[next].0);
    }

    pub fn is_on(self, cfg: &Config, run: &RunOpts) -> bool {
        match self {
            Field::Component(i) => cfg.base.components.iter().any(|c| c == catalog::COMPONENTS[i].0),
            Field::Profile(i) => cfg.packages.profile == catalog::PROFILES[i].id,
            Field::Desktop(i) => cfg.packages.desktop == catalog::DESKTOPS[i].id,
            Field::Group(i) => cfg.packages.groups.iter().any(|g| g == catalog::GROUPS[i].id),
            Field::Public => cfg.users.public,
            Field::Autologin => cfg.users.autologin,
            Field::StripDocs => cfg.image.strip_docs,
            Field::ForceBootstrap => run.force_bootstrap,
            Field::PauseShell => run.pause_shell,
            _ => false,
        }
    }

    /// Activa/desactiva (toggles y checks) o elige (radios).
    pub fn toggle(self, cfg: &mut Config, run: &mut RunOpts) {
        match self {
            Field::Component(i) => {
                let id = catalog::COMPONENTS[i].0;
                if let Some(pos) = cfg.base.components.iter().position(|c| c == id) {
                    cfg.base.components.remove(pos);
                } else {
                    // se mantiene el orden del catálogo
                    cfg.base.components.push(id.into());
                    let order = |c: &String| catalog::COMPONENTS.iter().position(|(x, _)| x == c).unwrap_or(99);
                    cfg.base.components.sort_by_key(order);
                }
            }
            Field::Profile(i) => select_profile(cfg, i),
            Field::Desktop(i) => select_desktop(cfg, i),
            Field::Group(i) => {
                let id = catalog::GROUPS[i].id;
                if let Some(pos) = cfg.packages.groups.iter().position(|g| g == id) {
                    cfg.packages.groups.remove(pos);
                } else {
                    cfg.packages.groups.push(id.into());
                    let order = |g: &String| catalog::GROUPS.iter().position(|x| x.id == g).unwrap_or(99);
                    cfg.packages.groups.sort_by_key(order);
                }
            }
            Field::Public => {
                cfg.users.public = !cfg.users.public;
                if cfg.users.public && cfg.users.user.trim().is_empty() {
                    cfg.users.user = "live".into();
                }
            }
            Field::Autologin => cfg.users.autologin = !cfg.users.autologin,
            Field::StripDocs => cfg.image.strip_docs = !cfg.image.strip_docs,
            Field::ForceBootstrap => run.force_bootstrap = !run.force_bootstrap,
            Field::PauseShell => run.pause_shell = !run.pause_shell,
            _ => {}
        }
    }
}

fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

/// Elegir perfil: ajusta "omitir docs" al valor del perfil y, al pasar a personalizada,
/// marca los grupos que ya estaban cubiertos por el perfil anterior.
pub fn select_profile(cfg: &mut Config, i: usize) {
    let new = &catalog::PROFILES[i];
    if cfg.packages.profile == new.id {
        return;
    }
    if new.id == "personalizada" {
        if let Some(prev) = catalog::profile(&cfg.packages.profile) {
            cfg.packages.groups = catalog::GROUPS
                .iter()
                .filter(|g| g.packages.iter().all(|p| prev.packages.contains(p)))
                .map(|g| g.id.to_string())
                .collect();
        }
    }
    cfg.packages.profile = new.id.into();
    cfg.image.strip_docs = new.strip_docs;
}

/// Elegir escritorio: con entorno gráfico hace falta un usuario para iniciar sesión; sin
/// escritorio no hay instalador gráfico.
pub fn select_desktop(cfg: &mut Config, i: usize) {
    let d = &catalog::DESKTOPS[i];
    cfg.packages.desktop = d.id.into();
    if cfg.has_desktop() {
        if cfg.users.user.is_empty() {
            cfg.users.user = "live".into();
        }
        if !cfg.users.public && cfg.users.user_password.is_empty() {
            cfg.users.user_password = cfg.users.user.clone();
        }
    } else if cfg.graphical_installer() {
        cfg.image.installer = "consola".into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perfil_personalizado_hereda_grupos() {
        let mut c = Config::default();
        select_profile(&mut c, 1); // full
        assert!(!c.image.strip_docs);
        select_profile(&mut c, 2); // personalizada
        assert!(c.packages.groups.contains(&"shell".to_string()));
        assert!(!c.packages.groups.contains(&"wifi".to_string()));
    }

    #[test]
    fn escritorio_crea_usuario() {
        let mut c = Config::default();
        c.users.public = false;
        c.users.user.clear();
        select_desktop(&mut c, 1);
        assert_eq!(c.users.user, "live");
        assert_eq!(c.users.user_password, "live");
        assert!(c.validate().is_empty(), "{:?}", c.validate());
        // sin escritorio, el instalador gráfico vuelve al de consola
        c.image.installer = "grafico".into();
        select_desktop(&mut c, 0);
        assert_eq!(c.image.installer, "consola");
    }

    #[test]
    fn para_compartir() {
        let mut c = Config::default();
        c.users.public = false;
        c.users.user.clear();
        let mut run = RunOpts::default();
        Field::Public.toggle(&mut c, &mut run);
        assert!(c.users.public);
        assert_eq!(c.users.user, "live");
        assert_eq!(Step::Users.fields(&c), vec![Field::Public, Field::User, Field::Autologin]);
        assert!(c.passwordless());
        // el gráfico solo se ofrece con escritorio
        assert!(!Field::Installer.options(&c).iter().any(|(v, _)| v == "grafico"));
        select_desktop(&mut c, 1);
        assert!(Field::Installer.options(&c).iter().any(|(v, _)| v == "grafico"));
    }

    #[test]
    fn opciones_ciclan_y_conservan_lo_manual() {
        let mut c = Config::default();
        Field::Release.cycle(&mut c, 1);
        assert_eq!(c.base.release, "forky");
        Field::Release.cycle(&mut c, -2);
        assert_eq!(c.base.release, "bookworm");
        c.locale.timezone = "Asia/Tokyo".into();
        assert_eq!(Field::Timezone.options(&c)[0].0, "Asia/Tokyo");
    }
}
