//! Vacaciones en la red de la oficina, sin servidor.
//!
//! - Una PC es la **principal**: guarda la base y es la única que escribe. Las
//!   demás le piden todo por el canal cifrado de OPC (`{"vac": …}`).
//! - Las **PCs de respaldo** (las elige un administrador) guardan una copia
//!   completa. Cada cambio sube el número `c` que la principal anuncia en su
//!   beacon; al verlo, cada respaldo se baja la copia nueva.
//! - **Relevo**: si ningún respaldo ve a la principal durante 3 minutos, el que
//!   tenga la copia más nueva pasa a ser principal y sube la época `e`. Cuando
//!   la PC anterior vuelve, ve una época mayor, guarda su base en `anteriores/`
//!   y se vuelve respaldo: nunca pisa datos más nuevos.
//! - **Confianza**: solo se le habla a una principal cuya clave fija esté en la
//!   lista de PCs autorizadas (la primera vez se aprende, como con SSH). La red
//!   de OPC garantiza que responde quien tiene esa clave. Un respaldo, para
//!   bajarse la copia, demuestra quién es con un reto firmado con su clave.

use super::api::{self, Peticion, Sesion};
use super::cuentas::{self, Usuario};
use super::db;
use super::dominio::{Obj, Regla, R};
use crate::core::Core;
use crate::crypto;
use crate::net::{self, Conn, Net, VacAnuncio, VacPeer};
use chrono::Local;
use rusqlite::{Connection, TransactionBehavior};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cmp::Reverse;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Sin ver a la principal este tiempo, un respaldo toma el relevo.
const RELEVO: Duration = Duration::from_secs(180);
/// Si esta PC era la principal, al arrancar espera esto antes de seguir siéndolo.
const RETOMA: Duration = Duration::from_secs(12);
const SESION: Duration = Duration::from_secs(10 * 3600);
const MAX_RESPUESTA: u64 = 96 * 1024 * 1024;
const MAX_COPIA: u64 = 2 * 1024 * 1024 * 1024;
/// Prefijo de los errores que piden volver a ingresar.
pub const SESION_VENCIDA: &str = "Tu sesión terminó. Volvé a ingresar.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rol {
    Ninguno,
    Respaldo,
    Principal,
}

#[derive(Default, Serialize, Deserialize)]
struct Persistente {
    #[serde(default)]
    rol_previo: String,
    /// Claves (hex) de las PCs que pueden tener la base.
    #[serde(default)]
    confianza: Vec<String>,
}

struct Interno {
    rol: Rol,
    epoca: u64,
    cambio: u64,
    /// Última vez que se vio a la principal (o el arranque).
    visto: Instant,
    pers: Persistente,
    aviso: Option<String>,
    ocupado: bool,
    consultado: Option<Instant>,
    resguardo: Option<chrono::NaiveDate>,
    principal: Option<(u64, String)>,
    /// Versión (época, cambio) que anuncia la principal en la red.
    remota: (u64, u64),
}

struct SesionSrv {
    usuario: i64,
    vence: Instant,
}

/// Lo que la pantalla necesita saber de la red.
#[derive(Clone, Debug)]
pub struct Vista {
    pub rol: Rol,
    pub epoca: u64,
    pub cambio: u64,
    /// Principal en la red (id, nombre), si no es esta PC.
    pub principal: Option<(u64, String)>,
    pub aviso: Option<String>,
    /// Ya pasó el tiempo de búsqueda sin encontrar base: se puede crear una.
    pub nadie: bool,
    /// Esta PC era la principal y está por retomar (espera unos segundos).
    pub retomando: bool,
    /// Versión de la base en uso (la propia si es principal): cambia con cada escritura.
    pub version: (u64, u64),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SesionCli {
    pub token: String,
    pub usuario: Usuario,
    pub legajo: Option<i64>,
}

pub struct Servicio {
    core: Arc<Core>,
    dir: PathBuf,
    db: Mutex<Option<Connection>>,
    int: Mutex<Interno>,
    sesiones: Mutex<HashMap<String, SesionSrv>>,
    fallos: Mutex<HashMap<String, (u32, Instant)>>,
    arranque: Instant,
}

fn clave_orden(e: u64, c: u64, id: u64) -> (u64, u64, Reverse<u64>) {
    (e, c, Reverse(id))
}

fn azar_hex() -> String {
    let mut b = [0u8; 32];
    getrandom::getrandom(&mut b).expect("generador aleatorio del sistema");
    crypto::to_hex(&b)
}

fn escribir(conn: &mut Conn, v: &Value) -> std::io::Result<()> {
    let mut linea = serde_json::to_string(v).map_err(std::io::Error::other)?;
    linea.push('\n');
    conn.write_all(linea.as_bytes())?;
    conn.flush()
}

fn leer(conn: &mut Conn, max: u64) -> Result<Value, String> {
    let linea = net::read_line_limited(conn, max)
        .map_err(|e| format!("Se cortó la conexión con la PC principal ({e})."))?
        .ok_or("La PC principal no respondió.")?;
    serde_json::from_str(&linea).map_err(|_| "Respuesta no válida de la PC principal.".to_string())
}

fn texto_err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl Servicio {
    pub fn iniciar(core: Arc<Core>) -> Arc<Servicio> {
        let dir = crate::store::data_dir().join("vacaciones");
        let _ = std::fs::create_dir_all(&dir);
        let pers: Persistente = std::fs::read(dir.join("estado.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let base = dir.join("base.sqlite3");
        let (mut rol, mut epoca, mut cambio) = (Rol::Ninguno, 0, 0);
        if base.exists() && db::verificar(&base).is_ok() {
            if let Ok(c) = Connection::open(&base) {
                (epoca, cambio) = db::leer_replica(&c);
                rol = Rol::Respaldo;
            }
        }
        let s = Arc::new(Servicio {
            core,
            dir,
            db: Mutex::new(None),
            int: Mutex::new(Interno {
                rol,
                epoca,
                cambio,
                visto: Instant::now(),
                pers,
                aviso: None,
                ocupado: false,
                consultado: None,
                resguardo: None,
                principal: None,
                remota: (0, 0),
            }),
            sesiones: Mutex::new(HashMap::new()),
            fallos: Mutex::new(HashMap::new()),
            arranque: Instant::now(),
        });
        s.anunciar(&s.int.lock().unwrap());
        let h = s.clone();
        net::set_vac_handler(Box::new(move |conn, v| h.atender_red(conn, v)));
        if std::env::var("CHATOPC_PERFIL").is_ok() && std::env::var("CHATOPC_VAC_DEMO").is_ok() && !s.base().exists() {
            if let Err(e) = s.sembrar_demo() {
                eprintln!("Vacaciones demo: {e}");
            }
        }
        let t = s.clone();
        std::thread::Builder::new()
            .name("opc-vacaciones".into())
            .spawn(move || loop {
                t.tick();
                std::thread::sleep(Duration::from_secs(2));
            })
            .expect("hilo de Control de personal");
        s
    }

    fn base(&self) -> PathBuf {
        self.dir.join("base.sqlite3")
    }

    fn guardar_pers(&self, p: &Persistente) {
        if let Ok(b) = serde_json::to_vec_pretty(p) {
            let tmp = self.dir.join("estado.tmp");
            if std::fs::write(&tmp, b).is_ok() {
                let _ = std::fs::rename(tmp, self.dir.join("estado.json"));
            }
        }
    }

    fn anunciar(&self, i: &Interno) {
        let r = match i.rol {
            Rol::Principal => "p",
            Rol::Respaldo => "c",
            Rol::Ninguno => return self.core.net.set_vac(None),
        };
        self.core.net.set_vac(Some(VacAnuncio { r: r.into(), e: i.epoca, c: i.cambio }));
    }

    fn confiable(i: &Interno, pk: &[u8; 32]) -> bool {
        i.pers.confianza.is_empty() || i.pers.confianza.contains(&crypto::to_hex(pk))
    }

    pub fn vista(&self) -> Vista {
        let i = self.int.lock().unwrap();
        Vista {
            rol: i.rol,
            epoca: i.epoca,
            cambio: i.cambio,
            principal: i.principal.clone(),
            aviso: i.aviso.clone(),
            nadie: i.rol == Rol::Ninguno && i.principal.is_none() && self.arranque.elapsed() > Duration::from_secs(8),
            retomando: i.rol == Rol::Respaldo && i.principal.is_none() && i.pers.rol_previo == "p",
            version: if i.rol == Rol::Principal { (i.epoca, i.cambio) } else { i.remota },
        }
    }

    /// Compañeros conectados que podrían guardar copia: (id, nombre, clave).
    pub fn compañeros(&self) -> Vec<(u64, String, [u8; 32])> {
        self.core.net.secure_peers()
    }

    pub fn yo(&self) -> u64 {
        self.core.me
    }

    pub fn cerrar_aviso(&self) {
        self.int.lock().unwrap().aviso = None;
    }

    // ------------------------------------------------------------ Ciclo

    fn tick(self: &Arc<Self>) {
        let peers = self.core.net.vac_peers();
        let me = self.core.me;
        let mut i = self.int.lock().unwrap();
        let mejor = peers
            .iter()
            .filter(|p| p.anuncio.r == "p" && Self::confiable(&i, &p.pk))
            .max_by_key(|p| clave_orden(p.anuncio.e, p.anuncio.c, p.id))
            .cloned();
        if mejor.is_none() && peers.iter().any(|p| p.anuncio.r == "p" && !Self::confiable(&i, &p.pk)) {
            i.aviso =
                Some("Una PC anuncia tener la base de Control de personal pero no está autorizada; no se usa.".into());
        }
        match i.rol {
            Rol::Principal => {
                i.principal = None;
                if let Some(p) = mejor {
                    if clave_orden(p.anuncio.e, p.anuncio.c, p.id) > clave_orden(i.epoca, i.cambio, me) {
                        drop(i);
                        self.ceder(&p);
                        return;
                    }
                }
                let hoy = Local::now().date_naive();
                let diario = i.resguardo != Some(hoy);
                i.resguardo = Some(hoy);
                drop(i);
                // La lista de PCs de confianza sigue a la tabla de custodios.
                let lista = self.db.lock().unwrap().as_ref().and_then(|c| api::custodios(c).ok());
                if let Some(l) = lista {
                    let pks: Vec<String> = l.into_iter().map(|f| f.pk).collect();
                    let mut i = self.int.lock().unwrap();
                    if i.pers.confianza != pks {
                        i.pers.confianza = pks;
                        self.guardar_pers(&i.pers);
                    }
                }
                if diario {
                    let _ = self.resguardo_diario();
                }
            }
            Rol::Respaldo | Rol::Ninguno => {
                if let Some(p) = mejor {
                    i.visto = Instant::now();
                    i.principal = Some((p.id, p.name.clone()));
                    i.remota = (p.anuncio.e, p.anuncio.c);
                    if i.ocupado {
                        return;
                    }
                    let desactualizado = i.rol == Rol::Respaldo && (p.anuncio.e, p.anuncio.c) != (i.epoca, i.cambio);
                    let consultar = i.consultado.is_none_or(|t| t.elapsed() > Duration::from_secs(30));
                    if desactualizado || consultar {
                        i.ocupado = true;
                        i.consultado = Some(Instant::now());
                        drop(i);
                        let s = self.clone();
                        std::thread::spawn(move || {
                            let r = if desactualizado { s.bajar(&p) } else { s.consultar(&p) };
                            let mut i = s.int.lock().unwrap();
                            i.ocupado = false;
                            if let Err(e) = r {
                                eprintln!("Vacaciones: {e}");
                            }
                        });
                    }
                } else {
                    i.principal = None;
                    let espera = if i.pers.rol_previo == "p" { RETOMA } else { RELEVO };
                    if i.rol == Rol::Respaldo && i.visto.elapsed() > espera && !i.ocupado {
                        let candidatos = peers.iter().filter(|p| p.anuncio.r == "c" && Self::confiable(&i, &p.pk));
                        let gano = candidatos
                            .map(|p| clave_orden(p.anuncio.e, p.anuncio.c, p.id))
                            .all(|otro| otro < clave_orden(i.epoca, i.cambio, me));
                        if gano {
                            let relevo = i.pers.rol_previo != "p";
                            drop(i);
                            if let Err(e) = self.asumir(relevo) {
                                self.int.lock().unwrap().aviso = Some(format!("No se pudo abrir la base: {e}"));
                            }
                        }
                    }
                }
            }
        }
    }

    /// Esta PC pasa a ser la principal (`relevo`: sube la época).
    fn asumir(&self, relevo: bool) -> Result<(), String> {
        let c = db::abrir(&self.base()).map_err(texto_err)?;
        let (e, cambio) = db::leer_replica(&c);
        let e = if relevo { e + 1 } else { e.max(1) };
        db::guardar_replica(&c, e, cambio).map_err(texto_err)?;
        let nombre = self.core.my_name();
        api::registrar_principal(&c, self.core.me, &nombre, &self.core.net.my_public_key()).map_err(|e| e.0)?;
        let confianza = api::custodios(&c).map_err(|e| e.0)?.into_iter().map(|f| f.pk).collect();
        *self.db.lock().unwrap() = Some(c);
        let mut i = self.int.lock().unwrap();
        i.rol = Rol::Principal;
        i.epoca = e;
        i.cambio = cambio;
        i.principal = None;
        i.pers.rol_previo = "p".into();
        i.pers.confianza = confianza;
        self.guardar_pers(&i.pers);
        if relevo {
            i.aviso = Some(
                "La PC principal de Control de personal no aparece hace unos minutos: esta PC tomó el relevo.".into(),
            );
        }
        self.anunciar(&i);
        Ok(())
    }

    /// Otra PC tiene una base más nueva: guardar la nuestra aparte y seguirla.
    fn ceder(&self, p: &VacPeer) {
        *self.db.lock().unwrap() = None;
        self.sesiones.lock().unwrap().clear();
        let ant = self.dir.join("anteriores");
        let _ = std::fs::create_dir_all(&ant);
        let destino = ant.join(format!("base-{}.sqlite3", Local::now().format("%Y%m%d-%H%M%S")));
        let _ = std::fs::rename(self.base(), &destino);
        limpiar(&ant, 5);
        let mut i = self.int.lock().unwrap();
        i.rol = Rol::Ninguno;
        i.consultado = None;
        i.pers.rol_previo = "c".into();
        self.guardar_pers(&i.pers);
        i.aviso = Some(format!(
            "{} tiene una versión más nueva de la base y es la principal. Lo anterior de esta PC quedó guardado aparte.",
            p.name
        ));
        self.anunciar(&i);
    }

    fn resguardo_diario(&self) -> Result<(), String> {
        let dir = self.dir.join("resguardos");
        let _ = std::fs::create_dir_all(&dir);
        let destino = dir.join(format!("{}.sqlite3", Local::now().format("%Y-%m-%d")));
        if destino.exists() {
            return Ok(());
        }
        let bytes = {
            let g = self.db.lock().unwrap();
            let c = g.as_ref().ok_or("sin base")?;
            db::instantanea(c, &self.dir.join("resguardo.tmp"))?
        };
        let tmp = destino.with_extension("tmp");
        std::fs::write(&tmp, bytes).map_err(texto_err)?;
        db::verificar(&tmp)?;
        std::fs::rename(&tmp, &destino).map_err(texto_err)?;
        limpiar(&dir, 30);
        Ok(())
    }

    // ------------------------------------------------------------ Respaldo (cliente)

    fn conectar(&self, p: &VacPeer) -> Result<Conn, String> {
        Net::connect_secure(p.addr, p.pk, 120).map_err(|e| format!("No se pudo conectar con {} ({e}).", p.name))
    }

    fn consultar(&self, p: &VacPeer) -> Result<(), String> {
        let mut c = self.conectar(p)?;
        escribir(&mut c, &json!({"vac": {"op": "estado"}})).map_err(texto_err)?;
        let v = leer(&mut c, 1024 * 1024)?;
        let custodios: Vec<api::CustodioFila> =
            serde_json::from_value(v.get("custodios").cloned().unwrap_or(Value::Null)).map_err(texto_err)?;
        let yo = (self.core.me.to_string(), crypto::to_hex(&self.core.net.my_public_key()));
        let listado = custodios.iter().any(|f| (f.pc.clone(), f.pk.clone()) == yo);
        let rol = {
            let mut i = self.int.lock().unwrap();
            if Self::confiable(&i, &p.pk) {
                let nuevas: Vec<String> = custodios.iter().map(|f| f.pk.clone()).collect();
                if nuevas != i.pers.confianza {
                    i.pers.confianza = nuevas;
                    self.guardar_pers(&i.pers);
                }
            }
            i.rol
        };
        match (rol, listado) {
            (Rol::Ninguno, true) => self.bajar(p),
            (Rol::Respaldo, false) => {
                // Ya no es respaldo: no guardar datos personales sin motivo.
                let _ = std::fs::remove_file(self.base());
                let mut i = self.int.lock().unwrap();
                i.rol = Rol::Ninguno;
                i.pers.rol_previo.clear();
                self.guardar_pers(&i.pers);
                self.anunciar(&i);
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn bajar(&self, p: &VacPeer) -> Result<(), String> {
        let mut c = self.conectar(p)?;
        escribir(&mut c, &json!({"vac": {"op": "copia", "pc": self.core.me.to_string()}})).map_err(texto_err)?;
        let v = leer(&mut c, 4096)?;
        let reto = v.get("reto").and_then(Value::as_str).and_then(crypto::from_hex32).ok_or_else(|| {
            v.get("error").and_then(Value::as_str).unwrap_or("La principal no mandó el reto.").to_string()
        })?;
        let mac = self.core.net.keys().mac(&p.pk, &reto).ok_or("clave no válida")?;
        escribir(&mut c, &json!({"mac": crypto::to_hex(&mac)})).map_err(texto_err)?;
        let h = leer(&mut c, 4096)?;
        if let Some(e) = h.get("error").and_then(Value::as_str) {
            return Err(e.into());
        }
        let (e, cambio, largo) = (
            h["e"].as_u64().unwrap_or(0),
            h["c"].as_u64().unwrap_or(0),
            h["bytes"].as_u64().filter(|n| *n <= MAX_COPIA).ok_or("copia demasiado grande")?,
        );
        let tmp = self.dir.join("copia.tmp");
        {
            let mut f = std::fs::File::create(&tmp).map_err(texto_err)?;
            let n = std::io::copy(&mut (&mut c).take(largo), &mut f).map_err(texto_err)?;
            if n != largo {
                let _ = std::fs::remove_file(&tmp);
                return Err("La copia llegó incompleta.".into());
            }
            f.sync_all().map_err(texto_err)?;
        }
        let ok = (|| -> Result<Vec<String>, String> {
            db::verificar(&tmp)?;
            let t = Connection::open(&tmp).map_err(texto_err)?;
            if db::leer_replica(&t) != (e, cambio) {
                return Err("La copia no coincide con lo anunciado.".into());
            }
            Ok(api::custodios(&t).map_err(|e| e.0)?.into_iter().map(|f| f.pk).collect())
        })();
        let confianza = match ok {
            Ok(c) => c,
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                return Err(e);
            }
        };
        let mut i = self.int.lock().unwrap();
        if i.rol == Rol::Principal {
            let _ = std::fs::remove_file(&tmp);
            return Ok(());
        }
        std::fs::rename(&tmp, self.base()).map_err(texto_err)?;
        i.rol = Rol::Respaldo;
        i.epoca = e;
        i.cambio = cambio;
        i.pers.confianza = confianza;
        // Hay otra principal: esta PC queda como respaldo común.
        i.pers.rol_previo = "c".into();
        self.guardar_pers(&i.pers);
        self.anunciar(&i);
        Ok(())
    }

    // ------------------------------------------------------------ Principal (servidor)

    /// Corre `f` en una transacción de escritura. Si cambió algo, sube el número de cambio.
    fn con_base<T>(&self, f: impl FnOnce(&Connection) -> R<T>) -> R<T> {
        let mut g = self.db.lock().unwrap();
        let c = g.as_mut().ok_or_else(|| Regla("Esta PC ya no tiene la base de Control de personal.".into()))?;
        let antes = c.total_changes();
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let v = f(&tx)?;
        if tx.total_changes() > antes {
            let mut i = self.int.lock().unwrap();
            db::guardar_replica(&tx, i.epoca, i.cambio + 1)?;
            tx.commit()?;
            i.cambio += 1;
            self.anunciar(&i);
        } else {
            tx.commit()?;
        }
        Ok(v)
    }

    fn es_principal(&self) -> bool {
        self.int.lock().unwrap().rol == Rol::Principal
    }

    fn sesion(&self, token: &str) -> R<Sesion> {
        let usuario = {
            let mut s = self.sesiones.lock().unwrap();
            s.retain(|_, v| v.vence > Instant::now());
            s.get(token).map(|v| v.usuario).ok_or_else(|| Regla(SESION_VENCIDA.into()))?
        };
        let g = self.db.lock().unwrap();
        let c = g.as_ref().ok_or_else(|| Regla(SESION_VENCIDA.into()))?;
        let u = cuentas::usuario(c, usuario).map_err(|_| Regla(SESION_VENCIDA.into()))?;
        if !u.activo {
            self.sesiones.lock().unwrap().remove(token);
            return Err(Regla(SESION_VENCIDA.into()));
        }
        let legajo = super::dominio::legajo_de_usuario(c, u.id)?.map(|p| p.id);
        Ok(Sesion { usuario: u, legajo })
    }

    fn srv_ingresar(&self, usuario: &str, clave: &str) -> R<SesionCli> {
        if !self.es_principal() {
            return Err(Regla("Esta PC ya no es la principal de Control de personal.".into()));
        }
        let quien = usuario.trim().to_lowercase();
        {
            let mut f = self.fallos.lock().unwrap();
            f.retain(|_, (_, t)| t.elapsed() < Duration::from_secs(300));
            if f.get(&quien).is_some_and(|(n, _)| *n >= 5) {
                return Err(Regla("Demasiados intentos fallidos. Esperá unos minutos.".into()));
            }
        }
        match self.con_base(|c| cuentas::ingresar(c, usuario, clave)) {
            Ok(u) => {
                self.fallos.lock().unwrap().remove(&quien);
                let token = azar_hex();
                self.sesiones
                    .lock()
                    .unwrap()
                    .insert(token.clone(), SesionSrv { usuario: u.id, vence: Instant::now() + SESION });
                let s = self.sesion(&token)?;
                Ok(SesionCli { token, usuario: s.usuario, legajo: s.legajo })
            }
            Err(e) => {
                let mut f = self.fallos.lock().unwrap();
                let entrada = f.entry(quien).or_insert((0, Instant::now()));
                entrada.0 += 1;
                entrada.1 = Instant::now();
                Err(e)
            }
        }
    }

    fn srv_pedir(&self, token: &str, p: Peticion) -> R<Value> {
        let s = self.sesion(token)?;
        self.con_base(|c| api::atender(c, &s, p))
    }

    fn atender_red(&self, mut conn: Conn, v: Value) {
        let op = v.get("op").and_then(Value::as_str).unwrap_or_default().to_string();
        let resp = |r: R<Value>| match r {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e.0}),
        };
        match op.as_str() {
            "estado" => {
                let r = if self.es_principal() {
                    let g = self.db.lock().unwrap();
                    let i = self.int.lock().unwrap();
                    match g.as_ref().map(api::custodios) {
                        Some(Ok(c)) => json!({"rol": "p", "e": i.epoca, "c": i.cambio, "custodios": c}),
                        _ => json!({"error": "sin base"}),
                    }
                } else {
                    json!({"error": "Esta PC no es la principal."})
                };
                let _ = escribir(&mut conn, &r);
            }
            "ingresar" => {
                let (u, c) = (v["usuario"].as_str().unwrap_or_default(), v["clave"].as_str().unwrap_or_default());
                let r = self.srv_ingresar(u, c).and_then(|s| serde_json::to_value(s).map_err(|e| Regla(e.to_string())));
                let _ = escribir(&mut conn, &resp(r));
            }
            "pedir" => {
                let token = v["token"].as_str().unwrap_or_default();
                let r = serde_json::from_value::<Peticion>(v["p"].clone())
                    .map_err(|_| Regla("Pedido no válido. ¿Están todas las PCs en la misma versión de OPC?".into()))
                    .and_then(|p| self.srv_pedir(token, p));
                let _ = escribir(&mut conn, &resp(r));
            }
            "salir" => {
                self.sesiones.lock().unwrap().remove(v["token"].as_str().unwrap_or_default());
                let _ = escribir(&mut conn, &json!({"ok": true}));
            }
            "copia" => {
                let _ = self.servir_copia(&mut conn, v["pc"].as_str().unwrap_or_default());
            }
            _ => {}
        }
    }

    fn servir_copia(&self, conn: &mut Conn, pc: &str) -> Result<(), String> {
        let pk = {
            let g = self.db.lock().unwrap();
            let c = g.as_ref().filter(|_| self.es_principal());
            let fila = c.and_then(|c| api::custodios(c).ok()).and_then(|l| l.into_iter().find(|f| f.pc == pc));
            fila.and_then(|f| crypto::from_hex32(&f.pk))
        };
        let Some(pk) = pk else {
            let _ = escribir(conn, &json!({"error": "Esta PC no está autorizada como respaldo."}));
            return Ok(());
        };
        let reto = crypto::from_hex32(&azar_hex()).unwrap_or_default();
        escribir(conn, &json!({"reto": crypto::to_hex(&reto)})).map_err(texto_err)?;
        let r = leer(conn, 4096)?;
        let esperado = self.core.net.keys().mac(&pk, &reto).map(|m| crypto::to_hex(&m));
        if esperado.is_none() || r.get("mac").and_then(Value::as_str) != esperado.as_deref() {
            let _ = escribir(conn, &json!({"error": "No se pudo comprobar la identidad de esta PC."}));
            return Ok(());
        }
        let (bytes, e, c) = {
            let g = self.db.lock().unwrap();
            let base = g.as_ref().ok_or("sin base")?;
            let i = self.int.lock().unwrap();
            (db::instantanea(base, &self.dir.join("envio.tmp"))?, i.epoca, i.cambio)
        };
        escribir(conn, &json!({"e": e, "c": c, "bytes": bytes.len()})).map_err(texto_err)?;
        conn.write_all(&bytes).map_err(texto_err)?;
        conn.flush().map_err(texto_err)
    }

    // ------------------------------------------------------------ Lo que usa la pantalla

    fn destino(&self) -> Result<Option<VacPeer>, String> {
        if self.es_principal() {
            return Ok(None);
        }
        let i = self.int.lock().unwrap();
        self.core
            .net
            .vac_peers()
            .into_iter()
            .filter(|p| p.anuncio.r == "p" && Self::confiable(&i, &p.pk))
            .max_by_key(|p| clave_orden(p.anuncio.e, p.anuncio.c, p.id))
            .map(Some)
            .ok_or_else(|| {
                "No se encuentra la PC principal de Control de personal en la red. Probá de nuevo en un momento.".into()
            })
    }

    fn remoto(&self, p: &VacPeer, v: Value) -> Result<Value, String> {
        let mut c = self.conectar(p)?;
        escribir(&mut c, &json!({"vac": v})).map_err(texto_err)?;
        let r = leer(&mut c, MAX_RESPUESTA)?;
        match (r.get("ok"), r.get("error").and_then(Value::as_str)) {
            (_, Some(e)) => Err(e.to_string()),
            (Some(v), None) => Ok(v.clone()),
            _ => Err("Respuesta no válida de la PC principal.".into()),
        }
    }

    pub fn ingresar(&self, usuario: &str, clave: &str) -> Result<SesionCli, String> {
        match self.destino()? {
            None => self.srv_ingresar(usuario, clave).map_err(|e| e.0),
            Some(p) => {
                let v = self.remoto(&p, json!({"op": "ingresar", "usuario": usuario, "clave": clave}))?;
                serde_json::from_value(v).map_err(texto_err)
            }
        }
    }

    pub fn pedir<T: DeserializeOwned>(&self, token: &str, p: Peticion) -> Result<T, String> {
        let v = match self.destino()? {
            None => self.srv_pedir(token, p).map_err(|e| e.0)?,
            Some(peer) => self.remoto(&peer, json!({"op": "pedir", "token": token, "p": p}))?,
        };
        serde_json::from_value(v).map_err(texto_err)
    }

    pub fn salir(&self, token: &str) {
        match self.destino() {
            Ok(None) => {
                self.sesiones.lock().unwrap().remove(token);
            }
            Ok(Some(p)) => {
                let _ = self.remoto(&p, json!({"op": "salir", "token": token}));
            }
            Err(_) => {}
        }
    }

    /// Primera vez en la oficina: crear la base acá con la cuenta de administración.
    pub fn crear_base(&self, usuario: &str, clave: &str, datos: &Obj) -> Result<(), String> {
        let v = self.vista();
        if !v.nadie || self.base().exists() {
            return Err("Ya hay una base de Control de personal en la red.".into());
        }
        let mut c = db::abrir(&self.base()).map_err(texto_err)?;
        let r = (|| -> R<()> {
            let tx = c.transaction()?;
            cuentas::alta(&tx, usuario, clave, true, datos, usuario)?;
            db::guardar_replica(&tx, 1, 1)?;
            tx.commit()?;
            Ok(())
        })();
        drop(c);
        if let Err(e) = r {
            let _ = std::fs::remove_file(self.base());
            return Err(e.0);
        }
        self.asumir(false)
    }

    /// Traer una base existente (por ejemplo la del prototipo web).
    pub fn importar(&self, origen: &Path) -> Result<(), String> {
        let v = self.vista();
        if !v.nadie {
            return Err("Ya hay una base de Control de personal en la red.".into());
        }
        let tmp = self.dir.join("importada.tmp");
        std::fs::copy(origen, &tmp).map_err(texto_err)?;
        let ok = db::verificar(&tmp).and_then(|_| {
            let c = db::abrir(&tmp).map_err(texto_err)?;
            let hay: bool = c
                .query_row("SELECT EXISTS(SELECT 1 FROM auth_user WHERE is_staff=1 AND is_active=1)", [], |r| r.get(0))
                .map_err(texto_err)?;
            if !hay {
                return Err("La base no tiene ninguna cuenta de administración activa.".into());
            }
            Ok(())
        });
        if let Err(e) = ok {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
        std::fs::rename(&tmp, self.base()).map_err(texto_err)?;
        self.asumir(false)
    }
}

impl Servicio {
    /// Solo para pruebas (perfil de prueba + `CHATOPC_VAC_DEMO`): base con personas inventadas.
    fn sembrar_demo(&self) -> Result<(), String> {
        let mut c = db::abrir(&self.base()).map_err(texto_err)?;
        let tx = c.transaction().map_err(texto_err)?;
        super::demo::sembrar(&tx).map_err(|e| e.0)?;
        db::guardar_replica(&tx, 1, 1).map_err(texto_err)?;
        tx.commit().map_err(texto_err)?;
        drop(c);
        self.asumir(false)
    }
}

/// Deja los `n` archivos más nuevos de una carpeta.
fn limpiar(dir: &Path, n: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    v.sort();
    while v.len() > n {
        let _ = std::fs::remove_file(v.remove(0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gana_la_epoca_mayor_y_despues_el_cambio() {
        assert!(clave_orden(2, 0, 9) > clave_orden(1, 500, 1));
        assert!(clave_orden(1, 6, 9) > clave_orden(1, 5, 1));
        // Empate: gana el id menor, para que todos elijan lo mismo.
        assert!(clave_orden(1, 5, 1) > clave_orden(1, 5, 9));
    }

    #[test]
    fn el_mac_solo_coincide_entre_las_dos_pcs() {
        let a = crypto::Keys::from_secret([1; 32]);
        let b = crypto::Keys::from_secret([2; 32]);
        let x = crypto::Keys::from_secret([3; 32]);
        let reto = [7u8; 32];
        assert_eq!(a.mac(&b.public, &reto), b.mac(&a.public, &reto));
        assert_ne!(a.mac(&b.public, &reto), x.mac(&a.public, &reto));
    }
}
