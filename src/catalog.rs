//! Catálogo fijo: perfiles de paquetes, escritorios, grupos para el perfil personalizado,
//! releases de Debian y valores sugeridos de idioma, zona horaria y teclado.

pub struct Profile {
    pub id: &'static str,
    pub name: &'static str,
    pub icon: &'static str,
    pub desc: &'static str,
    pub packages: &'static [&'static str],
    /// Valor sugerido para "omitir documentación" al elegir este perfil.
    pub strip_docs: bool,
}

pub const PROFILES: &[Profile] = &[
    Profile {
        id: "minima",
        name: "Mínima",
        icon: "◇",
        desc: "Bare minimum ultra liviana: arranque, red DHCP y APT.",
        packages: &["iproute2", "iputils-ping", "nano"],
        strip_docs: true,
    },
    Profile {
        id: "full",
        name: "Completa",
        icon: "◆",
        desc: "Para uso diario: CLI completo, NetworkManager, SSH, docs y firmware libre.",
        packages: &[
            "iproute2",
            "iputils-ping",
            "nano",
            "vim-tiny",
            "sudo",
            "curl",
            "wget",
            "less",
            "procps",
            "openssh-client",
            "bash-completion",
            "htop",
            "man-db",
            "locales",
            "network-manager",
            "firmware-linux-free",
        ],
        strip_docs: false,
    },
    Profile {
        id: "personalizada",
        name: "Personalizada",
        icon: "✦",
        desc: "Elegís vos cada grupo de paquetes, uno por uno.",
        packages: &[],
        strip_docs: true,
    },
];

pub struct Desktop {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    pub packages: &'static [&'static str],
    /// Gestor de sesiones (para el inicio automático): lightdm, gdm3 o sddm.
    pub dm: &'static str,
    /// Sesión que abre el inicio automático (archivo .desktop sin la extensión).
    pub session: &'static str,
}

pub const DESKTOPS: &[Desktop] = &[
    Desktop { id: "none", name: "Ninguno", desc: "Solo consola (TTY). Lo más liviano.", packages: &[], dm: "", session: "" },
    Desktop {
        id: "xfce",
        name: "XFCE",
        desc: "Liviano y clásico, con LightDM.",
        packages: &[
            "xserver-xorg",
            "xfce4-session",
            "xfwm4",
            "xfce4-panel",
            "xfdesktop4",
            "xfce4-terminal",
            "lightdm",
            "lightdm-gtk-greeter",
            "dbus-x11",
            "xdg-utils",
            "fonts-dejavu-core",
            "network-manager",
            "network-manager-applet",
        ],
        dm: "lightdm",
        session: "xfce",
    },
    Desktop {
        id: "lxqt",
        name: "LXQt",
        desc: "Liviano en Qt, con LightDM.",
        packages: &[
            "xserver-xorg",
            "lxqt-core",
            "lightdm",
            "lightdm-gtk-greeter",
            "dbus-x11",
            "xdg-utils",
            "fonts-dejavu-core",
            "network-manager",
        ],
        dm: "lightdm",
        session: "lxqt",
    },
    Desktop {
        id: "i3",
        name: "i3",
        desc: "Window manager tiling, con LightDM.",
        packages: &[
            "xserver-xorg",
            "i3",
            "xterm",
            "lightdm",
            "lightdm-gtk-greeter",
            "dbus-x11",
            "fonts-dejavu-core",
            "network-manager",
        ],
        dm: "lightdm",
        session: "i3",
    },
    Desktop { id: "gnome", name: "GNOME", desc: "GNOME mínimo (gnome-core) con GDM3.", packages: &["gnome-core", "gdm3", "network-manager"], dm: "gdm3", session: "gnome" },
    Desktop { id: "kde", name: "KDE Plasma", desc: "Plasma mínimo con SDDM.", packages: &["kde-plasma-desktop", "sddm", "network-manager"], dm: "sddm", session: "plasma" },
];

pub struct Group {
    pub id: &'static str,
    pub packages: &'static [&'static str],
    pub desc: &'static str,
}

/// Grupos que se pueden elegir con el perfil personalizado.
pub const GROUPS: &[Group] = &[
    Group { id: "red", packages: &["iproute2", "iputils-ping"], desc: "Diagnóstico de red mínimo (ip, ping)" },
    Group { id: "nano", packages: &["nano"], desc: "Editor de texto simple" },
    Group { id: "sudo", packages: &["sudo"], desc: "Usar sudo con un usuario normal" },
    Group { id: "descargas", packages: &["curl", "wget"], desc: "Descargas HTTP/HTTPS por consola" },
    Group { id: "vim", packages: &["vim-tiny"], desc: "Editor vi liviano" },
    Group { id: "ssh", packages: &["openssh-client"], desc: "Cliente SSH (ssh, scp)" },
    Group { id: "utils", packages: &["less", "procps"], desc: "Paginador less y ps/top/free" },
    Group { id: "shell", packages: &["bash-completion", "htop"], desc: "Autocompletado de bash y htop" },
    Group { id: "networkmanager", packages: &["network-manager"], desc: "Gestor de red completo (reemplaza dhcpcd)" },
    Group { id: "wifi", packages: &["wpasupplicant", "iw"], desc: "Wi-Fi básico por consola" },
    Group { id: "firmware", packages: &["firmware-linux-free"], desc: "Firmware libre para hardware real" },
    Group { id: "docs", packages: &["man-db", "locales"], desc: "Páginas man y soporte de locales" },
];

/// Paquetes que van siempre: lo justo para bootear en vivo, tener red y usar APT por HTTPS.
pub fn core_packages(arch: &str) -> Vec<String> {
    vec![format!("linux-image-{arch}"), "live-boot".into(), "systemd-sysv".into(), "dhcpcd".into(), "ca-certificates".into()]
}

pub struct Release {
    pub id: &'static str,
    pub label: &'static str,
}

pub const RELEASES: &[Release] = &[
    Release { id: "trixie", label: "Debian 13 · stable" },
    Release { id: "forky", label: "Debian 14 · testing" },
    Release { id: "sid", label: "unstable" },
    Release { id: "bookworm", label: "Debian 12 · oldstable" },
];

/// sid/unstable no tiene suites -updates ni -security.
pub fn has_updates(release: &str) -> bool {
    !matches!(release, "sid" | "unstable")
}

pub const COMPONENTS: &[(&str, &str)] = &[
    ("main", "Software libre (obligatorio)"),
    ("contrib", "Libre, pero depende de algo no libre"),
    ("non-free", "Software no libre"),
    ("non-free-firmware", "Firmware no libre (Wi-Fi, GPU, microcódigo)"),
];

pub const LOCALES: &[(&str, &str)] = &[
    ("C.UTF-8", "Neutral (inglés técnico)"),
    ("es_AR.UTF-8", "Español · Argentina"),
    ("es_ES.UTF-8", "Español · España"),
    ("es_MX.UTF-8", "Español · México"),
    ("es_CL.UTF-8", "Español · Chile"),
    ("es_UY.UTF-8", "Español · Uruguay"),
    ("es_CO.UTF-8", "Español · Colombia"),
    ("en_US.UTF-8", "English · US"),
    ("en_GB.UTF-8", "English · UK"),
    ("pt_BR.UTF-8", "Português · Brasil"),
    ("fr_FR.UTF-8", "Français"),
    ("de_DE.UTF-8", "Deutsch"),
    ("it_IT.UTF-8", "Italiano"),
];

pub const TIMEZONES: &[(&str, &str)] = &[
    ("Etc/UTC", "UTC"),
    ("America/Argentina/Buenos_Aires", "Buenos Aires"),
    ("America/Montevideo", "Montevideo"),
    ("America/Santiago", "Santiago"),
    ("America/Asuncion", "Asunción"),
    ("America/La_Paz", "La Paz"),
    ("America/Lima", "Lima"),
    ("America/Bogota", "Bogotá"),
    ("America/Caracas", "Caracas"),
    ("America/Mexico_City", "Ciudad de México"),
    ("America/Sao_Paulo", "São Paulo"),
    ("America/New_York", "Nueva York"),
    ("America/Los_Angeles", "Los Ángeles"),
    ("Europe/Madrid", "Madrid"),
    ("Europe/London", "Londres"),
    ("Europe/Berlin", "Berlín"),
];

pub const KEYBOARDS: &[(&str, &str)] = &[
    ("us", "Inglés (EE. UU.)"),
    ("latam", "Español latinoamericano"),
    ("es", "Español (España)"),
    ("br", "Portugués (Brasil)"),
    ("pt", "Portugués (Portugal)"),
    ("gb", "Inglés (Reino Unido)"),
    ("fr", "Francés"),
    ("de", "Alemán"),
    ("it", "Italiano"),
];

pub const COMPRESSIONS: &[(&str, &str)] = &[
    ("zstd", "Rápida de descomprimir, buen tamaño"),
    ("xz", "La ISO más chica, más lenta de armar"),
    ("gzip", "La más compatible, la más grande"),
];

pub fn profile(id: &str) -> Option<&'static Profile> {
    PROFILES.iter().find(|p| p.id == id)
}

pub fn desktop(id: &str) -> Option<&'static Desktop> {
    DESKTOPS.iter().find(|d| d.id == id)
}

/// Colores para ANSI_COLOR (el nombre de la distro al bootear).
pub const COLORS: &[(&str, &str)] = &[
    ("1;34", "Azul"),
    ("1;36", "Cian"),
    ("1;32", "Verde"),
    ("1;35", "Magenta"),
    ("1;31", "Rojo"),
    ("1;33", "Amarillo"),
    ("0;34", "Azul oscuro"),
    ("0;32", "Verde oscuro"),
    ("0;35", "Violeta"),
    ("1", "Sin color (negrita)"),
];

/// RGB aproximado de cada color, para el logo de la distro (instalador gráfico).
pub fn color_rgb(code: &str) -> (u8, u8, u8) {
    match code {
        "1;34" => (122, 162, 247),
        "1;36" => (125, 207, 255),
        "1;32" => (115, 218, 140),
        "1;35" => (187, 154, 247),
        "1;31" => (247, 118, 142),
        "1;33" => (224, 175, 104),
        "0;34" => (61, 89, 161),
        "0;32" => (60, 140, 80),
        "0;35" => (130, 80, 180),
        _ => (192, 202, 245),
    }
}

/// ¿Instalador en la ISO? (valor, descripción).
pub const INSTALLERS: &[(&str, &str)] = &[
    ("ninguno", "Solo live: se prueba pero no se instala"),
    ("consola", "Instalador de texto, liviano"),
    ("grafico", "Calamares (con ventanas) + el de consola"),
];

/// Lo que necesita el instalador de consola: particionar, formatear, copiar el sistema
/// y dejar GRUB para UEFI y BIOS. También queda instalado en el sistema final.
pub const INSTALLER_PACKAGES: &[&str] = &[
    "fdisk",
    "dosfstools",
    "e2fsprogs",
    "squashfs-tools",
    "udev",
    "ucf",
    "sudo",
    "grub2-common",
    "grub-pc-bin",
    "grub-efi-amd64-bin",
    "efibootmgr",
];

/// El instalador gráfico suma Calamares (Qt, bastante más pesado) y rsync, que usa para copiar el sistema.
pub const INSTALLER_GRAPHICAL_PACKAGES: &[&str] = &["calamares", "rsync"];
