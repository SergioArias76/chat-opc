//! Pedidos que la pantalla le hace a la PC principal, y cómo los atiende ella.
//!
//! Cada pedido llega con la sesión de quien lo hace: un agente solo ve y
//! presenta lo suyo; un administrador puede todo. La PC principal vuelve a leer
//! la cuenta en cada pedido, así una baja o un cambio de perfil rige al instante.

use super::cuentas::{self, Usuario};
use super::dominio::{self as d, Archivo, Cupo, Evento, Legajo, Obj, Regla, Saldo, Tramite, R};
use super::reportes::{self, Tabla};
use base64::Engine;
use chrono::Datelike;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "q", rename_all = "snake_case")]
pub enum Peticion {
    Panel,
    Personal,
    Ficha {
        agente: Option<i64>,
    },
    GuardarLegajo {
        agente: i64,
        datos: Obj,
    },
    Alta {
        usuario: String,
        clave: String,
        admin: bool,
        datos: Obj,
    },
    Acceso {
        agente: i64,
        admin: bool,
        clave: String,
    },
    EstadoCuenta {
        agente: i64,
        accion: String,
    },
    Cupo {
        agente: i64,
        tipo: String,
        ejercicio: i32,
        cantidad: i64,
        motivo: String,
    },
    Novedad {
        agente: i64,
        detalle: String,
    },
    Bandeja,
    Nuevo {
        agente: Option<i64>,
        tipo: String,
        inicio: String,
        fin: String,
        ejercicio: Option<i64>,
        motivo: String,
        detalle: Obj,
        respaldo: Option<Adjunto>,
    },
    Tramite {
        id: i64,
    },
    Intervenir {
        id: i64,
        accion: String,
        datos: Obj,
    },
    Adjuntar {
        agente: i64,
        tramite: Option<i64>,
        adjunto: Adjunto,
    },
    Archivo {
        id: i64,
    },
    Reporte {
        ejercicio: i32,
        mes: Option<u32>,
        agente: Option<i64>,
    },
    MiClave {
        actual: String,
        nueva: String,
    },
    Custodios,
    AgregarCustodio {
        pc: String,
        nombre: String,
        pk: String,
    },
    QuitarCustodio {
        pc: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Adjunto {
    pub nombre: String,
    /// Contenido en base64.
    pub datos: String,
}

impl Adjunto {
    pub fn de_bytes(nombre: &str, bytes: &[u8]) -> Adjunto {
        Adjunto { nombre: nombre.into(), datos: base64::engine::general_purpose::STANDARD.encode(bytes) }
    }

    pub fn bytes(&self) -> R<Vec<u8>> {
        base64::engine::general_purpose::STANDARD.decode(&self.datos).map_err(|_| Regla("Archivo dañado.".into()))
    }
}

/// Lo que la principal sabe de quien pide.
#[derive(Clone, Debug)]
pub struct Sesion {
    pub usuario: Usuario,
    pub legajo: Option<i64>,
}

// ---------------------------------------------------------------- Respuestas

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Saldos {
    pub ejercicio: i32,
    pub mes: u32,
    pub vacaciones: Saldo,
    pub art125: Saldo,
    pub salida: Saldo,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PanelResp {
    pub legajo: Option<Legajo>,
    pub saldos: Option<Saldos>,
    pub tramites: Vec<Tramite>,
    pub eventos: Vec<Evento>,
    /// Solo administración: (título, valor, detalle).
    pub indicadores: Vec<(String, String, String)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FichaResp {
    pub legajo: Legajo,
    pub cuenta: Usuario,
    pub saldos: Saldos,
    pub cupos: Vec<Cupo>,
    pub tramites: Vec<Tramite>,
    pub archivos: Vec<Archivo>,
    pub eventos: Vec<Evento>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TramiteResp {
    pub tramite: Tramite,
    pub legajo: Legajo,
    pub eventos: Vec<Evento>,
    pub archivos: Vec<Archivo>,
    pub pendientes: Vec<String>,
    pub falta_declaracion: bool,
    pub falta_disposicion: bool,
    pub tiene_respaldo: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArchivoResp {
    pub nombre: String,
    pub datos: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CustodioFila {
    pub pc: String,
    pub nombre: String,
    pub pk: String,
    pub agregado_por: String,
    pub agregado_el: String,
}

// ---------------------------------------------------------------- Atención

pub fn saldos(db: &Connection, agente: i64) -> R<Saldos> {
    let hoy = d::hoy();
    let (y, m) = (hoy.year(), hoy.month());
    Ok(Saldos {
        ejercicio: y,
        mes: m,
        vacaciones: d::saldo(db, agente, "vacaciones", y, m)?,
        art125: d::saldo(db, agente, "art125", y, m)?,
        salida: d::saldo(db, agente, "salida", y, m)?,
    })
}

fn no_existe<T>() -> R<T> {
    Err(Regla("El registro solicitado no existe.".into()))
}

fn admin(s: &Sesion) -> R<()> {
    if s.usuario.admin && s.usuario.activo {
        Ok(())
    } else {
        Err(Regla("Esta acción es solo para administración.".into()))
    }
}

/// Un agente solo puede ver su propio legajo.
fn propio(s: &Sesion, agente: i64) -> R<()> {
    if s.usuario.admin || s.legajo == Some(agente) {
        Ok(())
    } else {
        no_existe()
    }
}

fn texto(o: &Obj, k: &str) -> String {
    match o.get(k) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn opcional(o: &Obj, k: &str) -> R<Option<i64>> {
    let t = texto(o, k);
    if t.is_empty() {
        return Ok(None);
    }
    t.parse().map(Some).map_err(|_| Regla("Revisá los números ingresados.".into()))
}

fn a_valor<T: Serialize>(v: T) -> R<Value> {
    serde_json::to_value(v).map_err(|e| Regla(e.to_string()))
}

/// Atiende un pedido. Quien llama abre y cierra la transacción.
pub fn atender(db: &Connection, s: &Sesion, p: Peticion) -> R<Value> {
    let actor = s.usuario.username.as_str();
    match p {
        Peticion::Panel => {
            if s.usuario.admin {
                let lista = d::tramites(db, None)?;
                let activos: i64 = db.query_row(
                    "SELECT COUNT(*) FROM opc_legajo p JOIN auth_user u ON u.id=p.usuario WHERE u.is_active=1",
                    [],
                    |r| r.get(0),
                )?;
                let cuenta = |f: &dyn Fn(&Tramite) -> bool| lista.iter().filter(|t| f(t)).count().to_string();
                let indicadores = vec![
                    ("Legajos".into(), activos.to_string(), "Personal activo".into()),
                    ("Pendientes".into(), cuenta(&|t| t.interno == "pendiente"), "De aprobación interna".into()),
                    ("En revisión".into(), cuenta(&|t| t.control == "revision"), "Salidas con exceso".into()),
                    (
                        "Por resolver".into(),
                        cuenta(&|t| t.interno == "aprobado" && t.formal == "pendiente"),
                        "Con aprobación interna".into(),
                    ),
                ];
                let pendientes: Vec<Tramite> = lista
                    .into_iter()
                    .filter(|t| t.interno == "pendiente" || t.control == "revision")
                    .take(12)
                    .collect();
                a_valor(PanelResp {
                    legajo: None,
                    saldos: None,
                    tramites: pendientes,
                    eventos: d::eventos(db, None, None, Some(10))?,
                    indicadores,
                })
            } else {
                let Some(id) = s.legajo else { return Err(Regla("Tu cuenta no tiene legajo.".into())) };
                a_valor(PanelResp {
                    legajo: Some(d::legajo(db, id)?),
                    saldos: Some(saldos(db, id)?),
                    tramites: d::tramites(db, Some(id))?,
                    eventos: d::eventos(db, Some(id), None, Some(10))?,
                    indicadores: Vec::new(),
                })
            }
        }
        Peticion::Personal => {
            admin(s)?;
            a_valor(d::legajos(db)?)
        }
        Peticion::Ficha { agente } => {
            let Some(id) = agente.or(s.legajo) else { return no_existe() };
            propio(s, id)?;
            let legajo = d::legajo(db, id)?;
            a_valor(FichaResp {
                cuenta: cuentas::usuario(db, legajo.usuario)?,
                saldos: saldos(db, id)?,
                cupos: d::cupos(db, id)?,
                tramites: d::tramites(db, Some(id))?,
                archivos: d::archivos(db, id, None)?,
                eventos: d::eventos(db, Some(id), None, Some(200))?,
                legajo,
            })
        }
        Peticion::GuardarLegajo { agente, datos } => {
            admin(s)?;
            let p = d::legajo(db, agente)?;
            d::guardar_legajo(db, p.usuario, &datos, actor, Some(agente))?;
            Ok(json!(agente))
        }
        Peticion::Alta { usuario, clave, admin: es_admin, datos } => {
            admin(s)?;
            Ok(json!(cuentas::alta(db, &usuario, &clave, es_admin, &datos, actor)?))
        }
        Peticion::Acceso { agente, admin: es_admin, clave } => {
            admin(s)?;
            cuentas::cambiar_acceso(db, &s.usuario, &d::legajo(db, agente)?, es_admin, &clave)?;
            Ok(json!(agente))
        }
        Peticion::EstadoCuenta { agente, accion } => {
            admin(s)?;
            Ok(json!(cuentas::estado_cuenta(db, &s.usuario, agente, &accion)?))
        }
        Peticion::Cupo { agente, tipo, ejercicio, cantidad, motivo } => {
            admin(s)?;
            if !(1900..=2200).contains(&ejercicio) {
                return Err(Regla("Revisá el año del cupo.".into()));
            }
            d::legajo(db, agente)?;
            d::cambiar_cupo(db, agente, &tipo, ejercicio, cantidad, actor, &motivo)?;
            Ok(json!(agente))
        }
        Peticion::Novedad { agente, detalle } => {
            admin(s)?;
            d::legajo(db, agente)?;
            if detalle.trim().is_empty() {
                return Err(Regla("Escribí el detalle de la novedad.".into()));
            }
            d::evento(db, agente, actor, "Novedad administrativa", &detalle, None)?;
            Ok(json!(agente))
        }
        Peticion::Bandeja => {
            let agente =
                if s.usuario.admin { None } else { Some(s.legajo.ok_or_else(|| Regla("Sin legajo.".into()))?) };
            a_valor(d::tramites(db, agente)?)
        }
        Peticion::Nuevo { agente, tipo, inicio, fin, ejercicio, motivo, detalle, respaldo } => {
            let Some(id) = agente.or(s.legajo) else { return no_existe() };
            propio(s, id)?;
            let mut detalle = detalle;
            detalle.retain(|k, _| {
                matches!(k.as_str(), "dias" | "periodo" | "retraso" | "modalidad" | "destinatario" | "fecha_peticion")
            });
            let nuevo = d::crear_tramite(db, id, &tipo, &inicio, &fin, ejercicio, &motivo, detalle, actor)?;
            if let Some(a) = respaldo {
                d::adjuntar(db, id, Some(nuevo), "respaldo", &a.nombre, &a.bytes()?, actor)?;
            }
            Ok(json!(nuevo))
        }
        Peticion::Tramite { id } => {
            let t = d::cargar_tramite(db, id)?;
            propio(s, t.agente)?;
            let tiene_respaldo: bool = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM opc_archivo WHERE tramite=? AND clase='respaldo')",
                [id],
                |r| r.get(0),
            )?;
            a_valor(TramiteResp {
                legajo: d::legajo(db, t.agente)?,
                eventos: d::eventos(db, None, Some(id), None)?,
                archivos: d::archivos(db, t.agente, Some(id))?,
                pendientes: d::pendientes_impresion(&t).into_iter().map(String::from).collect(),
                falta_declaracion: d::falta_declaracion(&t),
                falta_disposicion: d::falta_disposicion(&t),
                tiene_respaldo,
                tramite: t,
            })
        }
        Peticion::Intervenir { id, accion, datos } => {
            admin(s)?;
            let t = d::cargar_tramite(db, id)?;
            let x = |k: &str| texto(&datos, k);
            let mut aviso = String::new();
            match accion.as_str() {
                "aprobar" => d::aprobar_interno(
                    db,
                    &t,
                    actor,
                    &x("lugar"),
                    opcional(&datos, "unidades")?,
                    &x("antiguedad"),
                    &x("nota"),
                    opcional(&datos, "ejercicio_art")?,
                )?,
                "rechazar" => d::rechazar_interno(db, &t, actor, &x("motivo"))?,
                "firma" => d::registrar_firma(db, &t, actor, &x("fecha"), &x("referencia"))?,
                "resolver" => d::resolver(
                    db,
                    &t,
                    actor,
                    &x("decision"),
                    &x("autoridad"),
                    &x("referencia"),
                    &x("fecha"),
                    &x("numero_disposicion"),
                    &x("anio_disposicion"),
                )?,
                "disposicion" => {
                    d::completar_disposicion(db, &t, actor, &x("numero_disposicion"), &x("anio_disposicion"))?
                }
                "validar" => {
                    let estado =
                        d::validar_salida(db, &t, actor, &x("salida"), &x("regreso"), &x("ficho"), &x("responsable"))?;
                    if estado == "revision" {
                        aviso =
                            "El tiempo supera el saldo disponible. Quedó pendiente de revisión, sin descuento.".into();
                    }
                }
                "opinion" | "control" | "notificacion" | "declaracion" => {
                    let mut limpio = Obj::new();
                    for (k, v) in datos.iter() {
                        if let Value::String(s) = v {
                            if s.chars().count() > 2400 {
                                return Err(Regla("El texto es demasiado largo.".into()));
                            }
                        }
                        limpio.insert(k.clone(), v.clone());
                    }
                    if accion == "opinion"
                        && (x("causas").is_empty() || !matches!(x("favorable").as_str(), "Sí" | "No"))
                    {
                        return Err(Regla("Indicá si debe concederse y las causas de la opinión.".into()));
                    }
                    if accion == "declaracion" && t.tipo == "tardanza" && x("destinatario").is_empty() {
                        return Err(Regla("Indicá el destinatario.".into()));
                    }
                    d::registrar_seccion(db, &t, actor, &accion, &limpio)?
                }
                "intervencion" => {
                    if x("clase").is_empty() || x("responsable").is_empty() || x("detalle").is_empty() {
                        return Err(Regla("Completá la intervención.".into()));
                    }
                    let fecha = d::fecha_iso(&x("fecha"))?;
                    d::evento(
                        db,
                        t.agente,
                        actor,
                        &x("clase"),
                        &format!("{fecha} · {} · {}", x("responsable"), x("detalle")),
                        Some(id),
                    )?
                }
                _ => return Err(Regla("Acción desconocida.".into())),
            }
            Ok(json!(aviso))
        }
        Peticion::Adjuntar { agente, tramite, adjunto } => {
            admin(s)?;
            d::legajo(db, agente)?;
            let clase = if tramite.is_some() { "firmado" } else { "legajo" };
            d::adjuntar(db, agente, tramite, clase, &adjunto.nombre, &adjunto.bytes()?, actor)?;
            Ok(json!(agente))
        }
        Peticion::Archivo { id } => {
            let (agente, nombre, bytes) = d::contenido_archivo(db, id)?;
            propio(s, agente)?;
            a_valor(ArchivoResp { nombre, datos: base64::engine::general_purpose::STANDARD.encode(bytes) })
        }
        Peticion::Reporte { ejercicio, mes, agente } => {
            admin(s)?;
            let tablas: Vec<Tabla> = reportes::informes(db, ejercicio, mes, agente)?;
            a_valor(tablas)
        }
        Peticion::MiClave { actual, nueva } => {
            cuentas::cambiar_mi_clave(db, &s.usuario, &actual, &nueva)?;
            Ok(json!(true))
        }
        Peticion::Custodios => {
            admin(s)?;
            a_valor(custodios(db)?)
        }
        Peticion::AgregarCustodio { pc, nombre, pk } => {
            admin(s)?;
            if crate::crypto::from_hex32(&pk).is_none() || pc.parse::<u64>().is_err() {
                return Err(Regla("Esa PC no tiene una clave válida.".into()));
            }
            if custodios(db)?.len() >= 6 {
                return Err(Regla("Alcanza con hasta 5 PCs de respaldo.".into()));
            }
            db.execute(
                "INSERT INTO opc_custodio(pc,nombre,pk,agregado_por,agregado_el) VALUES(?,?,?,?,datetime('now')) \
                 ON CONFLICT(pc) DO UPDATE SET nombre=excluded.nombre, pk=excluded.pk",
                params![pc, nombre.chars().take(40).collect::<String>(), pk, actor],
            )?;
            Ok(json!(true))
        }
        Peticion::QuitarCustodio { pc } => {
            admin(s)?;
            db.execute("DELETE FROM opc_custodio WHERE pc=? AND agregado_por<>'sistema'", [pc])?;
            Ok(json!(true))
        }
    }
}

pub fn custodios(db: &Connection) -> R<Vec<CustodioFila>> {
    let mut st = db.prepare("SELECT pc,nombre,pk,agregado_por,agregado_el FROM opc_custodio ORDER BY agregado_el")?;
    let v = st
        .query_map([], |r| {
            Ok(CustodioFila {
                pc: r.get(0)?,
                nombre: r.get(1)?,
                pk: r.get(2)?,
                agregado_por: r.get(3)?,
                agregado_el: r.get(4)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(v)
}

/// La PC que tiene la base siempre figura como custodio ("sistema"), así las
/// demás la reconocen aunque cambie la principal.
pub fn registrar_principal(db: &Connection, pc: u64, nombre: &str, pk: &[u8; 32]) -> R<()> {
    db.execute(
        "INSERT INTO opc_custodio(pc,nombre,pk,agregado_por,agregado_el) VALUES(?,?,?,'sistema',datetime('now')) \
         ON CONFLICT(pc) DO UPDATE SET nombre=excluded.nombre, pk=excluded.pk",
        params![pc.to_string(), nombre, crate::crypto::to_hex(pk)],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vacaciones::{cuentas, db};

    fn datos(dni: &str) -> Obj {
        serde_json::from_value(json!({
            "apellido": "Prueba", "nombre": "Amalia", "dni": dni, "nacimiento": "1988-06-10",
            "ingreso_ap": "2015-03-02", "ingreso_opc": "2018-08-01", "cargo": "Administrativo de prueba",
            "funcion": "Gestión interna", "area": "Sector de demostración", "correo": "", "telefono": "",
            "observaciones": ""
        }))
        .unwrap()
    }

    fn sesion(c: &Connection, user: i64) -> Sesion {
        Sesion {
            usuario: cuentas::usuario(c, user).unwrap(),
            legajo: d::legajo_de_usuario(c, user).unwrap().map(|p| p.id),
        }
    }

    #[test]
    fn agente_solo_ve_lo_suyo() {
        let c = db::en_memoria();
        let a =
            cuentas::alta_con(&c, "admin.demo", "Oficina-Demo-Admin!27", true, &datos("99000001"), "x", 1000).unwrap();
        let g = cuentas::alta_con(&c, "agente.demo", "Oficina-Demo-Agente!27", false, &datos("99000002"), "x", 1000)
            .unwrap();
        let o =
            cuentas::alta_con(&c, "agente.otro", "Oficina-Demo-Otro!27", false, &datos("99000003"), "x", 1000).unwrap();
        let (sa, sg) = (sesion(&c, d::legajo(&c, a).unwrap().usuario), sesion(&c, d::legajo(&c, g).unwrap().usuario));
        let nuevo = |s: &Sesion, agente: Option<i64>| {
            atender(
                &c,
                s,
                Peticion::Nuevo {
                    agente,
                    tipo: "salida".into(),
                    inicio: "2026-12-10".into(),
                    fin: String::new(),
                    ejercicio: None,
                    motivo: "Trámite personal".into(),
                    detalle: Obj::new(),
                    respaldo: None,
                },
            )
        };
        let mio = nuevo(&sg, None).unwrap().as_i64().unwrap();
        assert!(nuevo(&sg, Some(o)).is_err());
        let ajeno = nuevo(&sa, Some(o)).unwrap().as_i64().unwrap();
        assert!(atender(&c, &sg, Peticion::Tramite { id: mio }).is_ok());
        assert!(atender(&c, &sg, Peticion::Tramite { id: ajeno }).is_err());
        assert!(atender(&c, &sg, Peticion::Ficha { agente: Some(o) }).is_err());
        assert!(atender(&c, &sg, Peticion::Personal).is_err());
        assert!(
            atender(&c, &sg, Peticion::Intervenir { id: mio, accion: "aprobar".into(), datos: Obj::new() }).is_err()
        );
        let bandeja: Vec<Tramite> = serde_json::from_value(atender(&c, &sg, Peticion::Bandeja).unwrap()).unwrap();
        assert_eq!(bandeja.len(), 1);
        let todos: Vec<Tramite> = serde_json::from_value(atender(&c, &sa, Peticion::Bandeja).unwrap()).unwrap();
        assert_eq!(todos.len(), 2);
        let mut aprobar = Obj::new();
        aprobar.insert("lugar".into(), json!("Rawson"));
        atender(&c, &sa, Peticion::Intervenir { id: mio, accion: "aprobar".into(), datos: aprobar }).unwrap();
        assert_eq!(d::cargar_tramite(&c, mio).unwrap().interno, "aprobado");
    }
}
