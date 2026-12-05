//! PNG mínimo, sin dependencias, para el logo de la distro que usa el instalador gráfico:
//! tres capas apiladas (la misma idea que la pila de la pantalla de inicio) con el color de la marca.

/// Logo cuadrado de `size` píxeles, fondo transparente.
pub fn logo(rgb: (u8, u8, u8), size: u32) -> Vec<u8> {
    let s = size as f64;
    let bar_h = 0.17 * s;
    let gap = 0.06 * s;
    let top = (s - (3.0 * bar_h + 2.0 * gap)) / 2.0;
    let radius = bar_h * 0.32;
    let shade = |t: f64| {
        let m = |c: u8| (f64::from(c) * (1.0 - t)).round() as u8;
        (m(rgb.0), m(rgb.1), m(rgb.2))
    };
    // de arriba hacia abajo: la marca, los paquetes, la base (cada una más ancha y más oscura)
    let bars: Vec<(f64, f64, f64, f64, (u8, u8, u8))> = [(0.50, 0.0), (0.70, 0.22), (0.90, 0.42)]
        .iter()
        .enumerate()
        .map(|(i, &(w, t))| {
            let w = w * s;
            let y0 = top + i as f64 * (bar_h + gap);
            ((s - w) / 2.0, y0, (s + w) / 2.0, y0 + bar_h, shade(t))
        })
        .collect();

    const SS: u32 = 4; // supermuestreo para bordes suaves
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let mut hits = [0u32; 3];
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = f64::from(px) + (f64::from(sx) + 0.5) / f64::from(SS);
                    let y = f64::from(py) + (f64::from(sy) + 0.5) / f64::from(SS);
                    if let Some(i) = bars.iter().position(|&(x0, y0, x1, y1, _)| inside(x, y, x0, y0, x1, y1, radius)) {
                        hits[i] += 1;
                    }
                }
            }
            let total: u32 = hits.iter().sum();
            match hits.iter().enumerate().max_by_key(|(_, h)| **h) {
                Some((i, _)) if total > 0 => {
                    let (r, g, b) = bars[i].4;
                    rgba.extend([r, g, b, (total * 255 / (SS * SS)) as u8]);
                }
                _ => rgba.extend([0, 0, 0, 0]),
            }
        }
    }
    encode(size, size, &rgba)
}

fn inside(x: f64, y: f64, x0: f64, y0: f64, x1: f64, y1: f64, r: f64) -> bool {
    if x < x0 || x > x1 || y < y0 || y > y1 {
        return false;
    }
    let cx = x.clamp(x0 + r, x1 - r);
    let cy = y.clamp(y0 + r, y1 - r);
    (x - cx).powi(2) + (y - cy).powi(2) <= r * r
}

/// PNG RGBA de 8 bits, con deflate "stored" (sin comprimir: el logo es chico).
fn encode(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(rgba.len() + h as usize);
    for row in rgba.chunks((w * 4) as usize) {
        raw.push(0); // filtro None
        raw.extend_from_slice(row);
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, b) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        let len = b.len() as u16;
        z.extend(len.to_le_bytes());
        z.extend((!len).to_le_bytes());
        z.extend_from_slice(b);
    }
    z.extend(adler32(&raw).to_be_bytes());

    let mut ihdr = Vec::new();
    ihdr.extend(w.to_be_bytes());
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]); // 8 bits, RGBA, deflate, filtro estándar, sin entrelazado

    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend(crc.to_be_bytes());
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_y_adler_conocidos() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
    }

    #[test]
    fn logo_es_un_png() {
        let png = logo((122, 162, 247), 64);
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        assert_eq!(&png[12..16], b"IHDR");
        assert!(png.ends_with(&[0xae, 0x42, 0x60, 0x82]));
    }

    /// LEXI_SNAP=dir cargo test logo_de_muestra -- --ignored
    #[test]
    #[ignore]
    fn logo_de_muestra() {
        let dir = std::path::PathBuf::from(std::env::var("LEXI_SNAP").expect("LEXI_SNAP"));
        for (name, code) in [("azul", "1;34"), ("verde", "1;32"), ("sin-color", "1")] {
            std::fs::write(dir.join(format!("logo-{name}.png")), logo(crate::catalog::color_rgb(code), 128)).unwrap();
        }
    }
}
