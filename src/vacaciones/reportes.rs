//! Reportes por año, mes y agente, y su exportación a Excel (.xlsx sin macros).

use super::dominio::{etiqueta, saldo, Regla, R};
use chrono::NaiveDate;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::io::Write;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Celda {
    Texto(String),
    Numero(i64),
    Vacia,
}

impl Celda {
    pub fn mostrar(&self) -> String {
        match self {
            Celda::Texto(s) => s.clone(),
            Celda::Numero(n) => n.to_string(),
            Celda::Vacia => "—".into(),
        }
    }
}

fn t(s: impl Into<String>) -> Celda {
    Celda::Texto(s.into())
}

fn n(v: Option<i64>) -> Celda {
    v.map(Celda::Numero).unwrap_or(Celda::Vacia)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tabla {
    pub titulo: String,
    pub cabecera: Vec<String>,
    pub filas: Vec<Vec<Celda>>,
}

fn ultimo_dia(anio: i32, mes: u32) -> NaiveDate {
    let (a, m) = if mes == 12 { (anio + 1, 1) } else { (anio, mes + 1) };
    NaiveDate::from_ymd_opt(a, m, 1).and_then(|d| d.pred_opt()).unwrap_or_default()
}

pub fn informes(db: &Connection, ejercicio: i32, mes: Option<u32>, agente: Option<i64>) -> R<Vec<Tabla>> {
    if !(1900..=2200).contains(&ejercicio) || mes.is_some_and(|m| !(1..=12).contains(&m)) {
        return Err(Regla("Revisá el año y el mes del reporte.".into()));
    }
    let inicio = NaiveDate::from_ymd_opt(ejercicio, mes.unwrap_or(1), 1).unwrap_or_default();
    let fin = ultimo_dia(ejercicio, mes.unwrap_or(12));
    let mut st = db.prepare(
        "SELECT id,apellido||', '||nombre FROM opc_legajo WHERE (?1 IS NULL OR id=?1) ORDER BY apellido,nombre",
    )?;
    let personas: Vec<(i64, String)> =
        st.query_map([agente], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    let (mut movimientos, mut balances, mut historial) = (Vec::new(), Vec::new(), Vec::new());
    for (idp, nombre) in &personas {
        let mut st = db.prepare(
            "SELECT id,tipo,inicio,fin,ejercicio,interno,formal,control,consumo FROM opc_tramite \
             WHERE agente=? AND inicio<=? AND fin>=? ORDER BY inicio,id",
        )?;
        let filas = st.query_map(params![idp, fin.to_string(), inicio.to_string()], |r| {
            let tipo: String = r.get(1)?;
            let control: String = r.get(7)?;
            Ok(vec![
                t(nombre.clone()),
                Celda::Numero(r.get(0)?),
                t(etiqueta(&tipo)),
                t(r.get::<_, String>(2)?),
                t(r.get::<_, String>(3)?),
                Celda::Numero(r.get(4)?),
                t(r.get::<_, String>(5)?),
                t(r.get::<_, String>(6)?),
                t(if tipo == "salida" { control } else { "—".into() }),
                Celda::Numero(r.get(8)?),
            ])
        })?;
        for f in filas {
            movimientos.push(f?);
        }
        for tipo in ["vacaciones", "art125"] {
            let s = saldo(db, *idp, tipo, ejercicio, 1)?;
            balances.push(vec![
                t(nombre.clone()),
                t(etiqueta(tipo)),
                t(ejercicio.to_string()),
                n(s.cupo),
                n(Some(s.usado)),
                n(s.restante),
            ]);
        }
        for m in mes.map(|m| m..=m).unwrap_or(1..=12) {
            let s = saldo(db, *idp, "salida", ejercicio, m)?;
            balances.push(vec![
                t(nombre.clone()),
                t("Salidas (minutos)"),
                t(format!("{ejercicio}-{m:02}")),
                n(s.cupo),
                n(Some(s.usado)),
                n(s.restante),
            ]);
        }
        let mut st = db.prepare(
            "SELECT tramite,instante,autor,accion,detalle FROM opc_evento \
             WHERE agente=? AND date(instante,'-3 hours') BETWEEN ? AND ? ORDER BY id",
        )?;
        let filas = st.query_map(params![idp, inicio.to_string(), fin.to_string()], |r| {
            Ok(vec![
                t(nombre.clone()),
                n(r.get(0)?),
                t(r.get::<_, String>(1)?),
                t(r.get::<_, String>(2)?),
                t(r.get::<_, String>(3)?),
                t(r.get::<_, String>(4)?),
            ])
        })?;
        for f in filas {
            historial.push(f?);
        }
    }
    let cab = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    Ok(vec![
        Tabla {
            titulo: "Trámites".into(),
            cabecera: cab(&[
                "Agente",
                "Nº",
                "Tipo",
                "Desde",
                "Hasta",
                "Imputación",
                "Interno",
                "Formal",
                "Control de salida",
                "Consumo¹",
            ]),
            filas: movimientos,
        },
        Tabla {
            titulo: "Saldos".into(),
            cabecera: cab(&["Agente", "Concepto", "Período", "Asignado", "Utilizado", "Disponible"]),
            filas: balances,
        },
        Tabla {
            titulo: "Novedades y auditoría".into(),
            cabecera: cab(&["Agente", "Trámite", "Fecha UTC", "Registrado por", "Acción", "Detalle"]),
            filas: historial,
        },
    ])
}

fn xml(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            c if (c as u32) < 32 && !matches!(c, '\n' | '\t' | '\r') => {}
            c => o.push(c),
        }
    }
    o
}

fn columna(i: usize) -> String {
    let (mut i, mut s) = (i + 1, String::new());
    while i > 0 {
        let r = (i - 1) % 26;
        s.insert(0, (b'A' + r as u8) as char);
        i = (i - 1) / 26;
    }
    s
}

/// Libro OOXML mínimo: una hoja por tabla, todo texto del usuario como cadena literal.
pub fn libro_excel(tablas: &[Tabla]) -> Result<Vec<u8>, String> {
    const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    const REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
    const OFF: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let mut tipos = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>"#,
    );
    let mut hojas = String::new();
    let mut rels = format!(r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{REL}">"#);
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut z = zip::ZipWriter::new(&mut buf);
    let op = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let err = |e: zip::result::ZipError| e.to_string();
    for (i, tabla) in tablas.iter().enumerate() {
        let k = i + 1;
        let nombre: String = tabla.titulo.chars().filter(|c| !"[]:*?/\\".contains(*c)).take(31).collect();
        hojas.push_str(&format!(r#"<sheet name="{}" sheetId="{k}" r:id="rId{k}"/>"#, xml(&nombre)));
        rels.push_str(&format!(
            r#"<Relationship Id="rId{k}" Type="{OFF}/worksheet" Target="worksheets/sheet{k}.xml"/>"#
        ));
        tipos.push_str(&format!(
            r#"<Override PartName="/xl/worksheets/sheet{k}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#
        ));
        let mut hoja = format!(r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="{NS}"><sheetData>"#);
        let cabecera: Vec<Celda> = tabla.cabecera.iter().map(|c| Celda::Texto(c.clone())).collect();
        for (fila, celdas) in std::iter::once(&cabecera).chain(tabla.filas.iter()).enumerate() {
            let r = fila + 1;
            hoja.push_str(&format!(r#"<row r="{r}">"#));
            for (col, c) in celdas.iter().enumerate() {
                let refe = format!("{}{r}", columna(col));
                match c {
                    Celda::Numero(v) => hoja.push_str(&format!(r#"<c r="{refe}"><v>{v}</v></c>"#)),
                    otra => hoja.push_str(&format!(
                        r#"<c r="{refe}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
                        xml(&otra.mostrar())
                    )),
                }
            }
            hoja.push_str("</row>");
        }
        hoja.push_str("</sheetData></worksheet>");
        z.start_file(format!("xl/worksheets/sheet{k}.xml"), op).map_err(err)?;
        z.write_all(hoja.as_bytes()).map_err(|e| e.to_string())?;
    }
    tipos.push_str("</Types>");
    rels.push_str("</Relationships>");
    let libro = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="{NS}" xmlns:r="{OFF}"><sheets>{hojas}</sheets></workbook>"#
    );
    let raiz = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{REL}"><Relationship Id="rId1" Type="{OFF}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
    );
    for (ruta, contenido) in [
        ("[Content_Types].xml", tipos),
        ("_rels/.rels", raiz),
        ("xl/workbook.xml", libro),
        ("xl/_rels/workbook.xml.rels", rels),
    ] {
        z.start_file(ruta, op).map_err(err)?;
        z.write_all(contenido.as_bytes()).map_err(|e| e.to_string())?;
    }
    z.finish().map_err(err)?;
    Ok(buf.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vacaciones::dominio::tests::Caso;
    use serde_json::json;

    #[test]
    fn registro_generico_y_reportes_excel() {
        let c = Caso::nuevo();
        let id = c.tramite("otra", "2026-12-10", Some("2026-12-12"), 2026, json!({"dias": 3}));
        c.interno(id, None, None).unwrap();
        c.formal(id, "concedida").unwrap();
        let tablas = informes(&c.db, 2026, Some(12), Some(c.agente)).unwrap();
        assert_eq!(tablas[0].filas[0].last(), Some(&Celda::Numero(3)));
        assert_eq!(informes(&c.db, 2026, None, None).unwrap()[1].filas.len(), 14);
        let bytes = libro_excel(&tablas).unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut tipos = String::new();
        std::io::Read::read_to_string(&mut z.by_name("[Content_Types].xml").unwrap(), &mut tipos).unwrap();
        assert!(tipos.contains("sheet3"));
        assert!(informes(&c.db, 2027, Some(1), None).unwrap()[0].filas.is_empty());
    }

    #[test]
    fn columnas_de_excel() {
        assert_eq!(
            (columna(0), columna(25), columna(26), columna(27)),
            ("A".into(), "Z".into(), "AA".into(), "AB".into())
        );
    }
}
