//! Lectura del avance a partir de la salida de debootstrap, apt-get, mksquashfs y xorriso.

/// Avance de debootstrap por fases. No informa totales: se estima con ~100 paquetes en minbase.
/// Ojo: "Retrieving" y "Validating" se intercalan paquete por paquete, son una sola fase.
#[derive(Default)]
pub struct Debootstrap {
    phase: usize,
    count: usize,
}

/// (verbo en castellano, inicio y fin de la fase en 0..1)
const DB_PHASES: &[(&str, f64, f64)] = &[
    ("Descargando índices", 0.00, 0.05),
    ("Resolviendo dependencias", 0.05, 0.07),
    ("Descargando", 0.07, 0.45),
    ("Extrayendo", 0.45, 0.58),
    ("Instalando núcleo", 0.58, 0.62),
    ("Desempaquetando", 0.62, 0.78),
    ("Configurando", 0.78, 0.99),
    ("Sistema base instalado", 1.0, 1.0),
];

const DB_EXPECTED: f64 = 100.0;

fn db_phase(msg: &str) -> Option<(usize, bool)> {
    const INDEX: &[&str] = &["Retrieving InRelease", "Retrieving Release", "Checking Release", "Valid Release", "Retrieving Packages", "Validating Packages"];
    // (fase, cuenta como paquete)
    Some(if INDEX.iter().any(|p| msg.starts_with(p)) {
        (0, false)
    } else if msg.starts_with("Resolving dependencies") || msg.starts_with("Checking component") || msg.starts_with("Found ") {
        (1, false)
    } else if msg.starts_with("Retrieving ") {
        (2, true)
    } else if msg.starts_with("Validating ") {
        (2, false)
    } else if msg.starts_with("Extracting ") {
        (3, true)
    } else if msg.starts_with("Installing core packages") {
        (4, false)
    } else if msg.starts_with("Unpacking ") {
        (5, true)
    } else if msg.starts_with("Configuring ") {
        (6, true)
    } else if msg.starts_with("Base system installed") {
        (7, false)
    } else {
        return None;
    })
}

impl Debootstrap {
    /// Devuelve (actividad, avance) si la línea dice algo útil.
    pub fn feed(&mut self, line: &str) -> Option<(String, f64)> {
        let msg = line.strip_prefix("I: ")?.trim();
        let (idx, counts) = db_phase(msg)?;
        // nunca se vuelve atrás
        let idx = idx.max(self.phase);
        if idx != self.phase {
            self.phase = idx;
            self.count = 0;
        }
        if counts {
            self.count += 1;
        }
        let (verb, a, b) = DB_PHASES[idx];
        let mut words = msg.split_whitespace();
        let first = words.next().unwrap_or("");
        let pkg = words.next().unwrap_or("");
        let activity = if idx >= 2 && idx != 4 && idx != 7 && !pkg.is_empty() && !pkg.ends_with("...") && pkg != "required" && pkg != "base" {
            let verb = if first == "Validating" { "Validando" } else { verb };
            format!("{verb} {pkg}")
        } else {
            verb.to_string()
        };
        let f = (self.count as f64 / DB_EXPECTED).min(1.0);
        Some((activity, a + (b - a) * f))
    }
}

/// Avance de `apt-get install`: descargas (Get:), desempaquetado y configuración,
/// sobre el total que anuncia apt ("N newly installed").
#[derive(Default)]
pub struct Apt {
    total: usize,
    got: usize,
    unpacked: usize,
    setup: usize,
}

impl Apt {
    pub fn feed(&mut self, line: &str) -> Option<(String, f64)> {
        // apt 3 (trixie): "  Upgrading: 0, Installing: 345, Removing: 0, Not Upgrading: 0"
        if let Some(pos) = line.find("Installing: ") {
            let digits: String = line[pos + 12..].chars().take_while(char::is_ascii_digit).collect();
            if let Ok(n) = digits.parse() {
                self.total = n;
                return None;
            }
        }
        // apt 2: "0 upgraded, 345 newly installed, 0 to remove and 0 not upgraded."
        if let Some(pos) = line.find(" newly installed") {
            let head = &line[..pos];
            if let Some(n) = head.rsplit([' ', ',']).next().and_then(|t| t.trim().parse().ok()) {
                self.total = n;
            }
            return None;
        }
        if self.total == 0 {
            return None;
        }
        let total = self.total as f64;
        let activity = if line.starts_with("Get:") {
            self.got += 1;
            format!("Descargando paquetes {}/{}", self.got.min(self.total), self.total)
        } else if let Some(rest) = line.strip_prefix("Unpacking ") {
            self.unpacked += 1;
            format!("Desempaquetando {}", first_word(rest))
        } else if let Some(rest) = line.strip_prefix("Setting up ") {
            self.setup += 1;
            format!("Configurando {} ({}/{})", first_word(rest), self.setup.min(self.total), self.total)
        } else {
            return None;
        };
        // si los .deb ya estaban en caché no hay "Get:": se dan por descargados
        let got = if self.unpacked > 0 { total } else { self.got as f64 };
        let f = 0.30 * (got / total).min(1.0) + 0.30 * (self.unpacked as f64 / total).min(1.0) + 0.40 * (self.setup as f64 / total).min(1.0);
        Some((activity, f))
    }
}

fn first_word(s: &str) -> &str {
    let w = s.split_whitespace().next().unwrap_or("");
    w.split(':').next().unwrap_or(w)
}

/// mksquashfs -percentage escribe solo el número.
pub fn squashfs_percent(line: &str) -> Option<f64> {
    let t = line.trim().trim_end_matches('%');
    let n: f64 = t.parse().ok()?;
    (0.0..=100.0).contains(&n).then_some(n / 100.0)
}

/// xorriso: "xorriso : UPDATE :  45.12% done".
pub fn xorriso_percent(line: &str) -> Option<f64> {
    let end = line.find("% done")?;
    let start = line[..end].rfind(|c: char| !(c.is_ascii_digit() || c == '.')).map_or(0, |i| i + 1);
    let n: f64 = line[start..end].parse().ok()?;
    Some((n / 100.0).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apt_cuenta_paquetes() {
        let mut a = Apt::default();
        assert!(a.feed("0 upgraded, 4 newly installed, 0 to remove and 0 not upgraded.").is_none());
        assert_eq!(a.total, 4);
        let (act, f) = a.feed("Get:1 http://deb.debian.org/debian trixie/main amd64 nano amd64 8.4-1 [1,000 kB]").unwrap();
        assert!(act.contains("1/4"));
        assert!(f > 0.0 && f < 0.1);
        let (act, _) = a.feed("Unpacking nano (8.4-1) ...").unwrap();
        assert_eq!(act, "Desempaquetando nano");
        for _ in 0..4 {
            a.feed("Setting up libfoo:amd64 (1.0) ...");
        }
        let (_, f) = a.feed("Unpacking x (1) ...").unwrap();
        assert!((f - 0.85).abs() < 1e-9, "{f}");
    }

    #[test]
    fn apt3_resumen_nuevo() {
        let mut a = Apt::default();
        assert!(a.feed("Installing dependencies:").is_none());
        assert!(a.feed("  Upgrading: 0, Installing: 345, Removing: 0, Not Upgrading: 0").is_none());
        assert_eq!(a.total, 345);
    }

    #[test]
    fn debootstrap_no_retrocede() {
        let mut d = Debootstrap::default();
        let (_, a) = d.feed("I: Retrieving InRelease ").unwrap();
        d.feed("I: Validating Packages ").unwrap();
        let (act, b) = d.feed("I: Retrieving libc6 2.41-12").unwrap();
        assert_eq!(act, "Descargando libc6");
        let (act, c) = d.feed("I: Validating libc6 2.41-12").unwrap();
        assert_eq!(act, "Validando libc6");
        assert!(a < b && b <= c);
        let (_, e) = d.feed("I: Retrieving foo 1.0").unwrap();
        assert!(e > c, "sigue avanzando en la descarga");
        let (act, x) = d.feed("I: Unpacking required packages...").unwrap();
        assert_eq!(act, "Desempaquetando");
        let (_, y) = d.feed("I: Retrieving tarde 1.0").unwrap();
        assert!(y >= x, "no retrocede");
        assert_eq!(d.feed("I: Base system installed successfully.").unwrap().1, 1.0);
        assert!(d.feed("W: algo").is_none());
    }

    #[test]
    fn porcentajes() {
        assert_eq!(squashfs_percent("45"), Some(0.45));
        assert_eq!(squashfs_percent("Parallel mksquashfs: Using 8 processors"), None);
        assert_eq!(xorriso_percent("xorriso : UPDATE :  45.50% done"), Some(0.455));
        assert_eq!(xorriso_percent("Writing to 'stdio:x.iso'"), None);
    }
}
