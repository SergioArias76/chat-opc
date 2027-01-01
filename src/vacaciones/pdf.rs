//! Escritor de PDF mínimo para los formularios y reportes: texto con las
//! fuentes estándar (Helvetica y Times, que todo visor trae), líneas, puntos
//! guía e imágenes en escala de grises. Sin dependencias.

// Sin las planillas oficiales (copia pública) parte de esto queda sin usar.
#![cfg_attr(not(opc_formularios), allow(dead_code))]

use super::metricas;
use std::fmt::Write as _;

/// Las fuentes estándar que se usan. `Angosta` es Helvetica comprimida al
/// 82 %, que equivale a Arial Narrow (la letra de las planillas 001 y 002).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fuente {
    Sans,
    SansNegrita,
    Angosta,
    AngostaNegrita,
    Serif,
    SerifNegrita,
    SerifNegritaItalica,
}

impl Fuente {
    fn recurso(self) -> &'static str {
        match self {
            Fuente::Sans | Fuente::Angosta => "F1",
            Fuente::SansNegrita | Fuente::AngostaNegrita => "F2",
            Fuente::Serif => "F3",
            Fuente::SerifNegrita => "F4",
            Fuente::SerifNegritaItalica => "F5",
        }
    }
    fn escala(self) -> f32 {
        if matches!(self, Fuente::Angosta | Fuente::AngostaNegrita) {
            0.82
        } else {
            1.0
        }
    }
    fn anchos(self) -> &'static [u16; 224] {
        match self {
            Fuente::Sans | Fuente::Angosta => &metricas::NORMAL,
            Fuente::SansNegrita | Fuente::AngostaNegrita => &metricas::NEGRITA,
            Fuente::Serif => &metricas::TIMES,
            Fuente::SerifNegrita => &metricas::TIMES_NEGRITA,
            Fuente::SerifNegritaItalica => &metricas::TIMES_NEGRITA_ITALICA,
        }
    }
    /// La variante en negrita, para escribir los datos.
    pub fn negrita(self) -> Fuente {
        match self {
            Fuente::Sans | Fuente::SansNegrita => Fuente::SansNegrita,
            Fuente::Angosta | Fuente::AngostaNegrita => Fuente::AngostaNegrita,
            _ => Fuente::SerifNegrita,
        }
    }
}

const FUENTES: [(&str, &str); 5] = [
    ("F1", "Helvetica"),
    ("F2", "Helvetica-Bold"),
    ("F3", "Times-Roman"),
    ("F4", "Times-Bold"),
    ("F5", "Times-BoldItalic"),
];

/// Un carácter en WinAnsi (la codificación de las fuentes estándar).
fn win_ansi(ch: char) -> u8 {
    match ch {
        ' '..='~' => ch as u8,
        '\u{a0}'..='\u{ff}' => ch as u32 as u8,
        '–' => 0x96,
        '—' => 0x97,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '…' => 0x85,
        '€' => 0x80,
        '\t' | '\n' | '\r' => b' ',
        _ => b'?',
    }
}

/// Texto para un `( … )` de PDF.
pub fn texto_pdf(s: &str) -> String {
    let mut o = String::new();
    for ch in s.chars() {
        let b = win_ansi(ch);
        if matches!(b, b'(' | b')' | b'\\') {
            o.push('\\');
            o.push(b as char);
        } else if (0x20..0x7f).contains(&b) {
            o.push(b as char);
        } else {
            let _ = write!(o, "\\{b:03o}");
        }
    }
    o
}

/// Ancho en puntos de un texto.
pub fn ancho(f: Fuente, tam: f32, s: &str) -> f32 {
    let t = f.anchos();
    let mil: u32 = s.chars().map(|c| win_ansi(c).max(32) - 32).map(|i| t[i as usize] as u32).sum();
    mil as f32 / 1000.0 * tam * f.escala()
}

/// Imagen en escala de grises, ya comprimida con zlib.
pub struct Imagen {
    pub ancho: u32,
    pub alto: u32,
    pub datos: &'static [u8],
}

/// Una página: el contenido se va escribiendo como operadores PDF.
pub struct Hoja {
    pub ancho: f32,
    pub alto: f32,
    ops: String,
}

impl Hoja {
    pub fn new(ancho: f32, alto: f32) -> Hoja {
        Hoja { ancho, alto, ops: String::new() }
    }

    pub fn texto(&mut self, x: f32, y: f32, f: Fuente, tam: f32, s: &str) {
        self.texto_color(x, y, f, tam, s, (0.0, 0.0, 0.0));
    }

    pub fn texto_color(&mut self, x: f32, y: f32, f: Fuente, tam: f32, s: &str, (r, g, b): (f32, f32, f32)) {
        if s.is_empty() {
            return;
        }
        let tz = f.escala() * 100.0;
        let _ = writeln!(
            self.ops,
            "BT /{} {tam:.2} Tf {tz:.0} Tz {r:.3} {g:.3} {b:.3} rg {x:.2} {y:.2} Td ({}) Tj ET",
            f.recurso(),
            texto_pdf(s)
        );
    }

    /// Texto centrado en `x`.
    pub fn centrado(&mut self, x: f32, y: f32, f: Fuente, tam: f32, s: &str) {
        self.texto(x - ancho(f, tam, s) / 2.0, y, f, tam, s);
    }

    /// Texto que termina en `x`.
    pub fn a_derecha(&mut self, x: f32, y: f32, f: Fuente, tam: f32, s: &str) {
        self.texto(x - ancho(f, tam, s), y, f, tam, s);
    }

    pub fn linea(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, grosor: f32) {
        let _ = writeln!(self.ops, "0 G {grosor:.2} w 0 J [] 0 d {x0:.2} {y0:.2} m {x1:.2} {y1:.2} l S");
    }

    /// Línea de puntos guía, como las de las planillas.
    pub fn puntos(&mut self, x0: f32, x1: f32, y: f32) {
        if x1 - x0 < 2.0 {
            return;
        }
        let _ =
            writeln!(self.ops, "0 G 0.75 w 1 J [0 2.05] 0 d {:.2} {y:.2} m {x1:.2} {y:.2} l S [] 0 d 0 J", x0 + 0.4);
    }

    pub fn rectangulo(&mut self, x: f32, y: f32, w: f32, h: f32, grosor: f32) {
        let _ = writeln!(self.ops, "0 G {grosor:.2} w [] 0 d {x:.2} {y:.2} {w:.2} {h:.2} re S");
    }

    /// Dibuja la imagen n° `n` (en el orden en que se pasan a `armar`).
    pub fn imagen(&mut self, n: usize, x: f32, y: f32, w: f32, h: f32) {
        let _ = writeln!(self.ops, "q {w:.2} 0 0 {h:.2} {x:.2} {y:.2} cm /Im{n} Do Q");
    }

    /// Marca de agua en diagonal, semitransparente.
    pub fn marca_de_agua(&mut self, s: &str) {
        let tam = (self.ancho * 0.16).min(96.0);
        let w = ancho(Fuente::SansNegrita, tam, s);
        let ang = (self.alto / self.ancho).atan().min(0.9);
        let (c, sn) = (ang.cos(), ang.sin());
        let (cx, cy) = (self.ancho / 2.0, self.alto / 2.0);
        let (x, y) = (cx - c * w / 2.0 + sn * tam * 0.35, cy - sn * w / 2.0 - c * tam * 0.35);
        let _ = writeln!(
            self.ops,
            "q /GS1 gs BT /F2 {tam:.1} Tf 100 Tz 0.62 0.16 0.16 rg {c:.4} {sn:.4} {:.4} {c:.4} {x:.2} {y:.2} Tm ({}) Tj ET Q",
            -sn,
            texto_pdf(s)
        );
    }
}

/// Arma el archivo: cada hoja con su tamaño, las imágenes que usen y el título.
pub fn armar(hojas: &[Hoja], imagenes: &[&Imagen], titulo: &str) -> Vec<u8> {
    // Objetos: 1 catálogo, 2 páginas, 3 transparencia, luego fuentes, imágenes y página+contenido.
    let mut objs: Vec<Vec<u8>> = Vec::new();
    let base_fuentes = 4;
    let base_img = base_fuentes + FUENTES.len();
    let base_pag = base_img + imagenes.len();
    let kids: Vec<String> = (0..hojas.len()).map(|n| format!("{} 0 R", base_pag + n * 2)).collect();
    objs.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objs.push(format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), hojas.len()).into_bytes());
    objs.push(b"<< /Type /ExtGState /ca 0.2 /CA 0.2 >>".to_vec());
    for (_, nombre) in FUENTES {
        objs.push(
            format!("<< /Type /Font /Subtype /Type1 /BaseFont /{nombre} /Encoding /WinAnsiEncoding >>").into_bytes(),
        );
    }
    for im in imagenes {
        let mut o = format!(
            "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n",
            im.ancho,
            im.alto,
            im.datos.len()
        )
        .into_bytes();
        o.extend_from_slice(im.datos);
        o.extend_from_slice(b"\nendstream");
        objs.push(o);
    }
    let fuentes: String =
        FUENTES.iter().enumerate().map(|(i, (k, _))| format!("/{k} {} 0 R ", base_fuentes + i)).collect();
    let xobj: String = (0..imagenes.len()).map(|i| format!("/Im{i} {} 0 R ", base_img + i)).collect();
    for (n, h) in hojas.iter().enumerate() {
        let recursos = format!("<< /Font << {fuentes}>> /XObject << {xobj}>> /ExtGState << /GS1 3 0 R >> >>");
        objs.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Resources {recursos} /Contents {} 0 R >>",
                h.ancho,
                h.alto,
                base_pag + n * 2 + 1
            )
            .into_bytes(),
        );
        let mut c = format!("<< /Length {} >>\nstream\n", h.ops.len()).into_bytes();
        c.extend_from_slice(h.ops.as_bytes());
        c.extend_from_slice(b"\nendstream");
        objs.push(c);
    }
    let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::new();
    for (n, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", n + 1).as_bytes());
        out.extend_from_slice(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R /Info << /Title ({}) /Producer (OPC) >> >>\nstartxref\n{xref}\n%%EOF\n",
            objs.len() + 1,
            texto_pdf(titulo)
        )
        .as_bytes(),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texto_con_tildes_y_parentesis() {
        assert_eq!(texto_pdf("Días (año)"), "D\\355as \\(a\\361o\\)");
        assert_eq!(texto_pdf("1 – 2"), "1 \\226 2");
    }

    #[test]
    fn anchos_de_letra() {
        // Helvetica: "A" mide 667 milésimas; la angosta, el 82 %.
        assert!((ancho(Fuente::Sans, 10.0, "A") - 6.67).abs() < 0.01);
        assert!((ancho(Fuente::Angosta, 10.0, "A") - 6.67 * 0.82).abs() < 0.01);
        assert!(ancho(Fuente::Serif, 10.0, "Período") > 0.0);
    }

    #[test]
    fn archivo_bien_formado() {
        let mut h = Hoja::new(612.0, 504.0);
        h.texto(10.0, 10.0, Fuente::Serif, 10.0, "Hola");
        let b = armar(&[h], &[], "Prueba");
        let s = String::from_utf8_lossy(&b);
        assert!(s.starts_with("%PDF-1.4") && s.ends_with("%%EOF\n") && s.contains("/Count 1"));
    }
}
