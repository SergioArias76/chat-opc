//! Impresión de los formularios oficiales y de los reportes en PDF.
//!
//! Acá está lo general: escribir cada dato en su renglón, en negrita sobre una
//! línea fina (o los puntos guía si falta), mandar a una hoja anexa lo que no
//! entra, la marca BORRADOR de la vista previa y el pie de página. Las
//! planillas en sí (texto, medidas y logos) no son públicas y se incluyen al
//! compilar desde formularios/, fuera del repositorio.

#![cfg_attr(not(opc_formularios), allow(dead_code, unused_imports))]

use super::api::TramiteResp;
use super::dominio::{self as d, Obj};
use super::pdf::{ancho, armar, Fuente, Hoja};
use chrono::{Datelike, NaiveDate};
use serde_json::Value;

const MESES: [&str; 12] = [
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "octubre",
    "noviembre",
    "diciembre",
];

/// Color de lo que se completó (azul muy oscuro, como de lapicera).
const TINTA: (f32, f32, f32) = (0.05, 0.12, 0.36);

/// Número en letras (cardinal masculino), para los días del formulario 001.
pub fn en_letras(n: i64) -> String {
    const MENORES: [&str; 30] = [
        "cero",
        "un",
        "dos",
        "tres",
        "cuatro",
        "cinco",
        "seis",
        "siete",
        "ocho",
        "nueve",
        "diez",
        "once",
        "doce",
        "trece",
        "catorce",
        "quince",
        "dieciséis",
        "diecisiete",
        "dieciocho",
        "diecinueve",
        "veinte",
        "veintiún",
        "veintidós",
        "veintitrés",
        "veinticuatro",
        "veinticinco",
        "veintiséis",
        "veintisiete",
        "veintiocho",
        "veintinueve",
    ];
    if n < 0 {
        return format!("menos {}", en_letras(-n));
    }
    let n = n as u64;
    if n < 30 {
        return MENORES[n as usize].into();
    }
    if n < 100 {
        const DECENAS: [&str; 7] = ["treinta", "cuarenta", "cincuenta", "sesenta", "setenta", "ochenta", "noventa"];
        let d = DECENAS[(n / 10 - 3) as usize];
        return if n.is_multiple_of(10) { d.into() } else { format!("{d} y {}", MENORES[(n % 10) as usize]) };
    }
    if n == 100 {
        return "cien".into();
    }
    let (prefijo, resto) = if n < 1000 {
        const CENTENAS: [&str; 9] = [
            "ciento",
            "doscientos",
            "trescientos",
            "cuatrocientos",
            "quinientos",
            "seiscientos",
            "setecientos",
            "ochocientos",
            "novecientos",
        ];
        (CENTENAS[(n / 100 - 1) as usize].to_string(), n % 100)
    } else if n < 1_000_000 {
        let (b, r) = (n / 1000, n % 1000);
        (if b == 1 { "mil".into() } else { format!("{} mil", en_letras(b as i64)) }, r)
    } else {
        let (b, r) = (n / 1_000_000, n % 1_000_000);
        (if b == 1 { "un millón".into() } else { format!("{} millones", en_letras(b as i64)) }, r)
    };
    if resto == 0 {
        prefijo
    } else {
        format!("{prefijo} {}", en_letras(resto as i64))
    }
}

// ---------------------------------------------------------------- Renglones

/// Una parte de un renglón.
enum P {
    /// Texto impreso de la planilla.
    T(&'static str),
    /// Texto impreso que depende del trámite (p. ej. el lugar de emisión).
    Tx(String),
    /// Un dato con un ancho mínimo (crece si el dato es más largo).
    D(Option<String>, f32),
    /// Un dato que ocupa todo el espacio que sobra en el renglón.
    Resto(Option<String>),
    /// Opciones para tachar: se tachan todas menos la elegida.
    Opc(&'static [&'static str], Option<usize>),
}

#[derive(Clone, Copy, PartialEq)]
enum Alin {
    Izq,
    Der,
}

struct Planilla {
    h: Hoja,
    /// Letra del cuerpo y su tamaño.
    f: Fuente,
    tam: f32,
    anexos: Vec<(String, String)>,
}

fn lleno(v: &Option<String>) -> Option<&str> {
    v.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

impl Planilla {
    fn new(ancho: f32, alto: f32, f: Fuente, tam: f32) -> Planilla {
        Planilla { h: Hoja::new(ancho, alto), f, tam, anexos: Vec::new() }
    }

    fn w(&self, s: &str) -> f32 {
        ancho(self.f, self.tam, s)
    }
    fn w_dato(&self, s: &str) -> f32 {
        ancho(self.f.negrita(), self.tam, s) + 5.0
    }

    /// Escribe un dato en su espacio, o los puntos si no hay.
    fn dato(&mut self, x: f32, x1: f32, y: f32, v: Option<&str>) {
        let Some(v) = v else {
            self.h.puntos(x, x1, y);
            return;
        };
        let disp = x1 - x - 5.0;
        let natural = ancho(self.f.negrita(), self.tam, v);
        // Si no entra, se achica un poco la letra; si tampoco, va al anexo.
        let tam = if natural <= disp { self.tam } else { (self.tam * disp / natural).max(self.tam * 0.8) };
        let (valor, tam) = if natural * tam / self.tam <= disp + 0.5 {
            (v.to_string(), tam)
        } else {
            (self.llamada("Dato", v), self.tam)
        };
        self.h.texto_color(x + 2.5, y + 0.6, self.f.negrita(), tam, &valor, TINTA);
        self.h.linea(x, y - 1.6, x1, y - 1.6, 0.35);
    }

    fn llamada(&mut self, etiqueta: &str, valor: &str) -> String {
        self.anexos.push((etiqueta.into(), valor.trim().into()));
        format!("Ver anexo [{}]", self.anexos.len())
    }

    /// Un renglón de la planilla entre `x0` y `x1`, alineado a un lado.
    fn renglon(&mut self, y: f32, x0: f32, x1: f32, alin: Alin, partes: &[P]) {
        let medidas: Vec<Option<f32>> = partes
            .iter()
            .map(|p| match p {
                P::T(s) => Some(self.w(s)),
                P::Tx(s) => Some(self.w(s)),
                P::D(v, min) => Some(lleno(v).map(|v| self.w_dato(v)).unwrap_or(0.0).max(*min)),
                P::Resto(_) => None,
                P::Opc(o, _) => Some(self.w(&o.join(" – "))),
            })
            .collect();
        let fijo: f32 = medidas.iter().flatten().sum();
        let restos = medidas.iter().filter(|m| m.is_none()).count();
        let libre = (x1 - x0 - fijo).max(0.0);
        let por_resto = if restos > 0 { (libre / restos as f32).max(18.0) } else { 0.0 };
        let total = fijo + por_resto * restos as f32;
        let mut x = if alin == Alin::Der && restos == 0 { x1 - total } else { x0 };
        for (p, m) in partes.iter().zip(&medidas) {
            let w = m.unwrap_or(por_resto);
            match p {
                P::T(s) => self.h.texto(x, y, self.f, self.tam, s),
                P::Tx(s) => self.h.texto(x, y, self.f, self.tam, s),
                P::D(v, _) | P::Resto(v) => self.dato(x, x + w, y, lleno(v)),
                P::Opc(ops, elegida) => {
                    let mut xx = x;
                    for (i, o) in ops.iter().enumerate() {
                        if i > 0 {
                            self.h.texto(xx, y, self.f, self.tam, " – ");
                            xx += self.w(" – ");
                        }
                        self.h.texto(xx, y, self.f, self.tam, o);
                        let wo = self.w(o);
                        if elegida.is_some_and(|e| e != i) {
                            let ym = y + self.tam * 0.32;
                            self.h.linea(xx - 0.5, ym, xx + wo + 0.5, ym, 0.9);
                        }
                        xx += wo;
                    }
                }
            }
            x += w;
        }
    }

    /// Un texto que sigue de un renglón a otro: `huecos` son (x0, x1, y).
    fn parrafo(&mut self, huecos: &[(f32, f32, f32)], valor: &str, etiqueta: &str) {
        let valor = valor.trim();
        if valor.is_empty() {
            for &(a, b, y) in huecos {
                self.h.puntos(a, b, y);
            }
            return;
        }
        let f = self.f.negrita();
        let mut palabras = valor.split_whitespace().peekable();
        let mut lineas: Vec<String> = Vec::new();
        for &(a, b, _) in huecos {
            let disp = b - a - 5.0;
            let mut l = String::new();
            while let Some(p) = palabras.peek() {
                let prueba = if l.is_empty() { p.to_string() } else { format!("{l} {p}") };
                if ancho(f, self.tam, &prueba) > disp && !l.is_empty() {
                    break;
                }
                l = prueba;
                palabras.next();
            }
            lineas.push(l);
        }
        let excede = palabras.peek().is_some()
            || lineas.iter().zip(huecos).any(|(l, (a, b, _))| ancho(f, self.tam, l) > b - a - 5.0);
        if excede {
            let llamada = self.llamada(etiqueta, valor);
            let (a, b, y) = huecos[0];
            self.dato(a, b, y, Some(&llamada));
            for &(a, b, y) in &huecos[1..] {
                self.h.puntos(a, b, y);
            }
            return;
        }
        for (l, &(a, b, y)) in lineas.iter().zip(huecos) {
            if l.is_empty() {
                self.h.linea(a, y - 1.6, b, y - 1.6, 0.35);
            } else {
                self.dato(a, b, y, Some(l));
            }
        }
    }

    /// Lugar para firmar: puntos y leyenda centrada debajo.
    fn firma(&mut self, x0: f32, x1: f32, y: f32, leyendas: &[&str], tam: f32, sep: f32) {
        self.h.puntos(x0, x1, y);
        for (i, l) in leyendas.iter().enumerate() {
            self.h.centrado((x0 + x1) / 2.0, y - sep - i as f32 * (tam + 6.0), self.f, tam, l);
        }
    }

    fn casilla(&mut self, x: f32, y: f32, marcada: bool) {
        let l = 11.0;
        self.h.rectangulo(x, y, l, l, 0.9);
        if marcada {
            let m = 2.4;
            self.h.linea(x + m, y + m, x + l - m, y + l - m, 1.3);
            self.h.linea(x + m, y + l - m, x + l - m, y + m, 1.3);
        }
    }
}

// ---------------------------------------------------------------- Datos

fn texto_val(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn numero(o: Option<&Obj>, k: &str) -> Option<i64> {
    match o?.get(k)? {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn corta(iso: &str) -> Option<String> {
    iso.parse::<NaiveDate>().ok().map(|d| d.format("%d/%m/%Y").to_string())
}

/// (día, mes en letras, año) de una fecha ISO.
fn larga(iso: Option<&str>) -> [Option<String>; 3] {
    match iso.and_then(|s| s.parse::<NaiveDate>().ok()) {
        Some(f) => [Some(f.day().to_string()), Some(MESES[f.month0() as usize].into()), Some(f.year().to_string())],
        None => [None, None, None],
    }
}

fn sub<'a>(o: &'a Obj, k: &str) -> Option<&'a Obj> {
    o.get(k).and_then(Value::as_object)
}

/// Lo que lleva cada planilla, ya leído del trámite.
struct Datos<'a> {
    r: &'a TramiteResp,
    i: &'a Obj,
    pet: &'a Obj,
    nombre: String,
    lugar: String,
}

impl<'a> Datos<'a> {
    fn new(r: &'a TramiteResp) -> Datos<'a> {
        let t = &r.tramite;
        let s = |k: &str| texto_val(t.impresion.get(k));
        let nombre = match (s("apellido"), s("nombre")) {
            (Some(a), Some(n)) => format!("{a}, {n}"),
            _ => r.legajo.nombre_completo(),
        };
        Datos { r, i: &t.impresion, pet: &t.detalle, nombre, lugar: s("lugar").unwrap_or_else(|| "Rawson".into()) }
    }
    fn i(&self, k: &str) -> Option<String> {
        texto_val(self.i.get(k))
    }
    fn pet(&self, k: &str) -> Option<String> {
        texto_val(self.pet.get(k))
    }
    fn de(&self, seccion: &str, k: &str) -> Option<String> {
        sub(self.i, seccion).and_then(|o| texto_val(o.get(k)))
    }
    fn fecha_peticion(&self) -> Option<String> {
        self.pet("fecha_peticion").or_else(|| self.i("emitido"))
    }
    fn dni(&self) -> Option<String> {
        self.i("dni").or_else(|| Some(self.r.legajo.dni.clone()))
    }
    fn cargo(&self) -> Option<String> {
        self.i("cargo").or_else(|| Some(self.r.legajo.cargo.clone()))
    }
    fn area(&self) -> Option<String> {
        self.i("area").or_else(|| Some(self.r.legajo.area.clone()))
    }
    /// ACUERDASE (0) o DENIEGASE (1), si ya se resolvió.
    fn resuelta(&self) -> Option<usize> {
        match self.r.tramite.formal.as_str() {
            "concedida" => Some(0),
            "denegada" => Some(1),
            _ => None,
        }
    }
    /// SI (0) o NO (1) del informe del jefe directo.
    fn opinion(&self) -> Option<usize> {
        self.de("opinion", "favorable").map(|v| if v == "Sí" { 0 } else { 1 })
    }
    fn disposicion(&self) -> (Option<String>, Option<String>) {
        let res = &self.r.tramite.resolucion;
        (texto_val(res.get("numero_disposicion")), texto_val(res.get("anio_disposicion")))
    }
    fn fecha_resolucion(&self) -> Option<String> {
        texto_val(self.r.tramite.resolucion.get("fecha"))
    }
}

// ---------------------------------------------------------------- Planillas

// El texto y el diseño de las planillas oficiales no están en el repositorio
// público: viven en formularios/planillas.rs (ver build.rs). Sin ese archivo
// OPC compila igual, pero no imprime formularios.
#[cfg(opc_formularios)]
mod planillas {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/formularios/planillas.rs"));
}

#[cfg(not(opc_formularios))]
mod planillas {
    use super::super::pdf::Imagen;
    use super::{Datos, Planilla};
    pub fn planilla(_tipo: &str) -> Option<fn(&Datos) -> Planilla> {
        None
    }
    pub fn imagenes() -> [&'static Imagen; 0] {
        []
    }
}

/// Se puede imprimir el formulario oficial de este tipo de solicitud.
pub fn disponibles() -> bool {
    cfg!(opc_formularios)
}

// ---------------------------------------------------------------- PDF

fn partir(texto: &str, f: Fuente, tam: f32, max: f32) -> Vec<String> {
    let mut lineas = Vec::new();
    for parrafo in texto.lines() {
        let mut l = String::new();
        for p in parrafo.split_whitespace() {
            let prueba = if l.is_empty() { p.to_string() } else { format!("{l} {p}") };
            if !l.is_empty() && ancho(f, tam, &prueba) > max {
                lineas.push(std::mem::replace(&mut l, p.to_string()));
            } else {
                l = prueba;
            }
        }
        lineas.push(l);
    }
    lineas
}

/// El PDF del formulario. `definitiva`: exige que no falte nada.
pub fn pdf(r: &TramiteResp, definitiva: bool) -> Result<Vec<u8>, String> {
    let t = &r.tramite;
    if t.interno != "aprobado" {
        return Err("Se requiere la aprobación interna de la solicitud.".into());
    }
    if !disponibles() {
        return Err("Esta copia de OPC no trae los formularios oficiales.".into());
    }
    let Some(armar_planilla) = planillas::planilla(&t.tipo) else {
        return Err("No hay un formulario oficial asociado a este tipo de licencia.".into());
    };
    if definitiva && !r.pendientes.is_empty() {
        return Err(format!("Falta completar: {}.", r.pendientes.join(", ")));
    }
    let dt = Datos::new(r);
    let pl = armar_planilla(&dt);
    let (w, h) = (pl.h.ancho, pl.h.alto);
    let gris = (0.42, 0.45, 0.5);
    let mut hojas = vec![pl.h];

    if !pl.anexos.is_empty() {
        let mut hoja = Hoja::new(w, h);
        let mut y = h - 64.0;
        let x = 72.0;
        hoja.texto(
            x,
            y,
            Fuente::SansNegrita,
            13.0,
            &format!("Anexo · {} · Solicitud Nº {:04}", d::etiqueta(&t.tipo), t.id),
        );
        hoja.texto_color(x, y - 16.0, Fuente::Sans, 9.0, &dt.nombre, gris);
        y -= 44.0;
        for (n, (k, v)) in pl.anexos.iter().enumerate() {
            if y < 90.0 {
                hojas.push(std::mem::replace(&mut hoja, Hoja::new(w, h)));
                y = h - 64.0;
            }
            hoja.texto(x, y, Fuente::SansNegrita, 10.0, &format!("[{}] {k}", n + 1));
            y -= 15.0;
            for l in partir(v, Fuente::Sans, 10.0, w - 2.0 * x) {
                if y < 60.0 {
                    hojas.push(std::mem::replace(&mut hoja, Hoja::new(w, h)));
                    y = h - 64.0;
                }
                hoja.texto_color(x, y, Fuente::Sans, 10.0, &l, TINTA);
                y -= 13.5;
            }
            y -= 12.0;
        }
        hojas.push(hoja);
    }
    let total = hojas.len();
    for (n, hoja) in hojas.iter_mut().enumerate() {
        let hoja_n = if total > 1 { format!(" · hoja {} de {total}", n + 1) } else { String::new() };
        hoja.texto_color(
            36.0,
            16.0,
            Fuente::Sans,
            6.5,
            &format!("OPC · Control de personal · Solicitud Nº {:04}{hoja_n}", t.id),
            gris,
        );
        if !definitiva {
            hoja.marca_de_agua("BORRADOR");
            let nota = if r.pendientes.is_empty() {
                "Vista previa: todavía no es la impresión definitiva.".to_string()
            } else {
                format!("Vista previa. Falta: {}.", r.pendientes.join(", "))
            };
            hoja.texto_color(36.0, 26.0, Fuente::Sans, 7.0, &nota, (0.62, 0.16, 0.16));
        }
    }
    let titulo = format!("{} {:04} · {}", d::etiqueta(&t.tipo), t.id, r.legajo.nombre_completo());
    Ok(armar(&hojas, &planillas::imagenes(), &titulo))
}

/// Reporte en PDF (A4 apaisado): una tabla por sección, con salto de página.
pub fn reporte_pdf(titulo: &str, subtitulo: &str, tablas: &[super::reportes::Tabla]) -> Vec<u8> {
    let (w, h) = (841.89f32, 595.28f32);
    let (x0, ancho_util) = (36.0f32, w - 72.0);
    let oscuro = (0.05, 0.1, 0.15);
    let mut hojas: Vec<Hoja> = Vec::new();
    let mut p = Hoja::new(w, h);
    let mut y = h - 50.0;
    let encabezado = |p: &mut Hoja, y: &mut f32| {
        p.texto_color(x0, *y, Fuente::SansNegrita, 15.0, titulo, oscuro);
        p.texto_color(x0, *y - 15.0, Fuente::Sans, 9.0, subtitulo, (0.35, 0.38, 0.42));
        *y -= 40.0;
    };
    encabezado(&mut p, &mut y);
    let fs = 7.5f32;
    for t in tablas {
        // Anchos proporcionales al texto más largo de cada columna (con tope).
        let n = t.cabecera.len().max(1);
        let mut largo: Vec<usize> = t.cabecera.iter().map(|c| c.chars().count().clamp(4, 40)).collect();
        for f in &t.filas {
            for (i, c) in f.iter().enumerate().take(n) {
                largo[i] = largo[i].max(c.mostrar().chars().count().clamp(3, 48));
            }
        }
        let total: usize = largo.iter().sum::<usize>().max(1);
        let anchos: Vec<f32> = largo.iter().map(|l| *l as f32 / total as f32 * ancho_util).collect();
        let fila = |p: &mut Hoja, y: f32, celdas: Vec<String>, negrita: bool| {
            let f = if negrita { Fuente::SansNegrita } else { Fuente::Sans };
            let mut x = x0;
            for (c, a) in celdas.iter().zip(&anchos) {
                let mut v = c.clone();
                if ancho(f, fs, &v) > a - 4.0 {
                    while !v.is_empty() && ancho(f, fs, &format!("{v}…")) > a - 4.0 {
                        v.pop();
                    }
                    v.push('…');
                }
                p.texto_color(x, y, f, fs, &v, (0.1, 0.12, 0.15));
                x += a;
            }
        };
        if y < 110.0 {
            hojas.push(std::mem::replace(&mut p, Hoja::new(w, h)));
            y = h - 50.0;
            encabezado(&mut p, &mut y);
        }
        p.texto_color(x0, y, Fuente::SansNegrita, 11.0, &format!("{} · {}", t.titulo, t.filas.len()), oscuro);
        y -= 18.0;
        let cab = |p: &mut Hoja, y: &mut f32| {
            p.linea(x0, *y - 3.5, x0 + ancho_util, *y - 3.5, 0.8);
            fila(p, *y, t.cabecera.clone(), true);
            *y -= 14.0;
        };
        cab(&mut p, &mut y);
        if t.filas.is_empty() {
            p.texto_color(x0, y, Fuente::Sans, 8.0, "Sin datos en el período.", (0.4, 0.4, 0.4));
            y -= 12.0;
        }
        for f in &t.filas {
            if y < 40.0 {
                hojas.push(std::mem::replace(&mut p, Hoja::new(w, h)));
                y = h - 50.0;
                encabezado(&mut p, &mut y);
                cab(&mut p, &mut y);
            }
            fila(&mut p, y, f.iter().map(|c| c.mostrar()).collect(), false);
            y -= 12.0;
        }
        y -= 18.0;
    }
    p.texto_color(x0, 22.0, Fuente::Sans, 7.0, "Generado por OPC · Control de personal", (0.45, 0.45, 0.45));
    hojas.push(p);
    armar(&hojas, &[], titulo)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vacaciones::api::TramiteResp;
    use crate::vacaciones::dominio::{self as d, tests::Caso};
    use serde_json::json;

    #[test]
    fn numeros_en_letras() {
        assert_eq!(en_letras(1), "un");
        assert_eq!(en_letras(21), "veintiún");
        assert_eq!(en_letras(35), "treinta y cinco");
        assert_eq!(en_letras(100), "cien");
        assert_eq!(en_letras(115), "ciento quince");
        assert_eq!(en_letras(2026), "dos mil veintiséis");
    }

    fn resp(c: &Caso, id: i64) -> TramiteResp {
        let t = c.t(id);
        TramiteResp {
            legajo: d::legajo(&c.db, t.agente).unwrap(),
            eventos: vec![],
            archivos: vec![],
            pendientes: d::pendientes_impresion(&t).into_iter().map(String::from).collect(),
            falta_declaracion: d::falta_declaracion(&t),
            falta_disposicion: d::falta_disposicion(&t),
            tiene_respaldo: false,
            tramite: t,
        }
    }

    #[cfg(opc_formularios)]
    #[test]
    fn cuatro_formularios_en_pdf() {
        let c = Caso::nuevo();
        d::cambiar_cupo(&c.db, c.agente, "vacaciones", 2026, 15, "admin", "Ensayo").unwrap();
        for (tipo, datos) in [
            ("vacaciones", json!({"dias": 2, "periodo": "Adelanto"})),
            ("art125", json!({"dias": 2, "modalidad": "justificada"})),
            ("tardanza", json!({"retraso": 15, "destinatario": "Jefatura"})),
            ("salida", json!({})),
        ] {
            let id = c.tramite(tipo, "2026-12-10", None, 2026, datos);
            assert!(pdf(&resp(&c, id), false).is_err(), "sin aprobar no se imprime");
            c.interno(id, Some(3), None).unwrap();
            let r = resp(&c, id);
            let b = pdf(&r, false).unwrap();
            assert!(b.starts_with(b"%PDF-1.4") && b.ends_with(b"%%EOF\n"));
            let s = String::from_utf8_lossy(&b);
            assert!(s.contains("(BORRADOR)"));
            assert!(s.contains("Muestra, Ada"), "{tipo}: el nombre en la planilla");
            if tipo != "tardanza" {
                assert!(pdf(&r, true).is_err(), "{tipo}: la definitiva exige el formulario completo");
            }
        }
    }

    #[cfg(opc_formularios)]
    #[test]
    fn texto_extenso_va_al_anexo() {
        let c = Caso::nuevo();
        let id = c.tramite("tardanza", "2026-12-10", None, 2026, json!({"retraso": 8, "destinatario": "Jefatura"}));
        c.interno(id, None, None).unwrap();
        c.db.execute(
            "UPDATE opc_tramite SET motivo=? WHERE id=?",
            rusqlite::params!["<motivo> & prueba ".repeat(80), id],
        )
        .unwrap();
        let b = pdf(&resp(&c, id), true).unwrap();
        let s = String::from_utf8_lossy(&b);
        assert!(s.contains("(Ver anexo [1])") && s.contains("Anexo"), "la llamada y el anexo");
        assert!(s.contains("/Count 2"));
    }

    /// Genera los cuatro formularios en `OPC_MUESTRAS` (en blanco y completos) para revisarlos a ojo.
    #[cfg(opc_formularios)]
    #[test]
    #[ignore]
    fn muestras_para_revisar() {
        let Ok(dir) = std::env::var("OPC_MUESTRAS") else { return };
        let c = Caso::nuevo();
        d::cambiar_cupo(&c.db, c.agente, "vacaciones", 2026, 21, "admin", "Ensayo").unwrap();
        let seccion = |id: i64, k: &str, v: serde_json::Value| {
            d::registrar_seccion(&c.db, &c.t(id), "admin", k, &serde_json::from_value(v).unwrap()).unwrap();
        };
        for (tipo, datos) in [
            ("vacaciones", json!({"dias": 10, "periodo": "1° período", "fecha_peticion": "2026-12-01"})),
            ("art125", json!({"dias": 2, "modalidad": "justificada", "fecha_peticion": "2026-12-01"})),
            ("tardanza", json!({"retraso": 25, "destinatario": "Jefa de Departamento"})),
            ("salida", json!({})),
        ] {
            let fin = if tipo == "salida" || tipo == "tardanza" { "2026-12-10" } else { "2026-12-19" };
            let id = c.tramite(tipo, "2026-12-10", Some(fin), 2026, datos);
            // Recién aprobada, sin intervenciones: lo demás queda en puntos.
            c.interno(id, Some(2), None).unwrap();
            std::fs::write(format!("{dir}/{tipo}-borrador.pdf"), pdf(&resp(&c, id), false).unwrap()).unwrap();
            if tipo == "salida" {
                c.validar(id, "10:00", "11:15").unwrap();
            }
            if matches!(tipo, "vacaciones" | "art125") {
                seccion(
                    id,
                    "opinion",
                    json!({"favorable": "Sí", "causas": "No afecta el normal funcionamiento del sector.", "fecha": "2026-12-03"}),
                );
                let ctl = if tipo == "vacaciones" {
                    json!({"fecha": "2026-12-04", "anios": "12", "meses": "3", "dias": "5"})
                } else {
                    json!({"fecha": "2026-12-04", "utilizados": "1", "mes": "1", "anual": "4"})
                };
                seccion(id, "control", ctl);
            }
            c.formal(id, "concedida").unwrap();
            if matches!(tipo, "vacaciones" | "art125") {
                seccion(id, "notificacion", json!({"fecha": "2026-12-06"}));
            }
            let r = resp(&c, id);
            assert!(r.pendientes.is_empty(), "{tipo}: {:?}", r.pendientes);
            std::fs::write(format!("{dir}/{tipo}.pdf"), pdf(&r, true).unwrap()).unwrap();
        }
    }

    #[test]
    #[cfg(not(opc_formularios))]
    fn sin_planillas_no_imprime() {
        let c = Caso::nuevo();
        let id = c.tramite("tardanza", "2026-12-10", None, 2026, json!({"retraso": 8, "destinatario": "Jefatura"}));
        c.interno(id, None, None).unwrap();
        assert!(pdf(&resp(&c, id), false).unwrap_err().contains("no trae"));
    }

    #[test]
    fn reporte_en_pdf() {
        let c = Caso::nuevo();
        let id = c.tramite("otra", "2026-12-10", Some("2026-12-12"), 2026, json!({"dias": 3}));
        c.interno(id, None, None).unwrap();
        let t = crate::vacaciones::reportes::informes(&c.db, 2026, None, None).unwrap();
        let b = reporte_pdf("Reporte OPC", "Año 2026", &t);
        let s = String::from_utf8_lossy(&b);
        assert!(b.starts_with(b"%PDF") && s.contains("Saldos") && s.contains("Muestra, Ada"));
    }
}
