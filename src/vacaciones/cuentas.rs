//! Cuentas de acceso a Vacaciones (tabla `auth_user`, compatible con Django).

use super::claves;
use super::dominio::{self, evento, Legajo, Obj, Regla, R};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Usuario {
    pub id: i64,
    pub username: String,
    pub admin: bool,
    pub activo: bool,
    pub ultimo_ingreso: Option<String>,
}

fn ahora_django() -> String {
    chrono::Utc::now().format("%Y-%m-%d %H:%M:%S%.6f").to_string()
}

fn fila(r: &rusqlite::Row) -> rusqlite::Result<Usuario> {
    Ok(Usuario { id: r.get(0)?, username: r.get(1)?, admin: r.get(2)?, activo: r.get(3)?, ultimo_ingreso: r.get(4)? })
}

pub fn usuario(db: &Connection, id: i64) -> R<Usuario> {
    db.query_row("SELECT id,username,is_staff,is_active,last_login FROM auth_user WHERE id=?", [id], fila)
        .optional()?
        .ok_or_else(|| Regla("La cuenta no existe.".into()))
}

/// Usuario y contraseña. Las cuentas dadas de baja no entran. Los mensajes no
/// dicen cuál de los dos datos falló.
pub fn ingresar(db: &Connection, username: &str, clave: &str) -> R<Usuario> {
    let fila: Option<(i64, String, bool)> = db
        .query_row("SELECT id,password,is_active FROM auth_user WHERE username=?", [username.trim()], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?;
    let malo = || Regla("Usuario o contraseña incorrectos.".into());
    let Some((id, hash, activo)) = fila else {
        // Mismo tiempo de espera exista o no la cuenta.
        let _ = claves::verificar(clave, &claves::cifrar_con("x", claves::ITERACIONES));
        return Err(malo());
    };
    if !claves::verificar(clave, &hash) || !activo {
        return Err(malo());
    }
    db.execute("UPDATE auth_user SET last_login=? WHERE id=?", params![ahora_django(), id])?;
    usuario(db, id)
}

fn validar_username(u: &str) -> R<()> {
    if u.is_empty() || u.len() > 80 || !u.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) {
        return Err(Regla(
            "El usuario solo puede tener letras sin tilde, números, puntos, guiones y guiones bajos.".into(),
        ));
    }
    Ok(())
}

fn crear_usuario(db: &Connection, username: &str, clave: &str, admin: bool, iteraciones: u32) -> R<i64> {
    let username = username.trim();
    validar_username(username)?;
    claves::validar_nueva(clave).map_err(Regla)?;
    let existe: bool =
        db.query_row("SELECT EXISTS(SELECT 1 FROM auth_user WHERE username=?)", [username], |r| r.get(0))?;
    if existe {
        return Err(Regla("El nombre de usuario ya está en uso.".into()));
    }
    db.execute(
        "INSERT INTO auth_user(password,last_login,is_superuser,username,last_name,email,is_staff,is_active,date_joined,first_name) \
         VALUES(?,NULL,0,?,'','',?,1,?,'')",
        params![claves::cifrar_con(clave, iteraciones), username, admin, ahora_django()],
    )?;
    Ok(db.last_insert_rowid())
}

/// Alta de una persona: cuenta + legajo, en la misma transacción del llamador.
pub fn alta(db: &Connection, username: &str, clave: &str, admin: bool, datos: &Obj, actor: &str) -> R<i64> {
    alta_con(db, username, clave, admin, datos, actor, claves::ITERACIONES)
}

pub fn alta_con(
    db: &Connection,
    username: &str,
    clave: &str,
    admin: bool,
    datos: &Obj,
    actor: &str,
    iteraciones: u32,
) -> R<i64> {
    dominio::validar_datos_legajo(datos)?;
    let id = crear_usuario(db, username, clave, admin, iteraciones)?;
    dominio::guardar_legajo(db, id, datos, actor, None)
}

fn otros_admins_activos(db: &Connection, excepto: i64) -> R<i64> {
    Ok(db.query_row("SELECT COUNT(*) FROM auth_user WHERE is_staff=1 AND is_active=1 AND id<>?", [excepto], |r| {
        r.get(0)
    })?)
}

/// No quedarse sin administradores ni sacarse el acceso a uno mismo.
pub fn proteger_administrador(db: &Connection, actor: &Usuario, cuenta: &Usuario) -> R<()> {
    if cuenta.admin && cuenta.activo && otros_admins_activos(db, cuenta.id)? == 0 {
        return Err(Regla("Debe quedar al menos un administrador activo.".into()));
    }
    if actor.id == cuenta.id {
        return Err(Regla("Conservá el acceso de tu propia cuenta administradora.".into()));
    }
    Ok(())
}

/// Perfil y, si viene, contraseña nueva.
pub fn cambiar_acceso(db: &Connection, actor: &Usuario, p: &Legajo, admin: bool, clave: &str) -> R<()> {
    let cuenta = usuario(db, p.usuario)?;
    if !admin && cuenta.admin {
        proteger_administrador(db, actor, &cuenta)?;
    }
    if !clave.is_empty() {
        claves::validar_nueva(clave).map_err(Regla)?;
        db.execute("UPDATE auth_user SET password=? WHERE id=?", params![claves::cifrar(clave), cuenta.id])?;
    }
    db.execute("UPDATE auth_user SET is_staff=? WHERE id=?", params![admin, cuenta.id])?;
    let perfil = if admin { "admin" } else { "agente" };
    let detalle = if clave.is_empty() { perfil.to_string() } else { format!("{perfil} · contraseña nueva") };
    evento(db, p.id, &actor.username, "Cambio de acceso", &detalle, None)
}

/// La persona cambia su propia contraseña (sabiendo la actual).
pub fn cambiar_mi_clave(db: &Connection, yo: &Usuario, actual: &str, nueva: &str) -> R<()> {
    let hash: String = db.query_row("SELECT password FROM auth_user WHERE id=?", [yo.id], |r| r.get(0))?;
    if !claves::verificar(actual, &hash) {
        return Err(Regla("La contraseña actual no es correcta.".into()));
    }
    claves::validar_nueva(nueva).map_err(Regla)?;
    db.execute("UPDATE auth_user SET password=? WHERE id=?", params![claves::cifrar(nueva), yo.id])?;
    if let Some(p) = dominio::legajo_de_usuario(db, yo.id)? {
        evento(db, p.id, &yo.username, "Cambio de contraseña", "Por la propia persona", None)?;
    }
    Ok(())
}

/// `baja`, `reactivar` o `eliminar`. Devuelve el texto para mostrar.
pub fn estado_cuenta(db: &Connection, actor: &Usuario, agente: i64, accion: &str) -> R<String> {
    let p = dominio::legajo(db, agente)?;
    let cuenta = usuario(db, p.usuario)?;
    if accion != "reactivar" {
        proteger_administrador(db, actor, &cuenta)?;
    }
    match accion {
        "eliminar" => {
            if cuenta.ultimo_ingreso.is_some() {
                return Err(Regla("Hay un ingreso registrado. Únicamente se permite la baja lógica.".into()));
            }
            dominio::eliminar_legajo_vacio(db, agente, &cuenta.username)?;
            db.execute("DELETE FROM auth_user WHERE id=?", [cuenta.id])?;
            Ok(format!("Cuenta eliminada · {}.", cuenta.username))
        }
        "baja" | "reactivar" => {
            let activo = accion == "reactivar";
            if cuenta.activo != activo {
                db.execute("UPDATE auth_user SET is_active=? WHERE id=?", params![activo, cuenta.id])?;
                evento(
                    db,
                    agente,
                    &actor.username,
                    if activo { "Reactivación de cuenta" } else { "Baja lógica" },
                    &cuenta.username,
                    None,
                )?;
            }
            Ok(format!("{} · {}.", if activo { "Cuenta reactivada" } else { "Cuenta inactiva" }, cuenta.username))
        }
        _ => Err(Regla("Acción desconocida.".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vacaciones::db;
    use serde_json::json;

    fn datos(dni: &str) -> Obj {
        serde_json::from_value(json!({
            "apellido": "Prueba", "nombre": "Amalia", "dni": dni, "nacimiento": "1988-06-10",
            "ingreso_ap": "2015-03-02", "ingreso_opc": "2018-08-01", "cargo": "Administrativo de prueba",
            "funcion": "Gestión interna", "area": "Sector de demostración", "correo": "", "telefono": "",
            "observaciones": ""
        }))
        .unwrap()
    }

    #[test]
    fn alta_ingreso_baja_y_ultimo_admin() {
        let c = db::en_memoria();
        let a = alta_con(&c, "admin.demo", "Oficina-Demo-Admin!27", true, &datos("99000001"), "inicio", 1000).unwrap();
        let g = alta_con(&c, "agente.demo", "Oficina-Demo-Agente!27", false, &datos("99000002"), "admin.demo", 1000)
            .unwrap();
        assert!(alta_con(&c, "agente.demo", "Otra-Clave-Larga", false, &datos("99000003"), "x", 1000).is_err());
        assert!(ingresar(&c, "admin.demo", "mal").is_err());
        let admin = ingresar(&c, "admin.demo", "Oficina-Demo-Admin!27").unwrap();
        assert!(admin.admin && admin.ultimo_ingreso.is_some());
        // El único administrador no se puede bajar ni sacarse el perfil.
        let pa = dominio::legajo(&c, a).unwrap();
        assert!(estado_cuenta(&c, &admin, a, "baja").is_err());
        assert!(cambiar_acceso(&c, &admin, &pa, false, "").is_err());
        // Un agente sin ingresos ni actividad se elimina; con ingreso, solo baja.
        ingresar(&c, "agente.demo", "Oficina-Demo-Agente!27").unwrap();
        assert!(estado_cuenta(&c, &admin, g, "eliminar").is_err());
        estado_cuenta(&c, &admin, g, "baja").unwrap();
        assert!(ingresar(&c, "agente.demo", "Oficina-Demo-Agente!27").is_err());
        estado_cuenta(&c, &admin, g, "reactivar").unwrap();
        assert!(ingresar(&c, "agente.demo", "Oficina-Demo-Agente!27").is_ok());
    }
}
