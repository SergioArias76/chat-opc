//! Base de datos de Vacaciones: un archivo SQLite con el mismo esquema que usaba
//! el prototipo web (Django), así una base existente se abre tal cual.
//!
//! Tablas:
//!   auth_user     cuentas (formato de Django: contraseñas pbkdf2_sha256)
//!   opc_legajo    legajo de cada agente
//!   opc_cupo      cupos anuales de vacaciones y artículo 125
//!   opc_tramite   solicitudes; detalle/impresión/efectivo/resolución en JSON
//!   opc_evento    auditoría de todo lo que se hace
//!   opc_archivo   documentos adjuntos (PDF, JPEG, PNG) dentro de la base
//!   opc_replica   época y número de cambio, para las copias entre PCs
//!   opc_custodio  PCs autorizadas a guardar copia y tomar el relevo

use rusqlite::{Connection, OpenFlags};
use std::path::Path;

const CUENTAS: &str = r#"
CREATE TABLE IF NOT EXISTS "auth_user" (
    "id" integer NOT NULL PRIMARY KEY AUTOINCREMENT,
    "password" varchar(128) NOT NULL,
    "last_login" datetime NULL,
    "is_superuser" bool NOT NULL,
    "username" varchar(150) NOT NULL UNIQUE,
    "last_name" varchar(150) NOT NULL,
    "email" varchar(254) NOT NULL,
    "is_staff" bool NOT NULL,
    "is_active" bool NOT NULL,
    "date_joined" datetime NOT NULL,
    "first_name" varchar(150) NOT NULL
);
"#;

const PERSONAL: &str = r#"
CREATE TABLE IF NOT EXISTS opc_legajo (
    id INTEGER PRIMARY KEY,
    usuario INTEGER NOT NULL UNIQUE REFERENCES auth_user(id) ON DELETE RESTRICT,
    apellido TEXT NOT NULL, nombre TEXT NOT NULL, dni TEXT NOT NULL UNIQUE,
    nacimiento TEXT NOT NULL, ingreso_ap TEXT NOT NULL, ingreso_opc TEXT NOT NULL,
    cargo TEXT NOT NULL, funcion TEXT NOT NULL, area TEXT NOT NULL,
    correo TEXT NOT NULL, telefono TEXT NOT NULL, observaciones TEXT NOT NULL,
    creado_por TEXT, creado_el TEXT
);
CREATE TABLE IF NOT EXISTS opc_cupo (
    agente INTEGER NOT NULL REFERENCES opc_legajo(id),
    ejercicio INTEGER NOT NULL, tipo TEXT NOT NULL CHECK(tipo IN ('vacaciones','art125')),
    cantidad INTEGER NOT NULL CHECK(cantidad >= 0), PRIMARY KEY(agente, ejercicio, tipo)
);
CREATE TABLE IF NOT EXISTS opc_tramite (
    id INTEGER PRIMARY KEY, agente INTEGER NOT NULL REFERENCES opc_legajo(id),
    tipo TEXT NOT NULL CHECK(tipo IN ('vacaciones','art125','salida','tardanza','otra')),
    inicio TEXT NOT NULL, fin TEXT NOT NULL, ejercicio INTEGER NOT NULL,
    motivo TEXT NOT NULL, detalle TEXT NOT NULL,
    interno TEXT NOT NULL DEFAULT 'pendiente' CHECK(interno IN ('pendiente','aprobado','rechazado')),
    formal TEXT NOT NULL DEFAULT 'pendiente' CHECK(formal IN ('pendiente','concedida','denegada')),
    consumo INTEGER NOT NULL DEFAULT 0 CHECK(consumo >= 0),
    control TEXT NOT NULL DEFAULT 'pendiente' CHECK(control IN ('pendiente','revision','validado')),
    firma TEXT NOT NULL DEFAULT '', constancia TEXT NOT NULL DEFAULT '',
    impresion TEXT NOT NULL DEFAULT '{}', efectivo TEXT NOT NULL DEFAULT '{}',
    resolucion TEXT NOT NULL DEFAULT '{}'
);
CREATE INDEX IF NOT EXISTS opc_tramite_periodo ON opc_tramite(agente,tipo,ejercicio,inicio);
CREATE TABLE IF NOT EXISTS opc_evento (
    id INTEGER PRIMARY KEY, agente INTEGER NOT NULL REFERENCES opc_legajo(id),
    tramite INTEGER REFERENCES opc_tramite(id), instante TEXT NOT NULL,
    autor TEXT NOT NULL, accion TEXT NOT NULL, detalle TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS opc_evento_agente ON opc_evento(agente,id);
CREATE TABLE IF NOT EXISTS opc_archivo (
    id INTEGER PRIMARY KEY, agente INTEGER NOT NULL REFERENCES opc_legajo(id),
    tramite INTEGER REFERENCES opc_tramite(id), clase TEXT NOT NULL,
    nombre TEXT NOT NULL, mime TEXT NOT NULL, contenido BLOB NOT NULL
);
CREATE TABLE IF NOT EXISTS opc_replica (clave TEXT PRIMARY KEY, valor INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS opc_custodio (
    pc TEXT PRIMARY KEY, nombre TEXT NOT NULL, pk TEXT NOT NULL, agregado_por TEXT NOT NULL, agregado_el TEXT NOT NULL
);
"#;

fn preparar(c: &Connection) -> rusqlite::Result<()> {
    c.busy_timeout(std::time::Duration::from_secs(12))?;
    c.execute_batch("PRAGMA foreign_keys=ON;")?;
    c.execute_batch(CUENTAS)?;
    // Bases del prototipo anterior a la migración 0002: les faltan estas dos columnas.
    let tiene_legajo: bool =
        c.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='opc_legajo')", [], |r| r.get(0))?;
    if tiene_legajo {
        let columnas: Vec<String> = c
            .prepare("SELECT name FROM pragma_table_info('opc_legajo')")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        for col in ["creado_por", "creado_el"] {
            if !columnas.iter().any(|c| c == col) {
                c.execute_batch(&format!("ALTER TABLE opc_legajo ADD COLUMN {col} TEXT;"))?;
            }
        }
    }
    c.execute_batch(PERSONAL)?;
    Ok(())
}

/// Abre (o crea) la base en disco.
pub fn abrir(ruta: &Path) -> rusqlite::Result<Connection> {
    if let Some(dir) = ruta.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let c = Connection::open(ruta)?;
    preparar(&c)?;
    Ok(c)
}

/// Base en memoria, para las pruebas.
#[cfg(test)]
pub fn en_memoria() -> Connection {
    let c = Connection::open_in_memory().expect("sqlite en memoria");
    preparar(&c).expect("esquema");
    c
}

/// ¿El archivo es una base de Vacaciones sana? (integridad y claves foráneas)
pub fn verificar(ruta: &Path) -> Result<(), String> {
    let c = Connection::open_with_flags(ruta, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| e.to_string())?;
    let ok: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    if ok != "ok" {
        return Err("La base no pasa la comprobación de integridad.".into());
    }
    let huerfanos: Option<String> =
        c.query_row("PRAGMA foreign_key_check", [], |r| r.get(0)).map(Some).or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            e => Err(e.to_string()),
        })?;
    if huerfanos.is_some() {
        return Err("La base tiene referencias sin resolver.".into());
    }
    let tiene: bool = c
        .query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='opc_legajo')", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if !tiene {
        return Err("El archivo no es una base de Vacaciones.".into());
    }
    Ok(())
}

/// Copia consistente de la base (aunque haya otra conexión escribiendo) a bytes.
pub fn instantanea(c: &Connection, tmp: &Path) -> Result<Vec<u8>, String> {
    let _ = std::fs::remove_file(tmp);
    {
        let mut destino = Connection::open(tmp).map_err(|e| e.to_string())?;
        let copia = rusqlite::backup::Backup::new(c, &mut destino).map_err(|e| e.to_string())?;
        copia.run_to_completion(256, std::time::Duration::from_millis(5), None).map_err(|e| e.to_string())?;
    }
    let bytes = std::fs::read(tmp).map_err(|e| e.to_string());
    let _ = std::fs::remove_file(tmp);
    bytes
}

pub fn leer_replica(c: &Connection) -> (u64, u64) {
    let get = |k: &str| -> u64 {
        c.query_row("SELECT valor FROM opc_replica WHERE clave=?", [k], |r| r.get::<_, i64>(0)).unwrap_or(0) as u64
    };
    (get("epoca"), get("cambio"))
}

pub fn guardar_replica(c: &Connection, epoca: u64, cambio: u64) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO opc_replica VALUES('epoca',?1),('cambio',?2) \
         ON CONFLICT(clave) DO UPDATE SET valor=CASE clave WHEN 'epoca' THEN ?1 ELSE ?2 END",
        [epoca as i64, cambio as i64],
    )?;
    Ok(())
}
