//! Reglas de personal: legajos, cupos, trámites y su circuito, salidas y adjuntos.
//! Es la traducción de `personal/dominio.py` del prototipo web, con las mismas
//! reglas y los mismos textos. Quien llama abre la transacción de escritura.

use chrono::{Datelike, NaiveDate, NaiveTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

pub type Obj = Map<String, Value>;

pub const TIPOS: [(&str, &str); 5] = [
    ("vacaciones", "Vacaciones"),
    ("art125", "Artículo 125"),
    ("salida", "Salida particular"),
    ("tardanza", "Falta de puntualidad"),
    ("otra", "Otra licencia"),
];
pub const CAMPOS_LEGAJO: [&str; 12] = [
    "apellido",
    "nombre",
    "dni",
    "nacimiento",
    "ingreso_ap",
    "ingreso_opc",
    "cargo",
    "funcion",
    "area",
    "correo",
    "telefono",
    "observaciones",
];
pub const PERIODOS: [&str; 4] = ["Adelanto", "1° período", "2° período", "3° período"];
pub const MINUTOS_MES: i64 = 600;
pub const CUPO_ART125: i64 = 6;
pub const MAX_ARCHIVO: usize = 5 * 1024 * 1024;

/// Una regla del circuito que no se cumple. El texto es para la persona.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Regla(pub String);

impl std::fmt::Display for Regla {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<rusqlite::Error> for Regla {
    fn from(e: rusqlite::Error) -> Self {
        Regla(format!("Error de la base de datos: {e}"))
    }
}

pub type R<T> = Result<T, Regla>;

fn regla<T>(texto: &str) -> R<T> {
    Err(Regla(texto.into()))
}

pub fn etiqueta(tipo: &str) -> &'static str {
    TIPOS.iter().find(|(k, _)| *k == tipo).map(|(_, v)| *v).unwrap_or("Trámite")
}

fn ahora_utc() -> String {
    Utc::now().format("%Y-%m-%dT%H:%M:%S+00:00").to_string()
}

pub fn hoy() -> NaiveDate {
    chrono::Local::now().date_naive()
}

pub fn evento(db: &Connection, agente: i64, actor: &str, accion: &str, detalle: &str, tramite: Option<i64>) -> R<()> {
    db.execute(
        "INSERT INTO opc_evento(agente,tramite,instante,autor,accion,detalle) VALUES(?,?,?,?,?,?)",
        params![agente, tramite, ahora_utc(), actor, accion, detalle],
    )?;
    Ok(())
}

pub fn fecha_iso(valor: &str) -> R<NaiveDate> {
    valor.trim().parse::<NaiveDate>().map_err(|_| Regla("Ingresá una fecha válida.".into()))
}

fn fecha_val(v: Option<&Value>) -> R<NaiveDate> {
    match v {
        Some(Value::String(s)) => fecha_iso(s),
        _ => regla("Ingresá una fecha válida."),
    }
}

/// Entero de un valor que puede venir como número o como texto.
pub fn entero(v: Option<&Value>, etiqueta: &str, minimo: i64) -> R<i64> {
    let n = match v {
        Some(Value::Number(n)) => n.as_i64(),
        Some(Value::String(s)) => s.trim().parse::<i64>().ok(),
        _ => None,
    };
    let Some(n) = n else { return Err(Regla(format!("Revisá el valor de {etiqueta}."))) };
    if n < minimo {
        return Err(Regla(format!("{etiqueta} debe ser al menos {minimo}.")));
    }
    Ok(n)
}

fn texto(o: &Obj, k: &str) -> String {
    match o.get(k) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

// ---------------------------------------------------------------- Legajos

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Legajo {
    pub id: i64,
    pub usuario: i64,
    pub apellido: String,
    pub nombre: String,
    pub dni: String,
    pub nacimiento: String,
    pub ingreso_ap: String,
    pub ingreso_opc: String,
    pub cargo: String,
    pub funcion: String,
    pub area: String,
    pub correo: String,
    pub telefono: String,
    pub observaciones: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub activo: bool,
    #[serde(default)]
    pub admin: bool,
}

impl Legajo {
    pub fn nombre_completo(&self) -> String {
        format!("{}, {}", self.apellido, self.nombre)
    }

    pub fn campo(&self, k: &str) -> &str {
        match k {
            "apellido" => &self.apellido,
            "nombre" => &self.nombre,
            "dni" => &self.dni,
            "nacimiento" => &self.nacimiento,
            "ingreso_ap" => &self.ingreso_ap,
            "ingreso_opc" => &self.ingreso_opc,
            "cargo" => &self.cargo,
            "funcion" => &self.funcion,
            "area" => &self.area,
            "correo" => &self.correo,
            "telefono" => &self.telefono,
            "observaciones" => &self.observaciones,
            _ => "",
        }
    }
}

const SELECT_LEGAJO: &str = "SELECT p.id,p.usuario,p.apellido,p.nombre,p.dni,p.nacimiento,p.ingreso_ap,p.ingreso_opc,\
     p.cargo,p.funcion,p.area,p.correo,p.telefono,p.observaciones,u.username,u.is_active,u.is_staff \
     FROM opc_legajo p JOIN auth_user u ON u.id=p.usuario";

fn fila_legajo(r: &rusqlite::Row) -> rusqlite::Result<Legajo> {
    Ok(Legajo {
        id: r.get(0)?,
        usuario: r.get(1)?,
        apellido: r.get(2)?,
        nombre: r.get(3)?,
        dni: r.get(4)?,
        nacimiento: r.get(5)?,
        ingreso_ap: r.get(6)?,
        ingreso_opc: r.get(7)?,
        cargo: r.get(8)?,
        funcion: r.get(9)?,
        area: r.get(10)?,
        correo: r.get(11)?,
        telefono: r.get(12)?,
        observaciones: r.get(13)?,
        username: r.get(14)?,
        activo: r.get(15)?,
        admin: r.get(16)?,
    })
}

pub fn legajos(db: &Connection) -> R<Vec<Legajo>> {
    let mut st = db.prepare(&format!("{SELECT_LEGAJO} ORDER BY p.apellido,p.nombre"))?;
    let v = st.query_map([], fila_legajo)?.collect::<Result<_, _>>()?;
    Ok(v)
}

pub fn legajo(db: &Connection, id: i64) -> R<Legajo> {
    db.query_row(&format!("{SELECT_LEGAJO} WHERE p.id=?"), [id], fila_legajo)
        .optional()?
        .ok_or_else(|| Regla("El registro solicitado no existe.".into()))
}

pub fn legajo_de_usuario(db: &Connection, usuario: i64) -> R<Option<Legajo>> {
    Ok(db.query_row(&format!("{SELECT_LEGAJO} WHERE p.usuario=?"), [usuario], fila_legajo).optional()?)
}

/// Comprueba los datos del formulario de legajo (lo que hacía el formulario web).
pub fn validar_datos_legajo(datos: &Obj) -> R<()> {
    for k in ["apellido", "nombre", "cargo", "funcion", "area"] {
        if texto(datos, k).trim().is_empty() {
            return Err(Regla(format!("Completá el campo {}.", nombre_campo(k))));
        }
    }
    let dni = texto(datos, "dni");
    if !(7..=8).contains(&dni.len()) || !dni.chars().all(|c| c.is_ascii_digit()) {
        return regla("El DNI tiene que tener 7 u 8 dígitos.");
    }
    for k in ["nacimiento", "ingreso_ap", "ingreso_opc"] {
        fecha_iso(&texto(datos, k)).map_err(|_| Regla(format!("Revisá la fecha de {}.", nombre_campo(k))))?;
    }
    let correo = texto(datos, "correo");
    if !correo.is_empty() && !(correo.contains('@') && correo.contains('.') && !correo.contains(' ')) {
        return regla("Revisá el correo electrónico.");
    }
    for k in CAMPOS_LEGAJO {
        let largo = if k == "observaciones" { 2400 } else { 160 };
        if texto(datos, k).chars().count() > largo {
            return Err(Regla(format!("El campo {} es demasiado largo.", nombre_campo(k))));
        }
    }
    Ok(())
}

pub fn nombre_campo(k: &str) -> &'static str {
    match k {
        "apellido" => "Apellido",
        "nombre" => "Nombre",
        "dni" => "DNI",
        "nacimiento" => "Fecha de nacimiento",
        "ingreso_ap" => "Ingreso a la Administración Pública",
        "ingreso_opc" => "Ingreso a la OPC",
        "cargo" => "Cargo",
        "funcion" => "Función",
        "area" => "Área o sector",
        "correo" => "Correo electrónico",
        "telefono" => "Teléfono",
        "observaciones" => "Observaciones administrativas",
        _ => "",
    }
}

pub fn guardar_legajo(db: &Connection, usuario: i64, datos: &Obj, actor: &str, existente: Option<i64>) -> R<i64> {
    validar_datos_legajo(datos)?;
    let valores: Vec<String> = CAMPOS_LEGAJO.iter().map(|k| texto(datos, k).trim().to_string()).collect();
    let (nac, ap, opc) = (&valores[3], &valores[4], &valores[5]);
    if opc < ap || ap < nac {
        return regla("Revisá el orden de las fechas de nacimiento e ingreso.");
    }
    let repetido: Option<i64> = db
        .query_row(
            "SELECT id FROM opc_legajo WHERE dni=? AND id<>?",
            params![valores[2], existente.unwrap_or(0)],
            |r| r.get(0),
        )
        .optional()?;
    if repetido.is_some() {
        return regla("El DNI ya pertenece a otro legajo.");
    }
    if let Some(id) = existente {
        let previo = legajo(db, id)?;
        let asignaciones: Vec<String> = CAMPOS_LEGAJO.iter().map(|k| format!("{k}=?")).collect();
        let mut args: Vec<&dyn rusqlite::ToSql> = valores.iter().map(|v| v as &dyn rusqlite::ToSql).collect();
        args.push(&id);
        db.execute(&format!("UPDATE opc_legajo SET {} WHERE id=?", asignaciones.join(", ")), args.as_slice())?;
        let cambios: Vec<&str> = CAMPOS_LEGAJO
            .iter()
            .zip(&valores)
            .filter(|(k, v)| previo.campo(k) != v.as_str())
            .map(|(k, _)| *k)
            .collect();
        let detalle = if cambios.is_empty() { "Revisión sin cambios".to_string() } else { cambios.join(", ") };
        evento(db, id, actor, "Actualización de legajo", &detalle, None)?;
        return Ok(id);
    }
    let instante = ahora_utc();
    let columnas = CAMPOS_LEGAJO.join(", ");
    let mut args: Vec<&dyn rusqlite::ToSql> = vec![&usuario];
    args.extend(valores.iter().map(|v| v as &dyn rusqlite::ToSql));
    args.push(&actor);
    args.push(&instante);
    db.execute(
        &format!(
            "INSERT INTO opc_legajo(usuario,{columnas},creado_por,creado_el) VALUES(?,{},?,?)",
            ["?"; 12].join(",")
        ),
        args.as_slice(),
    )?;
    let id = db.last_insert_rowid();
    // El alta queda en la auditoría con el mismo autor e instante que el legajo:
    // así un alta sin actividad todavía se puede eliminar (ver eliminar_legajo_vacio).
    db.execute(
        "INSERT INTO opc_evento(agente,tramite,instante,autor,accion,detalle) VALUES(?,NULL,?,?,?,?)",
        params![id, instante, actor, "Alta de usuario y legajo", "Creación del legajo individual"],
    )?;
    Ok(id)
}

pub fn eliminar_legajo_vacio(db: &Connection, agente: i64, usuario: &str) -> R<()> {
    let mut st = db.prepare(
        "SELECT e.id, e.detalle, e.tramite, e.autor, e.instante, p.creado_por, p.creado_el \
         FROM opc_evento e JOIN opc_legajo p ON p.id=e.agente \
         WHERE e.agente=? AND e.accion='Alta de usuario y legajo'",
    )?;
    type Alta = (i64, String, Option<i64>, String, String, Option<String>, Option<String>);
    let altas: Vec<Alta> = st
        .query_map([agente], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))?
        .collect::<Result<_, _>>()?;
    let mut origen: Option<i64> = None;
    if let [(id, detalle, tramite, autor, instante, creado_por, creado_el)] = &altas[..] {
        if detalle == "Creación del legajo individual"
            && tramite.is_none()
            && !autor.is_empty()
            && Some(autor) == creado_por.as_ref()
            && !instante.is_empty()
            && Some(instante) == creado_el.as_ref()
        {
            origen = Some(*id);
        }
    }
    let existe = |sql: &str, args: &[&dyn rusqlite::ToSql]| -> R<bool> { Ok(db.query_row(sql, args, |r| r.get(0))?) };
    let mut motivos = Vec::new();
    if existe("SELECT EXISTS(SELECT 1 FROM opc_tramite WHERE agente=?)", &[&agente])? {
        motivos.push("trámites");
    }
    if existe("SELECT EXISTS(SELECT 1 FROM opc_archivo WHERE agente=?)", &[&agente])? {
        motivos.push("documentos");
    }
    if existe("SELECT EXISTS(SELECT 1 FROM opc_cupo WHERE agente=?)", &[&agente])? {
        motivos.push("cupos");
    }
    if existe("SELECT EXISTS(SELECT 1 FROM opc_evento WHERE agente=? AND id IS NOT ?)", &[&agente, &origen])? {
        motivos.push("historial");
    }
    if existe(
        "SELECT EXISTS(SELECT 1 FROM opc_evento WHERE agente<>?1 AND autor=?2) \
         OR EXISTS(SELECT 1 FROM opc_legajo WHERE creado_por=?2 AND id<>?1)",
        &[&agente, &usuario],
    )? {
        motivos.push("actividad administrativa en otros legajos");
    }
    if !motivos.is_empty() {
        return Err(Regla(format!("La cuenta registra {}. Únicamente se permite la baja lógica.", motivos.join(", "))));
    }
    if let Some(o) = origen {
        db.execute("DELETE FROM opc_evento WHERE id=?", [o])?;
    }
    db.execute("DELETE FROM opc_legajo WHERE id=?", [agente])?;
    Ok(())
}

// ---------------------------------------------------------------- Cupos y saldos

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Saldo {
    pub cupo: Option<i64>,
    pub usado: i64,
    pub restante: Option<i64>,
}

pub fn saldo(db: &Connection, agente: i64, tipo: &str, ejercicio: i32, mes: u32) -> R<Saldo> {
    let (cupo, usado): (Option<i64>, i64) = if tipo == "salida" {
        let periodo = format!("{ejercicio:04}-{mes:02}");
        let usado = db.query_row(
            "SELECT COALESCE(SUM(consumo),0) FROM opc_tramite WHERE agente=? AND tipo=? AND substr(inicio,1,7)=?",
            params![agente, tipo, periodo],
            |r| r.get(0),
        )?;
        (Some(MINUTOS_MES), usado)
    } else {
        let cargado: Option<i64> = db
            .query_row(
                "SELECT cantidad FROM opc_cupo WHERE agente=? AND tipo=? AND ejercicio=?",
                params![agente, tipo, ejercicio],
                |r| r.get(0),
            )
            .optional()?;
        let cupo = cargado.or(if tipo == "art125" { Some(CUPO_ART125) } else { None });
        let usado = db.query_row(
            "SELECT COALESCE(SUM(consumo),0) FROM opc_tramite WHERE agente=? AND tipo=? AND ejercicio=?",
            params![agente, tipo, ejercicio],
            |r| r.get(0),
        )?;
        (cupo, usado)
    };
    Ok(Saldo { cupo, usado, restante: cupo.map(|c| c - usado) })
}

pub fn cambiar_cupo(
    db: &Connection,
    agente: i64,
    tipo: &str,
    ejercicio: i32,
    cantidad: i64,
    actor: &str,
    motivo: &str,
) -> R<()> {
    if !matches!(tipo, "vacaciones" | "art125") || motivo.trim().is_empty() {
        return regla("Indicá el cupo y el motivo de la carga.");
    }
    if cantidad < 0 {
        return regla("Cupo debe ser al menos 0.");
    }
    let anterior = saldo(db, agente, tipo, ejercicio, 1)?;
    if cantidad < anterior.usado {
        return regla("El cupo no puede quedar por debajo del consumo ya registrado.");
    }
    db.execute(
        "INSERT INTO opc_cupo VALUES(?,?,?,?) ON CONFLICT(agente,ejercicio,tipo) DO UPDATE SET cantidad=excluded.cantidad",
        params![agente, ejercicio, tipo, cantidad],
    )?;
    let previo = anterior.cupo.map(|c| c.to_string()).unwrap_or_else(|| "None".into());
    evento(
        db,
        agente,
        actor,
        "Cambio de cupo",
        &format!("{} {ejercicio}: {previo} → {cantidad}. {motivo}", etiqueta(tipo)),
        None,
    )
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Cupo {
    pub ejercicio: i64,
    pub tipo: String,
    pub cantidad: i64,
}

pub fn cupos(db: &Connection, agente: i64) -> R<Vec<Cupo>> {
    let mut st =
        db.prepare("SELECT ejercicio,tipo,cantidad FROM opc_cupo WHERE agente=? ORDER BY ejercicio DESC,tipo")?;
    let v = st
        .query_map([agente], |r| Ok(Cupo { ejercicio: r.get(0)?, tipo: r.get(1)?, cantidad: r.get(2)? }))?
        .collect::<Result<_, _>>()?;
    Ok(v)
}

// ---------------------------------------------------------------- Trámites

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Tramite {
    pub id: i64,
    pub agente: i64,
    pub tipo: String,
    pub inicio: String,
    pub fin: String,
    pub ejercicio: i64,
    pub motivo: String,
    pub detalle: Obj,
    pub interno: String,
    pub formal: String,
    pub consumo: i64,
    pub control: String,
    pub firma: String,
    pub constancia: String,
    pub impresion: Obj,
    pub efectivo: Obj,
    pub resolucion: Obj,
    #[serde(default)]
    pub persona: String,
}

fn obj(s: String) -> Obj {
    serde_json::from_str::<Obj>(&s).unwrap_or_default()
}

const SELECT_TRAMITE: &str =
    "SELECT t.id,t.agente,t.tipo,t.inicio,t.fin,t.ejercicio,t.motivo,t.detalle,t.interno,t.formal,\
     t.consumo,t.control,t.firma,t.constancia,t.impresion,t.efectivo,t.resolucion,p.apellido||', '||p.nombre \
     FROM opc_tramite t JOIN opc_legajo p ON p.id=t.agente";

fn fila_tramite(r: &rusqlite::Row) -> rusqlite::Result<Tramite> {
    Ok(Tramite {
        id: r.get(0)?,
        agente: r.get(1)?,
        tipo: r.get(2)?,
        inicio: r.get(3)?,
        fin: r.get(4)?,
        ejercicio: r.get(5)?,
        motivo: r.get(6)?,
        detalle: obj(r.get(7)?),
        interno: r.get(8)?,
        formal: r.get(9)?,
        consumo: r.get(10)?,
        control: r.get(11)?,
        firma: r.get(12)?,
        constancia: r.get(13)?,
        impresion: obj(r.get(14)?),
        efectivo: obj(r.get(15)?),
        resolucion: obj(r.get(16)?),
        persona: r.get(17)?,
    })
}

pub fn cargar_tramite(db: &Connection, id: i64) -> R<Tramite> {
    db.query_row(&format!("{SELECT_TRAMITE} WHERE t.id=?"), [id], fila_tramite)
        .optional()?
        .ok_or_else(|| Regla("El registro solicitado no existe.".into()))
}

/// Trámites de un agente, o de todos (más nuevos primero).
pub fn tramites(db: &Connection, agente: Option<i64>) -> R<Vec<Tramite>> {
    let mut st = db.prepare(&format!("{SELECT_TRAMITE} WHERE (?1 IS NULL OR t.agente=?1) ORDER BY t.id DESC"))?;
    let v = st.query_map([agente], fila_tramite)?.collect::<Result<_, _>>()?;
    Ok(v)
}

fn json_texto(o: &Obj) -> String {
    serde_json::to_string(o).unwrap_or_else(|_| "{}".into())
}

#[allow(clippy::too_many_arguments)]
pub fn crear_tramite(
    db: &Connection,
    agente: i64,
    tipo: &str,
    inicio: &str,
    fin: &str,
    ejercicio: Option<i64>,
    motivo: &str,
    mut detalle: Obj,
    actor: &str,
) -> R<i64> {
    if !TIPOS.iter().any(|(k, _)| *k == tipo) {
        return regla("Tipo de trámite desconocido.");
    }
    let inicio = fecha_iso(inicio)?;
    let mut fin = if fin.trim().is_empty() { inicio } else { fecha_iso(fin)? };
    if fin < inicio {
        return regla("La fecha de fin debe ser igual o posterior al inicio.");
    }
    if matches!(tipo, "salida" | "tardanza") {
        fin = inicio;
    }
    if matches!(tipo, "vacaciones" | "art125" | "otra") {
        let d = entero(detalle.get("dias"), "Días solicitados", 1)?;
        detalle.insert("dias".into(), json!(d));
    }
    if tipo == "vacaciones" && !PERIODOS.contains(&texto(&detalle, "periodo").as_str()) {
        return regla("Seleccioná el período de vacaciones.");
    }
    if tipo == "tardanza" {
        let r = entero(detalle.get("retraso"), "Minutos de retraso", 1)?;
        detalle.insert("retraso".into(), json!(r));
    }
    if matches!(tipo, "tardanza" | "salida" | "otra") && motivo.trim().is_empty() {
        return regla("Indicá el motivo o tipo de licencia.");
    }
    if motivo.chars().count() > 2400 {
        return regla("El motivo es demasiado largo.");
    }
    let ejercicio = if tipo != "vacaciones" {
        inicio.year() as i64
    } else {
        entero(ejercicio.map(|e| json!(e)).as_ref(), "Año de actividad", 1)?
    };
    db.execute(
        "INSERT INTO opc_tramite(agente,tipo,inicio,fin,ejercicio,motivo,detalle) VALUES(?,?,?,?,?,?,?)",
        params![agente, tipo, inicio.to_string(), fin.to_string(), ejercicio, motivo, json_texto(&detalle)],
    )?;
    let id = db.last_insert_rowid();
    evento(db, agente, actor, "Presentación", etiqueta(tipo), Some(id))?;
    Ok(id)
}

#[allow(clippy::too_many_arguments)]
pub fn aprobar_interno(
    db: &Connection,
    t: &Tramite,
    actor: &str,
    lugar: &str,
    unidades: Option<i64>,
    antiguedad: &str,
    nota: &str,
    ejercicio_art: Option<i64>,
) -> R<()> {
    if t.interno != "pendiente" || lugar.trim().is_empty() {
        return regla("La solicitud debe estar pendiente y tener lugar de emisión.");
    }
    let mut ejercicio = t.ejercicio;
    if t.tipo == "art125" {
        if let Some(e) = ejercicio_art {
            ejercicio = entero(Some(&json!(e)), "Año de imputación", 1)?;
        }
    }
    let p = legajo(db, t.agente)?;
    let mut imp = Obj::new();
    for (k, v) in
        [("apellido", &p.apellido), ("nombre", &p.nombre), ("dni", &p.dni), ("cargo", &p.cargo), ("area", &p.area)]
    {
        imp.insert(k.into(), json!(v));
    }
    imp.insert("lugar".into(), json!(lugar));
    imp.insert("emitido".into(), json!(hoy().to_string()));
    imp.insert("antiguedad".into(), json!(antiguedad));
    imp.insert("nota".into(), json!(nota));
    if matches!(t.tipo.as_str(), "vacaciones" | "art125") {
        let b = saldo(db, t.agente, &t.tipo, ejercicio as i32, 1)?;
        let Some(cupo) = b.cupo else { return regla("Primero cargá el cupo de vacaciones del año de actividad.") };
        imp.insert("cupo".into(), json!(cupo));
        imp.insert("usado".into(), json!(b.usado));
        imp.insert("restante".into(), json!(b.restante));
        let u = if t.tipo == "art125" {
            entero(unidades.map(|u| json!(u)).as_ref(), "Unidades de prueba", 1)?
        } else {
            entero(t.detalle.get("dias"), "Días solicitados", 1)?
        };
        imp.insert("unidades".into(), json!(u));
    }
    db.execute(
        "UPDATE opc_tramite SET interno='aprobado', impresion=?, ejercicio=? WHERE id=?",
        params![json_texto(&imp), ejercicio, t.id],
    )?;
    evento(db, t.agente, actor, "Aprobación interna", &format!("Preparación del formulario. {nota}"), Some(t.id))
}

pub fn rechazar_interno(db: &Connection, t: &Tramite, actor: &str, motivo: &str) -> R<()> {
    if t.interno != "pendiente" || motivo.trim().is_empty() {
        return regla("El rechazo requiere una solicitud pendiente y un motivo.");
    }
    db.execute("UPDATE opc_tramite SET interno='rechazado' WHERE id=?", [t.id])?;
    evento(db, t.agente, actor, "Rechazo interno", motivo, Some(t.id))
}

pub fn aprobado(t: &Tramite) -> R<()> {
    if t.interno != "aprobado" {
        return regla("Se requiere la aprobación interna de la solicitud.");
    }
    Ok(())
}

pub fn registrar_firma(db: &Connection, t: &Tramite, actor: &str, fecha: &str, referencia: &str) -> R<()> {
    aprobado(t)?;
    if !t.firma.is_empty() || referencia.trim().is_empty() {
        return regla("Revisá la firma existente y la referencia del documento físico.");
    }
    db.execute(
        "UPDATE opc_tramite SET firma=?,constancia=? WHERE id=?",
        params![fecha_iso(fecha)?.to_string(), referencia, t.id],
    )?;
    evento(db, t.agente, actor, "Documento físico firmado", referencia, Some(t.id))
}

pub fn datos_disposicion(numero: &str, anio: &str) -> R<Obj> {
    let (numero, anio) = (numero.trim(), anio.trim());
    if numero.is_empty() || !numero.chars().all(|c| c.is_ascii_digit()) {
        return regla("Ingresá el número de disposición.");
    }
    if !(anio.len() == 4 && anio.chars().all(|c| c.is_ascii_digit()) && anio.parse::<i64>().unwrap_or(0) >= 1000) {
        return regla("Ingresá el año de disposición con cuatro cifras.");
    }
    let mut o = Obj::new();
    o.insert("numero_disposicion".into(), json!(numero));
    o.insert("anio_disposicion".into(), json!(anio.parse::<i64>().unwrap_or(0)));
    o.insert("referencia".into(), json!(format!("{numero} / {anio}")));
    Ok(o)
}

fn tiene(o: &Obj, k: &str) -> bool {
    match o.get(k) {
        None | Some(Value::Null) => false,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Number(n)) => n.as_i64() != Some(0),
        Some(_) => true,
    }
}

pub fn falta_disposicion(t: &Tramite) -> bool {
    matches!(t.tipo.as_str(), "vacaciones" | "art125")
        && t.formal != "pendiente"
        && !(tiene(&t.resolucion, "numero_disposicion") && tiene(&t.resolucion, "anio_disposicion"))
}

pub fn completar_disposicion(db: &Connection, t: &Tramite, actor: &str, numero: &str, anio: &str) -> R<()> {
    if !falta_disposicion(t) {
        return regla("Esta resolución no requiere completar la disposición.");
    }
    let mut datos = t.resolucion.clone();
    datos.insert("referencia_anterior".into(), json!(texto(&t.resolucion, "referencia")));
    datos.extend(datos_disposicion(numero, anio)?);
    db.execute("UPDATE opc_tramite SET resolucion=? WHERE id=?", params![json_texto(&datos), t.id])?;
    evento(db, t.agente, actor, "Disposición completada", &texto(&datos, "referencia"), Some(t.id))
}

#[allow(clippy::too_many_arguments)]
pub fn resolver(
    db: &Connection,
    t: &Tramite,
    actor: &str,
    decision: &str,
    autoridad: &str,
    referencia: &str,
    fecha: &str,
    numero_disposicion: &str,
    anio_disposicion: &str,
) -> R<()> {
    aprobado(t)?;
    if !matches!(decision, "concedida" | "denegada") || t.formal != "pendiente" {
        return regla("Revisá la decisión y el estado formal actual.");
    }
    let licencia = matches!(t.tipo.as_str(), "vacaciones" | "art125");
    let mut disposicion = Obj::new();
    let mut referencia = referencia.to_string();
    if licencia {
        disposicion = datos_disposicion(numero_disposicion, anio_disposicion)?;
        referencia = texto(&disposicion, "referencia");
    }
    if autoridad.trim().is_empty() || referencia.trim().is_empty() {
        return regla("Indicá la autoridad interviniente y la referencia formal.");
    }
    let fecha = fecha_iso(fecha)?;
    let mut consumo = t.consumo;
    if decision == "concedida" && licencia {
        consumo = entero(t.impresion.get("unidades"), "Unidades", 0)?;
        let disponible = saldo(db, t.agente, &t.tipo, t.ejercicio as i32, 1)?.restante;
        if disponible.is_none_or(|d| consumo > d) {
            return regla("Saldo insuficiente. Revisá el cupo o la imputación antes de conceder.");
        }
    }
    if decision == "concedida" && t.tipo == "otra" {
        consumo = entero(t.detalle.get("dias"), "Días solicitados", 0)?;
    }
    let mut datos = Obj::new();
    datos.insert("autoridad".into(), json!(autoridad));
    datos.insert("referencia".into(), json!(referencia));
    datos.insert("fecha".into(), json!(fecha.to_string()));
    datos.extend(disposicion);
    db.execute(
        "UPDATE opc_tramite SET formal=?, consumo=?, resolucion=? WHERE id=?",
        params![decision, consumo, json_texto(&datos), t.id],
    )?;
    evento(
        db,
        t.agente,
        actor,
        &format!("Resolución formal {decision}"),
        &format!("{autoridad} · {referencia} · {fecha}"),
        Some(t.id),
    )
}

pub fn falta_declaracion(t: &Tramite) -> bool {
    match t.tipo.as_str() {
        "art125" => {
            t.motivo.trim().is_empty()
                || !matches!(texto(&t.detalle, "modalidad").as_str(), "concedida" | "justificada")
        }
        "tardanza" => !tiene(&t.detalle, "destinatario"),
        _ => false,
    }
}

/// Intervenciones del formulario: declaración del agente (transcripta), informe
/// del jefe (`opinion`), control de licencias (`control`) y `notificacion`.
pub fn registrar_seccion(db: &Connection, t: &Tramite, actor: &str, seccion: &str, datos: &Obj) -> R<()> {
    aprobado(t)?;
    if seccion == "declaracion" {
        if !falta_declaracion(t) {
            return regla("La declaración del agente ya está completa.");
        }
        let mut detalle = t.detalle.clone();
        for campo in ["destinatario", "modalidad"] {
            if let Some(v) = datos.get(campo) {
                detalle.insert(campo.into(), v.clone());
            }
        }
        let motivo =
            datos.get("motivo").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| t.motivo.clone());
        db.execute(
            "UPDATE opc_tramite SET detalle=?, motivo=? WHERE id=?",
            params![json_texto(&detalle), motivo, t.id],
        )?;
    } else {
        if !matches!(t.tipo.as_str(), "vacaciones" | "art125")
            || !matches!(seccion, "opinion" | "control" | "notificacion")
        {
            return regla("Esta intervención no corresponde al formulario.");
        }
        if seccion == "notificacion" && t.formal == "pendiente" {
            return regla("Registrá la resolución efectiva antes de notificarla.");
        }
        let mut impresion = t.impresion.clone();
        if impresion.contains_key(seccion) {
            return regla("La intervención ya está registrada.");
        }
        let mut d = datos.clone();
        d.insert("fecha".into(), json!(fecha_val(datos.get("fecha"))?.to_string()));
        impresion.insert(seccion.into(), Value::Object(d));
        db.execute("UPDATE opc_tramite SET impresion=? WHERE id=?", params![json_texto(&impresion), t.id])?;
    }
    evento(db, t.agente, actor, &format!("Formulario · {seccion}"), "Datos incorporados al formulario", Some(t.id))
}

pub fn pendientes_impresion(t: &Tramite) -> Vec<&'static str> {
    let mut faltan = Vec::new();
    if falta_declaracion(t) {
        faltan.push("declaración del agente");
    }
    if t.tipo == "salida" {
        if t.formal != "concedida" {
            faltan.push(if t.formal == "pendiente" { "autorización formal de salida" } else { "salida denegada" });
        }
        if t.control != "validado" {
            faltan.push("control de salida, regreso y fichaje");
        }
    }
    if matches!(t.tipo.as_str(), "vacaciones" | "art125") {
        for (clave, nombre) in [
            ("opinion", "informe del jefe directo"),
            ("control", "control de licencias"),
            ("notificacion", "notificación efectiva"),
        ] {
            if !t.impresion.contains_key(clave) {
                faltan.push(nombre);
            }
        }
        if t.formal == "pendiente" {
            faltan.push("resolución formal");
        }
    }
    if falta_disposicion(t) {
        faltan.push("número y año de disposición");
    }
    faltan
}

fn minuto(hora: &str) -> R<i64> {
    let h = hora.trim();
    let t = NaiveTime::parse_from_str(h, "%H:%M")
        .or_else(|_| NaiveTime::parse_from_str(h, "%H:%M:%S"))
        .map_err(|_| Regla("Indicá las horas efectivas de salida y regreso.".into()))?;
    Ok(t.hour_min())
}

trait HoraMinuto {
    fn hour_min(&self) -> i64;
}

impl HoraMinuto for NaiveTime {
    fn hour_min(&self) -> i64 {
        use chrono::Timelike;
        self.hour() as i64 * 60 + self.minute() as i64
    }
}

pub fn validar_salida(
    db: &Connection,
    t: &Tramite,
    actor: &str,
    salida: &str,
    regreso: &str,
    ficho: &str,
    responsable: &str,
) -> R<String> {
    aprobado(t)?;
    if t.tipo != "salida" || t.control == "validado" || responsable.trim().is_empty() {
        return regla("La validación requiere una salida sin computar y un responsable.");
    }
    let duracion = minuto(regreso)? - minuto(salida)?;
    if duracion <= 0 {
        return regla("El regreso debe ser posterior a la salida en la jornada registrada.");
    }
    if !matches!(ficho, "Sí" | "No") {
        return regla("Indicá si el agente fichó.");
    }
    let fecha = fecha_iso(&t.inicio)?;
    let disponible = saldo(db, t.agente, "salida", fecha.year(), fecha.month())?.restante.unwrap_or(0);
    let estado = if duracion <= disponible { "validado" } else { "revision" };
    let corta = |s: &str| s.trim().chars().take(5).collect::<String>();
    let mut datos = Obj::new();
    datos.insert("salida".into(), json!(corta(salida)));
    datos.insert("regreso".into(), json!(corta(regreso)));
    datos.insert("ficho".into(), json!(ficho));
    datos.insert("responsable".into(), json!(responsable));
    db.execute(
        "UPDATE opc_tramite SET control=?,consumo=?,efectivo=? WHERE id=?",
        params![estado, if estado == "validado" { duracion } else { 0 }, json_texto(&datos), t.id],
    )?;
    evento(
        db,
        t.agente,
        actor,
        if estado == "validado" { "Salida validada" } else { "Exceso pendiente de revisión" },
        &format!(
            "{}–{} · {duracion} min · saldo previo {disponible} min · {responsable}",
            corta(salida),
            corta(regreso)
        ),
        Some(t.id),
    )?;
    Ok(estado.into())
}

// ---------------------------------------------------------------- Archivos

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Archivo {
    pub id: i64,
    pub clase: String,
    pub nombre: String,
    pub bytes: i64,
}

pub fn tipo_archivo(data: &[u8]) -> Option<&'static str> {
    [(&b"%PDF-"[..], "application/pdf"), (&b"\xff\xd8\xff"[..], "image/jpeg"), (&b"\x89PNG\r\n\x1a\n"[..], "image/png")]
        .iter()
        .find(|(firma, _)| data.starts_with(firma))
        .map(|(_, m)| *m)
}

#[allow(clippy::too_many_arguments)]
pub fn adjuntar(
    db: &Connection,
    agente: i64,
    tramite: Option<i64>,
    clase: &str,
    nombre: &str,
    data: &[u8],
    actor: &str,
) -> R<()> {
    if data.is_empty() || data.len() > MAX_ARCHIVO {
        return regla("El archivo debe pesar entre 1 byte y 5 MiB.");
    }
    let Some(mime) = tipo_archivo(data) else { return regla("Se admiten archivos PDF, JPEG y PNG.") };
    if let Some(id) = tramite {
        let t = cargar_tramite(db, id)?;
        if t.agente != agente || (clase == "firmado" && t.firma.is_empty()) {
            return regla("Registrá primero el documento firmado en el trámite correcto.");
        }
    }
    let nombre: String = nombre.replace('\\', "/").rsplit('/').next().unwrap_or("archivo").chars().take(150).collect();
    db.execute(
        "INSERT INTO opc_archivo(agente,tramite,clase,nombre,mime,contenido) VALUES(?,?,?,?,?,?)",
        params![agente, tramite, clase, nombre, mime, data],
    )?;
    evento(db, agente, actor, "Archivo incorporado", &format!("{clase}: {nombre}"), tramite)
}

pub fn archivos(db: &Connection, agente: i64, tramite: Option<i64>) -> R<Vec<Archivo>> {
    let mut st = db.prepare(
        "SELECT id,clase,nombre,length(contenido) FROM opc_archivo WHERE agente=?1 AND \
         ((?2 IS NULL AND tramite IS NULL) OR tramite=?2) ORDER BY id",
    )?;
    let v = st
        .query_map(params![agente, tramite], |r| {
            Ok(Archivo { id: r.get(0)?, clase: r.get(1)?, nombre: r.get(2)?, bytes: r.get(3)? })
        })?
        .collect::<Result<_, _>>()?;
    Ok(v)
}

/// (agente, nombre, contenido) de un archivo.
pub fn contenido_archivo(db: &Connection, id: i64) -> R<(i64, String, Vec<u8>)> {
    db.query_row("SELECT agente,nombre,contenido FROM opc_archivo WHERE id=?", [id], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
    })
    .optional()?
    .ok_or_else(|| Regla("El registro solicitado no existe.".into()))
}

// ---------------------------------------------------------------- Auditoría

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Evento {
    pub id: i64,
    pub agente: i64,
    pub tramite: Option<i64>,
    pub instante: String,
    pub autor: String,
    pub accion: String,
    pub detalle: String,
    pub persona: String,
}

pub fn eventos(db: &Connection, agente: Option<i64>, tramite: Option<i64>, limite: Option<i64>) -> R<Vec<Evento>> {
    let mut st = db.prepare(
        "SELECT e.id,e.agente,e.tramite,e.instante,e.autor,e.accion,e.detalle,p.apellido||', '||p.nombre \
         FROM opc_evento e JOIN opc_legajo p ON p.id=e.agente \
         WHERE (?1 IS NULL OR e.agente=?1) AND (?2 IS NULL OR e.tramite=?2) ORDER BY e.id DESC LIMIT ?3",
    )?;
    let v = st
        .query_map(params![agente, tramite, limite.unwrap_or(-1)], |r| {
            Ok(Evento {
                id: r.get(0)?,
                agente: r.get(1)?,
                tramite: r.get(2)?,
                instante: r.get(3)?,
                autor: r.get(4)?,
                accion: r.get(5)?,
                detalle: r.get(6)?,
                persona: r.get(7)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(v)
}

// ---------------------------------------------------------------- Pruebas

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::vacaciones::db;

    pub fn alta_prueba(c: &Connection, usuario: i64) -> i64 {
        c.execute(
            "INSERT INTO auth_user(id,password,is_superuser,username,last_name,email,is_staff,is_active,date_joined,first_name) \
             VALUES(?,'!',0,?,'','',0,1,'2026-01-01','')",
            params![usuario, format!("u{usuario}")],
        )
        .unwrap();
        let datos: Obj = serde_json::from_value(json!({
            "apellido": "Muestra", "nombre": "Ada", "dni": (99000000 + usuario).to_string(),
            "nacimiento": "1990-01-01", "ingreso_ap": "2014-01-01", "ingreso_opc": "2019-01-01",
            "cargo": "Prueba", "funcion": "Ensayo", "area": "Ficticia", "correo": "ada@example.invalid",
            "telefono": "", "observaciones": ""
        }))
        .unwrap();
        guardar_legajo(c, usuario, &datos, "admin.demo", None).unwrap()
    }

    pub struct Caso {
        pub db: Connection,
        pub agente: i64,
    }

    impl Caso {
        pub fn nuevo() -> Caso {
            let db = db::en_memoria();
            let agente = alta_prueba(&db, 1);
            Caso { db, agente }
        }

        pub fn tramite(&self, tipo: &str, fecha: &str, fin: Option<&str>, year: i64, detalle: Value) -> i64 {
            crear_tramite(
                &self.db,
                self.agente,
                tipo,
                fecha,
                fin.unwrap_or(fecha),
                Some(year),
                "Motivo ficticio",
                serde_json::from_value(detalle).unwrap(),
                "agente.demo",
            )
            .unwrap()
        }

        pub fn t(&self, id: i64) -> Tramite {
            cargar_tramite(&self.db, id).unwrap()
        }

        pub fn interno(&self, id: i64, unidades: Option<i64>, ejercicio_art: Option<i64>) -> R<()> {
            aprobar_interno(&self.db, &self.t(id), "admin.demo", "Rawson", unidades, "", "", ejercicio_art)
        }

        pub fn formal(&self, id: i64, decision: &str) -> R<()> {
            resolver(
                &self.db,
                &self.t(id),
                "admin.demo",
                decision,
                "Autoridad ficticia",
                "DEMO-01",
                "2026-12-10",
                "125",
                "2024",
            )
        }

        pub fn validar(&self, id: i64, salida: &str, regreso: &str) -> R<String> {
            validar_salida(&self.db, &self.t(id), "admin.demo", salida, regreso, "Sí", "Control ficticio")
        }

        pub fn saldo(&self, tipo: &str, year: i32, mes: u32) -> Option<i64> {
            saldo(&self.db, self.agente, tipo, year, mes).unwrap().restante
        }
    }

    #[test]
    fn vacaciones_requieren_asignacion_manual() {
        let c = Caso::nuevo();
        let id = c.tramite("vacaciones", "2026-12-10", None, 2026, json!({"dias": 3, "periodo": "1° período"}));
        assert!(c.interno(id, None, None).unwrap_err().0.contains("cupo"));
        assert_eq!(c.saldo("vacaciones", 2026, 12), None);
    }

    #[test]
    fn cupo_rechazo_y_anio_de_actividad() {
        let c = Caso::nuevo();
        cambiar_cupo(&c.db, c.agente, "vacaciones", 2025, 8, "admin", "Carga ficticia").unwrap();
        let id = c.tramite("vacaciones", "2026-12-10", None, 2025, json!({"dias": 2, "periodo": "2° período"}));
        c.interno(id, None, None).unwrap();
        assert_eq!(c.saldo("vacaciones", 2025, 12), Some(8));
        c.formal(id, "concedida").unwrap();
        assert_eq!(c.saldo("vacaciones", 2025, 12), Some(6));
        assert!(c.formal(id, "concedida").is_err());
        assert!(cambiar_cupo(&c.db, c.agente, "vacaciones", 2025, 1, "admin", "Ensayo").is_err());
    }

    #[test]
    fn resolucion_denegada_no_consume() {
        let c = Caso::nuevo();
        let id = c.tramite("art125", "2026-12-10", None, 2026, json!({"dias": 2}));
        c.interno(id, Some(2), None).unwrap();
        c.formal(id, "denegada").unwrap();
        assert_eq!(c.saldo("art125", 2026, 12), Some(6));
    }

    #[test]
    fn art125_imputacion_explicita_distinta_de_dias() {
        let c = Caso::nuevo();
        let id = c.tramite("art125", "2026-12-10", Some("2026-12-13"), 2026, json!({"dias": 4}));
        assert!(c.interno(id, None, None).is_err());
        c.interno(id, Some(2), None).unwrap();
        c.formal(id, "concedida").unwrap();
        assert_eq!(c.saldo("art125", 2026, 12), Some(4));
        assert_eq!(c.saldo("art125", 2027, 12), Some(6));
        assert_eq!(c.t(id).detalle["dias"], json!(4));
    }

    #[test]
    fn art125_cupo_y_ejercicio_configurables() {
        let c = Caso::nuevo();
        cambiar_cupo(&c.db, c.agente, "art125", 2027, 10, "admin", "Ensayo").unwrap();
        let id = c.tramite("art125", "2026-12-31", Some("2027-01-02"), 2026, json!({"dias": 3}));
        c.interno(id, Some(3), Some(2027)).unwrap();
        c.formal(id, "concedida").unwrap();
        assert_eq!(c.saldo("art125", 2027, 12), Some(7));
        assert_eq!(c.saldo("art125", 2026, 12), Some(6));
    }

    #[test]
    fn dos_aprobaciones_no_reservan_doble_saldo() {
        let c = Caso::nuevo();
        for n in 0..2 {
            let id = c.tramite("art125", "2026-12-10", None, 2026, json!({"dias": 3}));
            c.interno(id, Some(4), None).unwrap();
            if n == 0 {
                c.formal(id, "concedida").unwrap();
            } else {
                assert!(c.formal(id, "concedida").is_err());
            }
        }
        assert_eq!(c.saldo("art125", 2026, 12), Some(2));
    }

    #[test]
    fn salida_efectiva_y_cambio_de_mes() {
        let c = Caso::nuevo();
        let id = c.tramite("salida", "2026-12-10", None, 2026, json!({}));
        c.interno(id, None, None).unwrap();
        assert_eq!(c.saldo("salida", 2026, 12), Some(600));
        assert_eq!(c.validar(id, "08:00", "09:15").unwrap(), "validado");
        assert_eq!(c.saldo("salida", 2026, 12), Some(525));
        assert_eq!(c.saldo("salida", 2027, 1), Some(600));
        assert_eq!(c.t(id).consumo, 75);
    }

    #[test]
    fn exceso_no_descuenta_y_se_puede_corregir() {
        let c = Caso::nuevo();
        let id = c.tramite("salida", "2026-12-10", None, 2026, json!({}));
        c.interno(id, None, None).unwrap();
        assert_eq!(c.validar(id, "07:20", "18:00").unwrap(), "revision");
        assert_eq!(c.saldo("salida", 2026, 12), Some(600));
        assert_eq!(c.validar(id, "07:20", "08:00").unwrap(), "validado");
        assert!(c.validar(id, "08:00", "09:15").is_err());
        let acciones: Vec<String> =
            eventos(&c.db, None, Some(id), None).unwrap().into_iter().map(|e| e.accion).collect();
        assert!(acciones.contains(&"Exceso pendiente de revisión".to_string()));
        assert_eq!(c.saldo("salida", 2026, 12), Some(560));
    }

    #[test]
    fn duracion_invalida_sin_mutacion() {
        let c = Caso::nuevo();
        let id = c.tramite("salida", "2026-12-10", None, 2026, json!({}));
        c.interno(id, None, None).unwrap();
        for fin in ["07:59", "08:00"] {
            assert!(c.validar(id, "08:00", fin).is_err());
        }
        assert_eq!(c.t(id).control, "pendiente");
    }

    #[test]
    fn tardanza_independiente() {
        let c = Caso::nuevo();
        let id = c.tramite("tardanza", "2026-12-10", None, 2026, json!({"retraso": 24}));
        c.interno(id, None, None).unwrap();
        c.formal(id, "concedida").unwrap();
        assert_eq!(c.saldo("salida", 2026, 12), Some(600));
        assert_eq!(c.t(id).detalle["retraso"], json!(24));
    }

    #[test]
    fn rechazo_interno_impide_generacion_y_firma() {
        let c = Caso::nuevo();
        let id = c.tramite("salida", "2026-12-10", None, 2026, json!({}));
        rechazar_interno(&c.db, &c.t(id), "admin", "No corresponde").unwrap();
        assert!(c.interno(id, None, None).is_err());
        assert!(registrar_firma(&c.db, &c.t(id), "admin", "2026-12-10", "Documento").is_err());
        assert_eq!(c.t(id).formal, "pendiente");
    }

    #[test]
    fn instantanea_y_etapas_independientes() {
        let c = Caso::nuevo();
        let id = c.tramite("salida", "2026-12-10", None, 2026, json!({}));
        c.interno(id, None, None).unwrap();
        c.db.execute("UPDATE opc_legajo SET apellido='Corregido' WHERE id=?", [c.agente]).unwrap();
        let t = c.t(id);
        assert_eq!(t.impresion["apellido"], json!("Muestra"));
        assert!(t.firma.is_empty());
        registrar_firma(&c.db, &t, "admin", "2026-12-10", "Firmante ficticio").unwrap();
        assert_eq!(c.t(id).formal, "pendiente");
        assert_eq!(c.t(id).consumo, 0);
    }

    #[test]
    fn adjuntos_requieren_firma_y_legajo_correcto() {
        let c = Caso::nuevo();
        let id = c.tramite("salida", "2026-12-10", None, 2026, json!({}));
        c.interno(id, None, None).unwrap();
        let data = b"%PDF-1.4\nDocumento de prueba";
        assert!(adjuntar(&c.db, c.agente, Some(id), "firmado", "a.pdf", data, "admin").is_err());
        registrar_firma(&c.db, &c.t(id), "admin", "2026-12-10", "Firma papel").unwrap();
        let otro = alta_prueba(&c.db, 2);
        assert!(adjuntar(&c.db, otro, Some(id), "firmado", "a.pdf", data, "admin").is_err());
        adjuntar(&c.db, c.agente, Some(id), "firmado", "C:\\x\\acta.pdf", data, "admin").unwrap();
        let a = archivos(&c.db, c.agente, Some(id)).unwrap();
        assert_eq!(a[0].nombre, "acta.pdf");
        assert_eq!(contenido_archivo(&c.db, a[0].id).unwrap().2, data);
        let grande = [b"%PDF-".to_vec(), vec![b'x'; MAX_ARCHIVO]].concat();
        for archivo in [&b""[..], &b"not a document"[..], &grande[..]] {
            assert!(adjuntar(&c.db, c.agente, None, "legajo", "otro.pdf", archivo, "admin").is_err());
        }
    }

    #[test]
    fn alta_se_puede_eliminar_si_no_tiene_actividad() {
        let c = Caso::nuevo();
        let otro = alta_prueba(&c.db, 2);
        eliminar_legajo_vacio(&c.db, otro, "u2").unwrap();
        assert!(legajo(&c.db, otro).is_err());
        c.tramite("salida", "2026-12-10", None, 2026, json!({}));
        let e = eliminar_legajo_vacio(&c.db, c.agente, "u1").unwrap_err();
        assert!(e.0.contains("trámites") && e.0.contains("historial"), "{e}");
    }

    #[test]
    fn legajo_valida_fechas_y_dni() {
        let c = Caso::nuevo();
        let mut p: Obj =
            serde_json::from_value(serde_json::to_value(legajo(&c.db, c.agente).unwrap()).unwrap()).unwrap();
        p.insert("ingreso_opc".into(), json!("1980-01-01"));
        assert!(guardar_legajo(&c.db, 1, &p, "admin", Some(c.agente)).unwrap_err().0.contains("orden"));
        p.insert("ingreso_opc".into(), json!("2019-01-01"));
        p.insert("dni".into(), json!("12ab"));
        assert!(guardar_legajo(&c.db, 1, &p, "admin", Some(c.agente)).is_err());
        p.insert("dni".into(), json!("99000001"));
        p.insert("cargo".into(), json!("Jefa"));
        guardar_legajo(&c.db, 1, &p, "admin", Some(c.agente)).unwrap();
        let ultimo = &eventos(&c.db, Some(c.agente), None, Some(1)).unwrap()[0];
        assert_eq!((ultimo.accion.as_str(), ultimo.detalle.as_str()), ("Actualización de legajo", "cargo"));
    }
}
