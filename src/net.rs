//! Red de OPC (sin servidor).
//!
//! - Descubrimiento: cada instancia emite cada 2 s un "beacon" UDP por broadcast
//!   en el puerto 47800 con su id, nombre, estado, versión y puerto TCP.
//!   Quien deja de emitir durante 7 s se da por desconectado.
//! - Todo lo demás va por TCP, una conexión por envío, en líneas JSON:
//!   `{"opc": Packet}` desde la v0.3; las versiones 0.1/0.2 hablan `WireMsg`
//!   y se las sigue entendiendo (y se les escribe en su formato).
//! - Sincronización: al aparecer un compañero se le piden los mensajes de los
//!   canales que nos falten, así nadie se pierde lo hablado mientras no estaba.
//! - Archivos: los sirve su autor o cualquiera que ya los haya descargado.
//! - Actualizaciones: el ejecutable firmado se pide al compañero (`update.rs`).
//! - Cifrado: con quienes anuncian clave pública (v0.4+) todo va cifrado (`crypto.rs`).
//! - Otras subredes: además del broadcast, beacons directos a las IPs o nombres
//!   configurados a mano y a quien nos llegue desde fuera de nuestra red.

use crate::crypto::{self, BufConn, Hello, Keys};
use crate::store::{ChannelMeta, Conv, GroupMeta, Message, Status, Store};
use crate::update::{self, SigFile};
use eframe::egui;
use serde::{Deserialize, Serialize};
use socket2::{Domain, Protocol, Socket, Type};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, BufRead, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub const DISCOVERY_PORT: u16 = 47800;

/// Puerto de descubrimiento. `CHATOPC_PUERTO` lo cambia solo para pruebas, así
/// una instancia de prueba no aparece en la red real de la oficina.
fn discovery_port() -> u16 {
    static PORT: std::sync::OnceLock<u16> = std::sync::OnceLock::new();
    *PORT.get_or_init(|| std::env::var("CHATOPC_PUERTO").ok().and_then(|p| p.parse().ok()).unwrap_or(DISCOVERY_PORT))
}
const APP_TAG: &str = "ofichat/1";
const BEACON_EVERY: Duration = Duration::from_secs(2);
const PEER_TIMEOUT: Duration = Duration::from_secs(7);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_INCOMING_BYTES: u64 = 256 * 1024;
const MAX_SYNC_BYTES: u64 = 64 * 1024 * 1024;
const MAX_UPDATE_BYTES: u64 = 200 * 1024 * 1024;
pub const MAX_TEXT_CHARS: usize = 4000;
/// Primera versión con el protocolo nuevo.
const PROTO_V3: &str = "0.3.0";
const NO_FILE: &str = "Ese PC no tiene el archivo";

// ---------------------------------------------------------------- Formatos

#[derive(Serialize, Deserialize)]
struct Beacon {
    app: String,
    id: u64,
    name: String,
    tcp_port: u16,
    #[serde(default)]
    bye: bool,
    #[serde(default = "old_version")]
    version: String,
    #[serde(default)]
    signed: bool,
    #[serde(default)]
    status: Status,
    /// Clave pública X25519 (hex) para cifrar; vacía en versiones anteriores.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pk: String,
    /// Estado con texto ("Vuelvo 15 hs"), v0.6+.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    note: String,
    /// Vacaciones: este PC tiene la base (principal) o una copia (respaldo), v0.9+.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    vac: Option<VacAnuncio>,
}

/// Lo que anuncia un PC que guarda la base de Vacaciones.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VacAnuncio {
    /// "p": principal (la que atiende); "c": copia de respaldo.
    pub r: String,
    /// Época: sube cada vez que otro PC toma el relevo.
    pub e: u64,
    /// Número de cambio dentro de la época.
    pub c: u64,
}

/// Un PC con Vacaciones, visto desde acá.
#[derive(Clone, Debug)]
pub struct VacPeer {
    pub id: u64,
    pub name: String,
    pub addr: SocketAddr,
    pub pk: [u8; 32],
    pub anuncio: VacAnuncio,
}

type VacHandler = Box<dyn Fn(Conn, serde_json::Value) + Send + Sync>;
static VAC_HANDLER: std::sync::OnceLock<VacHandler> = std::sync::OnceLock::new();

/// Quién atiende los pedidos `{"vac": …}` que llegan por la red (solo cifrados).
pub fn set_vac_handler(f: VacHandler) {
    let _ = VAC_HANDLER.set(f);
}

#[derive(Deserialize)]
struct VacEnvelope {
    vac: serde_json::Value,
}

/// Pedidos de Vacaciones: hasta 8 MiB (un adjunto de 5 MiB en base64).
pub const MAX_VAC_BYTES: u64 = 8 * 1024 * 1024;

fn old_version() -> String {
    "0.1.0".into()
}

/// Formato de mensaje de las versiones 0.1 y 0.2.
#[derive(Clone, Serialize, Deserialize)]
pub struct WireMsg {
    pub from_id: u64,
    pub from_name: String,
    pub text: String,
    pub private: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum Packet {
    /// Mensaje nuevo o actualizado (reacciones, votos, fijado). En caja porque
    /// un mensaje ocupa mucho más que el resto de los paquetes.
    Msg {
        msg: Box<Message>,
    },
    Channel {
        id: String,
        created: i64,
    },
    Typing {
        from: u64,
        conv: Conv,
    },
    Read {
        from: u64,
        conv: Conv,
        up_to: i64,
    },
    SyncRequest {
        from: u64,
        since: i64,
    },
    FileRequest {
        file_id: u64,
        #[serde(default)]
        from: u64,
    },
    /// Permisos de un canal (solo lectura, administradores).
    Meta {
        id: String,
        meta: ChannelMeta,
    },
    /// Canal eliminado (v0.5+). `by`: quién lo eliminó.
    ChannelDeleted {
        id: String,
        ts: i64,
        by: u64,
    },
    /// Datos de un grupo privado (v0.5+): solo se mandan a sus integrantes.
    Group {
        id: u64,
        meta: GroupMeta,
    },
    /// Foto de perfil de `from` (v0.5.1+): PNG de 96×96 en hexadecimal; vacía = la quitó.
    Avatar {
        from: u64,
        ts: i64,
        png: String,
    },
}

#[derive(Serialize, Deserialize)]
struct Envelope {
    opc: Packet,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "t")]
enum SyncItem {
    Channel { id: String, created: i64 },
    Msg { msg: Box<Message> },
    Meta { id: String, meta: ChannelMeta },
    ChannelDeleted { id: String, ts: i64 },
    Group { id: u64, meta: GroupMeta },
}

#[derive(Serialize, Deserialize)]
struct UpdateRequest {
    update_request: bool,
}

#[derive(Serialize, Deserialize)]
struct UpdateHeader {
    ok: bool,
    #[serde(default)]
    size: u64,
    sig: Option<SigFile>,
}

#[derive(Serialize, Deserialize)]
struct FileHeader {
    ok: bool,
    #[serde(default)]
    size: u64,
}

// ---------------------------------------------------------------- Eventos y estado

pub enum NetEvent {
    Packet(Packet),
    Legacy(WireMsg),
    PeerJoined(u64),
    PeerLeft(u64, String),
    Delivered { conv: Conv, msg_id: u64, ok: bool },
    Synced(Box<SyncResult>),
    FileDone { conv: Conv, msg_id: u64, result: Result<PathBuf, String> },
}

#[derive(Clone)]
pub enum UpdateStatus {
    Idle,
    Downloading { from: String, progress: f32 },
    Installing,
    Failed(String),
}

#[derive(Clone)]
pub struct PeerInfo {
    pub id: u64,
    pub name: String,
    pub status: Status,
    /// Estado con texto (vacío si no puso nada).
    pub note: String,
    pub legacy: bool,
    /// Las conexiones con este compañero van cifradas.
    pub secure: bool,
    pub version: String,
}

struct Peer {
    name: String,
    addr: SocketAddr,
    last_seen: Instant,
    version: String,
    signed: bool,
    status: Status,
    note: String,
    pk: Option<[u8; 32]>,
    vac: Option<VacAnuncio>,
}

impl Peer {
    fn legacy(&self) -> bool {
        update::parse_version(&self.version) < update::parse_version(PROTO_V3)
    }

    fn info(&self, id: u64) -> PeerInfo {
        PeerInfo {
            id,
            name: self.name.clone(),
            status: self.status,
            note: self.note.clone(),
            legacy: self.legacy(),
            secure: self.pk.is_some(),
            version: self.version.clone(),
        }
    }
}

struct Shared {
    my_id: u64,
    my_name: String,
    status: Status,
    note: String,
    tcp_port: u16,
    signed: bool,
    peers: HashMap<u64, Peer>,
    keys: Arc<Keys>,
    /// IPs o nombres de PC configurados a mano.
    manual: Vec<String>,
    /// Compañeros que nos llegaron desde otra subred: se les responde directo.
    learned: HashSet<Ipv4Addr>,
    vac: Option<VacAnuncio>,
}

pub struct Net {
    shared: Arc<Mutex<Shared>>,
    store: Arc<Mutex<Store>>,
    events: Sender<NetEvent>,
    udp: UdpSocket,
    ctx: egui::Context,
    update: Arc<Mutex<UpdateStatus>>,
    downloads: Arc<Mutex<HashMap<u64, f32>>>,
}

fn notify(tx: &Sender<NetEvent>, ctx: &egui::Context, ev: NetEvent) {
    let _ = tx.send(ev);
    ctx.request_repaint();
}

fn envelope_line(p: &Packet) -> Option<String> {
    let mut line = serde_json::to_string(&Envelope { opc: p.clone() }).ok()?;
    line.push('\n');
    Some(line)
}

/// Algo que se puede leer y escribir: una conexión TCP, cifrada o no.
pub trait Stream: Read + Write + Send {}
impl<T: Read + Write + Send> Stream for T {}

/// Conexión lista para leer líneas y bytes y para escribir.
pub type Conn = BufConn<Box<dyn Stream>>;

/// Conecta con un compañero. Si anunció clave pública, la conexión va cifrada.
fn connect(addr: SocketAddr, pk: Option<[u8; 32]>, timeout: Duration, read_timeout: u64) -> io::Result<Conn> {
    let s = TcpStream::connect_timeout(&addr, timeout)?;
    s.set_read_timeout(Some(Duration::from_secs(read_timeout)))?;
    s.set_write_timeout(Some(Duration::from_secs(30)))?;
    let inner: Box<dyn Stream> = match pk {
        Some(pk) => Box::new(crypto::initiate(BufConn::new(s), &pk)?),
        None => Box::new(s),
    };
    Ok(BufConn::new(inner))
}

fn send_line(addr: SocketAddr, pk: Option<[u8; 32]>, line: &str) -> io::Result<()> {
    let mut c = connect(addr, pk, CONNECT_TIMEOUT, 5)?;
    c.write_all(line.as_bytes())?;
    c.flush()
}

// ---------------------------------------------------------------- Arranque

pub fn start(
    my_id: u64,
    name: String,
    status: Status,
    store: Arc<Mutex<Store>>,
    ctx: egui::Context,
) -> io::Result<(Net, Receiver<NetEvent>)> {
    let (secret, manual, note) = {
        let mut st = store.lock().unwrap();
        (st.secret_key(), st.cfg.manual_peers.clone(), st.cfg.status_note.clone())
    };
    let store_for_net = store.clone();
    let keys = Arc::new(Keys::from_secret(secret));
    let (tx, rx) = mpsc::channel();

    let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    let tcp_port = listener.local_addr()?.port();
    let udp = discovery_socket()?;

    let shared = Arc::new(Mutex::new(Shared {
        my_id,
        my_name: name,
        status,
        note,
        tcp_port,
        signed: update::own_package().is_some(),
        peers: HashMap::new(),
        keys: keys.clone(),
        manual,
        learned: HashSet::new(),
        vac: None,
    }));

    {
        let (tx, ctx) = (tx.clone(), ctx.clone());
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (tx, ctx, store, keys) = (tx.clone(), ctx.clone(), store.clone(), keys.clone());
                thread::spawn(move || handle_connection(stream, &tx, &ctx, &store, &keys));
            }
        });
    }
    {
        let (tx, ctx, shared, udp) = (tx.clone(), ctx.clone(), shared.clone(), udp.try_clone()?);
        thread::spawn(move || receive_beacons(udp, &shared, &tx, &ctx));
    }
    {
        let (tx, ctx, shared, udp) = (tx.clone(), ctx.clone(), shared.clone(), udp.try_clone()?);
        thread::spawn(move || {
            let mut direct = Vec::new();
            let mut resolved: Option<(Instant, Vec<String>)> = None;
            loop {
                // Las direcciones manuales se vuelven a resolver cada 30 s (o al cambiarlas).
                let manual = shared.lock().unwrap().manual.clone();
                let stale =
                    resolved.as_ref().is_none_or(|(t, list)| t.elapsed() > Duration::from_secs(30) || *list != manual);
                if stale {
                    direct = resolve_manual(&manual);
                    resolved = Some((Instant::now(), manual));
                }
                send_beacon_to(&udp, &shared, false, &direct);
                prune_peers(&shared, &tx, &ctx);
                thread::sleep(BEACON_EVERY);
            }
        });
    }

    let net = Net {
        shared,
        store: store_for_net,
        events: tx,
        udp,
        ctx,
        update: Arc::new(Mutex::new(UpdateStatus::Idle)),
        downloads: Arc::new(Mutex::new(HashMap::new())),
    };
    Ok((net, rx))
}

fn discovery_socket() -> io::Result<UdpSocket> {
    let sock = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    sock.set_reuse_address(true)?;
    sock.set_broadcast(true)?;
    sock.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, discovery_port())).into())?;
    Ok(sock.into())
}

/// Broadcast general más el de cada interfaz (Wi-Fi, cable…).
fn broadcast_targets() -> Vec<SocketAddr> {
    let mut targets = vec![SocketAddr::from((Ipv4Addr::BROADCAST, discovery_port()))];
    if let Ok(ifaces) = if_addrs::get_if_addrs() {
        for iface in ifaces.into_iter().filter(|i| !i.is_loopback()) {
            if let if_addrs::IfAddr::V4(v4) = iface.addr {
                if let Some(b) = v4.broadcast {
                    let addr = SocketAddr::from((b, discovery_port()));
                    if !targets.contains(&addr) {
                        targets.push(addr);
                    }
                }
            }
        }
    }
    targets
}

/// IP local más probable de la red de la oficina.
pub fn local_ip() -> Option<String> {
    let ips: Vec<Ipv4Addr> = if_addrs::get_if_addrs()
        .ok()?
        .into_iter()
        .filter(|i| !i.is_loopback())
        .filter_map(|i| match i.addr {
            if_addrs::IfAddr::V4(v4) => Some(v4.ip),
            _ => None,
        })
        .filter(|ip| !ip.is_link_local())
        .collect();
    let rank = |ip: &Ipv4Addr| match ip.octets() {
        [192, 168, ..] => 0,
        [10, ..] => 1,
        [172, ..] => 2,
        _ => 3,
    };
    ips.into_iter().min_by_key(rank).map(|ip| ip.to_string())
}

/// Redes IPv4 de este PC (ip, máscara), para saber si alguien está en otra subred.
fn local_nets() -> Vec<(u32, u32)> {
    if_addrs::get_if_addrs()
        .map(|list| {
            list.into_iter()
                .filter_map(|i| match i.addr {
                    if_addrs::IfAddr::V4(v4) => Some((u32::from(v4.ip), u32::from(v4.netmask))),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

fn in_local_net(ip: Ipv4Addr, nets: &[(u32, u32)]) -> bool {
    let ip = u32::from(ip);
    nets.iter().any(|(net, mask)| ip & mask == net & mask)
}

/// Resuelve "192.168.5.20" o "PC-COMPRAS" a direcciones IPv4.
fn resolve_manual(list: &[String]) -> Vec<Ipv4Addr> {
    let mut out = Vec::new();
    for entry in list {
        let host = entry.trim();
        if host.is_empty() {
            continue;
        }
        if let Ok(ip) = host.parse::<Ipv4Addr>() {
            out.push(ip);
        } else if let Ok(addrs) = (host, 0).to_socket_addrs() {
            out.extend(addrs.filter_map(|a| match a.ip() {
                IpAddr::V4(v4) => Some(v4),
                IpAddr::V6(_) => None,
            }));
        }
    }
    out
}

fn send_beacon(udp: &UdpSocket, shared: &Mutex<Shared>, bye: bool) {
    send_beacon_to(udp, shared, bye, &[]);
}

fn send_beacon_to(udp: &UdpSocket, shared: &Mutex<Shared>, bye: bool, direct: &[Ipv4Addr]) {
    let (beacon, learned) = {
        let s = shared.lock().unwrap();
        let beacon = Beacon {
            app: APP_TAG.into(),
            id: s.my_id,
            name: s.my_name.clone(),
            tcp_port: s.tcp_port,
            bye,
            version: update::VERSION.into(),
            signed: s.signed,
            status: s.status,
            pk: crypto::to_hex(&s.keys.public),
            note: s.note.clone(),
            vac: s.vac.clone(),
        };
        (beacon, s.learned.iter().copied().collect::<Vec<_>>())
    };
    let Ok(bytes) = serde_json::to_vec(&beacon) else { return };
    for target in broadcast_targets() {
        let _ = udp.send_to(&bytes, target);
    }
    for ip in direct.iter().chain(learned.iter()) {
        let _ = udp.send_to(&bytes, SocketAddr::from((*ip, discovery_port())));
    }
}

fn receive_beacons(udp: UdpSocket, shared: &Mutex<Shared>, tx: &Sender<NetEvent>, ctx: &egui::Context) {
    let mut buf = [0u8; 2048];
    let mut nets = local_nets();
    let mut nets_at = Instant::now();
    loop {
        let Ok((n, src)) = udp.recv_from(&mut buf) else { continue };
        let Ok(b) = serde_json::from_slice::<Beacon>(&buf[..n]) else { continue };
        if b.app != APP_TAG {
            continue;
        }
        if nets_at.elapsed() > Duration::from_secs(30) {
            nets = local_nets();
            nets_at = Instant::now();
        }
        let foreign = match src.ip() {
            IpAddr::V4(v4) if !v4.is_loopback() && !in_local_net(v4, &nets) => Some(v4),
            _ => None,
        };
        let event = {
            let mut s = shared.lock().unwrap();
            if b.id == s.my_id {
                continue;
            }
            if let Some(ip) = foreign {
                if b.bye {
                    s.learned.remove(&ip);
                } else if s.learned.len() < 256 {
                    s.learned.insert(ip);
                }
            }
            if b.bye {
                s.peers.remove(&b.id).map(|p| NetEvent::PeerLeft(b.id, p.name))
            } else {
                let addr = SocketAddr::new(src.ip(), b.tcp_port);
                let name: String = b.name.chars().take(40).collect();
                let is_new = !s.peers.contains_key(&b.id);
                let peer = s.peers.entry(b.id).or_insert_with(|| Peer {
                    name: String::new(),
                    addr,
                    last_seen: Instant::now(),
                    version: String::new(),
                    signed: false,
                    status: Status::Disponible,
                    note: String::new(),
                    pk: None,
                    vac: None,
                });
                peer.last_seen = Instant::now();
                peer.pk = crypto::from_hex32(&b.pk);
                peer.addr = addr;
                peer.name = name;
                peer.version = b.version;
                peer.signed = b.signed;
                peer.status = b.status;
                peer.note = b.note.chars().take(60).collect();
                peer.vac = b.vac;
                is_new.then_some(NetEvent::PeerJoined(b.id))
            }
        };
        match event {
            Some(ev) => notify(tx, ctx, ev),
            None => ctx.request_repaint(),
        }
    }
}

fn prune_peers(shared: &Mutex<Shared>, tx: &Sender<NetEvent>, ctx: &egui::Context) {
    let gone: Vec<(u64, String)> = {
        let mut s = shared.lock().unwrap();
        let now = Instant::now();
        let ids: Vec<u64> =
            s.peers.iter().filter(|(_, p)| now.duration_since(p.last_seen) > PEER_TIMEOUT).map(|(id, _)| *id).collect();
        let gone: Vec<(u64, String, SocketAddr)> =
            ids.into_iter().filter_map(|id| s.peers.remove(&id).map(|p| (id, p.name, p.addr))).collect();
        for (_, _, addr) in &gone {
            if let IpAddr::V4(v4) = addr.ip() {
                s.learned.remove(&v4);
            }
        }
        gone.into_iter().map(|(id, name, _)| (id, name)).collect()
    };
    for (id, name) in gone {
        notify(tx, ctx, NetEvent::PeerLeft(id, name));
    }
}

// ---------------------------------------------------------------- Conexiones entrantes

/// Lee una línea de como mucho `max` bytes (sin el salto). `None` al terminar.
pub fn read_line_limited(r: &mut impl BufRead, max: u64) -> io::Result<Option<String>> {
    let mut buf = Vec::new();
    let n = r.by_ref().take(max).read_until(b'\n', &mut buf)?;
    if n == 0 {
        return Ok(None);
    }
    if buf.last() != Some(&b'\n') && n as u64 >= max {
        return Err(io::Error::other("línea demasiado larga"));
    }
    while matches!(buf.last(), Some(b'\n' | b'\r')) {
        buf.pop();
    }
    String::from_utf8(buf).map(Some).map_err(io::Error::other)
}

fn handle_connection(stream: TcpStream, tx: &Sender<NetEvent>, ctx: &egui::Context, store: &Mutex<Store>, keys: &Keys) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(60)));
    let mut plain = BufConn::new(stream);
    let Ok(Some(first)) = read_line_limited(&mut plain, MAX_INCOMING_BYTES) else { return };
    // ¿Conexión cifrada? Entonces el resto llega dentro del canal cifrado.
    let (mut conn, mut pending, secure): (Conn, Option<String>, bool) = match serde_json::from_str::<Hello>(&first) {
        Ok(hello) if hello.cifrado == 1 => match crypto::accept(plain, &hello, keys) {
            Ok(sec) => (BufConn::new(Box::new(sec)), None, true),
            Err(_) => return,
        },
        _ => (BufConn::new(Box::new(plain)), Some(first), false),
    };
    // Los pedidos de Vacaciones pueden traer un adjunto: línea más larga, solo cifrada.
    let max = if secure { MAX_VAC_BYTES } else { MAX_INCOMING_BYTES };
    loop {
        let line = match pending.take() {
            Some(l) => l,
            None => match read_line_limited(&mut conn, max) {
                Ok(Some(l)) => l,
                _ => return,
            },
        };
        // Solo los pedidos de Vacaciones pueden pasar del límite de siempre.
        if line.len() as u64 > MAX_INCOMING_BYTES && !line.starts_with("{\"vac\"") {
            return;
        }
        if let Ok(Envelope { opc }) = serde_json::from_str::<Envelope>(&line) {
            match opc {
                Packet::SyncRequest { from, since } => return serve_sync(conn, store, from, since),
                Packet::FileRequest { file_id, from } => return serve_file(conn, store, file_id, from),
                other => notify(tx, ctx, NetEvent::Packet(other)),
            }
        } else if let Ok(mut msg) = serde_json::from_str::<WireMsg>(&line) {
            msg.text = msg.text.chars().take(MAX_TEXT_CHARS).collect();
            msg.from_name = msg.from_name.chars().take(40).collect();
            notify(tx, ctx, NetEvent::Legacy(msg));
        } else if let Ok(UpdateRequest { update_request: true }) = serde_json::from_str(&line) {
            return serve_update(conn);
        } else if let Ok(VacEnvelope { vac }) = serde_json::from_str::<VacEnvelope>(&line) {
            if let (true, Some(h)) = (secure, VAC_HANDLER.get()) {
                h(conn, vac);
            }
            return;
        }
    }
}

fn serve_sync(w: Conn, store: &Mutex<Store>, from: u64, since: i64) {
    let (channels, messages, meta, deleted, groups) = {
        let st = store.lock().unwrap();
        let (c, m) = st.sync_payload(since, from);
        (c, m, st.all_meta(), st.all_deleted_channels(), st.groups_for(from))
    };
    let mut out = io::BufWriter::with_capacity(60 * 1024, w);
    // Borrados y grupos antes que los mensajes: así quien recibe ya sabe qué
    // canales descartar y de qué grupos es integrante. Las versiones viejas
    // ignoran esas líneas.
    let items = deleted
        .into_iter()
        .map(|(id, ts)| SyncItem::ChannelDeleted { id, ts })
        .chain(groups.into_iter().map(|(id, meta)| SyncItem::Group { id, meta }))
        .chain(channels.into_iter().map(|(id, created)| SyncItem::Channel { id, created }))
        .chain(meta.into_iter().map(|(id, meta)| SyncItem::Meta { id, meta }))
        .chain(messages.into_iter().map(|msg| SyncItem::Msg { msg: Box::new(msg) }));
    for item in items {
        let Ok(mut line) = serde_json::to_string(&item) else { continue };
        line.push('\n');
        if out.write_all(line.as_bytes()).is_err() {
            return;
        }
    }
    let _ = out.flush();
}

fn serve_file(w: Conn, store: &Mutex<Store>, file_id: u64, requester: u64) {
    let mut w = io::BufWriter::with_capacity(60 * 1024, w);
    let path = store.lock().unwrap().file_path_for(file_id, requester);
    let file = path.and_then(|p| File::open(p).ok());
    let size = file.as_ref().and_then(|f| f.metadata().ok()).map(|m| m.len());
    let header = match (&file, size) {
        (Some(_), Some(size)) => FileHeader { ok: true, size },
        _ => FileHeader { ok: false, size: 0 },
    };
    let Ok(mut line) = serde_json::to_string(&header) else { return };
    line.push('\n');
    if w.write_all(line.as_bytes()).is_err() {
        return;
    }
    if let Some(mut f) = file {
        let _ = io::copy(&mut f, &mut w);
    }
    let _ = w.flush();
}

fn serve_update(w: Conn) {
    let mut w = io::BufWriter::with_capacity(60 * 1024, w);
    let (header, body) = match update::own_package() {
        Some((bytes, sig)) => (UpdateHeader { ok: true, size: bytes.len() as u64, sig: Some(sig) }, bytes),
        None => (UpdateHeader { ok: false, size: 0, sig: None }, Vec::new()),
    };
    let Ok(mut line) = serde_json::to_string(&header) else { return };
    line.push('\n');
    let _ = w.write_all(line.as_bytes()).and_then(|_| w.write_all(&body)).and_then(|_| w.flush());
}

// ---------------------------------------------------------------- Descargas salientes

fn request(addr: SocketAddr, pk: Option<[u8; 32]>, packet: &Packet, read_timeout: u64) -> io::Result<Conn> {
    let mut c = connect(addr, pk, Duration::from_secs(3), read_timeout)?;
    let line = envelope_line(packet).ok_or_else(|| io::Error::other("paquete inválido"))?;
    c.write_all(line.as_bytes())?;
    c.flush()?;
    Ok(c)
}

fn read_header_line(reader: &mut Conn) -> io::Result<String> {
    read_line_limited(reader, 16 * 1024)?.ok_or_else(|| io::ErrorKind::UnexpectedEof.into())
}

/// Lo que trae una sincronización con un compañero.
#[derive(Default)]
pub struct SyncResult {
    pub channels: Vec<(String, i64)>,
    pub messages: Vec<Message>,
    pub meta: Vec<(String, ChannelMeta)>,
    pub deleted: Vec<(String, i64)>,
    pub groups: Vec<(u64, GroupMeta)>,
}

fn do_sync(addr: SocketAddr, pk: Option<[u8; 32]>, me: u64, since: i64) -> io::Result<SyncResult> {
    let reader = request(addr, pk, &Packet::SyncRequest { from: me, since }, 15)?;
    let mut r = SyncResult::default();
    for line in reader.take(MAX_SYNC_BYTES).lines() {
        match serde_json::from_str::<SyncItem>(&line?) {
            Ok(SyncItem::Channel { id, created }) => r.channels.push((id, created)),
            Ok(SyncItem::Msg { msg }) => r.messages.push(*msg),
            Ok(SyncItem::Meta { id, meta: m }) => r.meta.push((id, m)),
            Ok(SyncItem::ChannelDeleted { id, ts }) => r.deleted.push((id, ts)),
            Ok(SyncItem::Group { id, meta }) => r.groups.push((id, meta)),
            Err(_) => {}
        }
    }
    Ok(r)
}

/// Nombre de archivo seguro: sin carpetas ni caracteres prohibidos en Windows.
pub fn safe_file_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let clean: String = base.chars().map(|c| if "<>:\"|?*".contains(c) || c.is_control() { '_' } else { c }).collect();
    let clean = clean.trim().trim_matches('.').to_string();
    if clean.is_empty() {
        "archivo".into()
    } else {
        clean.chars().take(150).collect()
    }
}

pub fn downloads_dir() -> PathBuf {
    dirs::download_dir()
        .unwrap_or_else(|| PathBuf::from(std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into())))
        // Nombre de carpeta de siempre (de antes de la marca OPC): así nadie pierde lo ya bajado.
        .join("Chat OPC")
}

/// "informe.pdf" → "informe (1).pdf" si ya existe.
fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let p = Path::new(name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (1..).map(|i| dir.join(format!("{stem} ({i}){ext}"))).find(|c| !c.exists()).expect("siempre hay un nombre libre")
}

#[allow(clippy::too_many_arguments)]
fn do_download(
    addr: SocketAddr,
    pk: Option<[u8; 32]>,
    me: u64,
    file_id: u64,
    name: &str,
    dir: &Path,
    progress: &Mutex<HashMap<u64, f32>>,
    msg_id: u64,
    ctx: &egui::Context,
) -> Result<PathBuf, String> {
    let net_err = |e: io::Error| format!("Error de red: {e}");
    let mut reader = request(addr, pk, &Packet::FileRequest { file_id, from: me }, 20).map_err(net_err)?;
    let header: FileHeader = serde_json::from_str(&read_header_line(&mut reader).map_err(net_err)?)
        .map_err(|_| "Respuesta no válida".to_string())?;
    if !header.ok {
        return Err(NO_FILE.into());
    }

    std::fs::create_dir_all(dir).map_err(|e| format!("No se pudo crear {}: {e}", dir.display()))?;
    let dest = unique_path(dir, &safe_file_name(name));
    let part = PathBuf::from(format!("{}.descargando", dest.display()));
    let result = (|| -> Result<(), String> {
        let mut out = File::create(&part).map_err(|e| format!("No se pudo guardar: {e}"))?;
        let mut buf = vec![0u8; 256 * 1024];
        let mut done: u64 = 0;
        while done < header.size {
            let want = buf.len().min((header.size - done) as usize);
            let n = reader.read(&mut buf[..want]).map_err(net_err)?;
            if n == 0 {
                return Err("La descarga se cortó".into());
            }
            out.write_all(&buf[..n]).map_err(|e| format!("No se pudo guardar: {e}"))?;
            done += n as u64;
            progress.lock().unwrap().insert(msg_id, done as f32 / header.size.max(1) as f32);
            ctx.request_repaint();
        }
        Ok(())
    })();
    match result {
        Ok(()) => {
            std::fs::rename(&part, &dest).map_err(|e| format!("No se pudo guardar: {e}"))?;
            Ok(dest)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

fn download_update(
    addr: SocketAddr,
    pk: Option<[u8; 32]>,
    status: &Mutex<UpdateStatus>,
    from: &str,
    ctx: &egui::Context,
) -> Result<(Vec<u8>, SigFile), String> {
    let net_err = |e: io::Error| format!("Error de red con {from}: {e}");
    let mut reader = connect(addr, pk, Duration::from_secs(3), 20).map_err(net_err)?;
    reader.write_all(b"{\"update_request\":true}\n").map_err(net_err)?;
    reader.flush().map_err(net_err)?;
    let header: UpdateHeader = serde_json::from_str(&read_header_line(&mut reader).map_err(net_err)?)
        .map_err(|_| format!("{from} envió una respuesta no válida"))?;
    let sig = match header.sig {
        Some(sig) if header.ok => sig,
        _ => return Err(format!("{from} no tiene una versión firmada para compartir")),
    };
    if !update::is_newer(&sig.version, update::VERSION) {
        return Err("Ya tienes la última versión".into());
    }
    if header.size == 0 || header.size > MAX_UPDATE_BYTES {
        return Err("Tamaño de actualización no válido".into());
    }

    let total = header.size as usize;
    let mut bytes = Vec::with_capacity(total);
    let mut chunk = vec![0u8; 64 * 1024];
    while bytes.len() < total {
        let want = chunk.len().min(total - bytes.len());
        let n = reader.read(&mut chunk[..want]).map_err(net_err)?;
        if n == 0 {
            return Err(format!("La descarga desde {from} se cortó"));
        }
        bytes.extend_from_slice(&chunk[..n]);
        *status.lock().unwrap() =
            UpdateStatus::Downloading { from: from.to_string(), progress: bytes.len() as f32 / total as f32 };
        ctx.request_repaint();
    }
    update::verify(&bytes, &sig)?;
    Ok((bytes, sig))
}

// ---------------------------------------------------------------- API para la interfaz

impl Net {
    pub fn set_name(&self, name: String) {
        self.shared.lock().unwrap().my_name = name;
        send_beacon(&self.udp, &self.shared, false);
    }

    pub fn set_note(&self, note: String) {
        let changed = {
            let mut s = self.shared.lock().unwrap();
            let changed = s.note != note;
            s.note = note;
            changed
        };
        if changed {
            send_beacon(&self.udp, &self.shared, false);
        }
    }

    pub fn set_status(&self, status: Status) {
        let changed = {
            let mut s = self.shared.lock().unwrap();
            let changed = s.status != status;
            s.status = status;
            changed
        };
        if changed {
            send_beacon(&self.udp, &self.shared, false);
        }
    }

    pub fn set_manual_peers(&self, list: Vec<String>) {
        self.shared.lock().unwrap().manual = list;
    }

    /// Compañeros conectados, ordenados por nombre.
    pub fn peers(&self) -> Vec<PeerInfo> {
        let s = self.shared.lock().unwrap();
        let mut list: Vec<PeerInfo> = s.peers.iter().map(|(id, p)| p.info(*id)).collect();
        list.sort_by_key(|p| p.name.to_lowercase());
        list
    }

    pub fn peer(&self, id: u64) -> Option<PeerInfo> {
        let s = self.shared.lock().unwrap();
        s.peers.get(&id).map(|p| p.info(id))
    }

    fn addr_of(&self, id: u64) -> Option<(SocketAddr, Option<[u8; 32]>)> {
        self.shared.lock().unwrap().peers.get(&id).map(|p| (p.addr, p.pk))
    }

    /// Envía un paquete a varios compañeros (los de versión antigua se omiten).
    /// Con `track`, avisa con `Delivered` si llegó o no.
    pub fn send_to(&self, ids: &[u64], packet: &Packet, track: Option<(Conv, u64)>) {
        let Some(line) = envelope_line(packet) else { return };
        let targets: Vec<(SocketAddr, Option<[u8; 32]>)> = {
            let s = self.shared.lock().unwrap();
            ids.iter().filter_map(|id| s.peers.get(id)).filter(|p| !p.legacy()).map(|p| (p.addr, p.pk)).collect()
        };
        if targets.is_empty() {
            if let Some((conv, msg_id)) = track {
                notify(&self.events, &self.ctx, NetEvent::Delivered { conv, msg_id, ok: false });
            }
            return;
        }
        for (addr, pk) in targets {
            let (line, tx, ctx, track) = (line.clone(), self.events.clone(), self.ctx.clone(), track.clone());
            thread::spawn(move || {
                let ok = send_line(addr, pk, &line).is_ok();
                if let Some((conv, msg_id)) = track {
                    notify(&tx, &ctx, NetEvent::Delivered { conv, msg_id, ok });
                }
            });
        }
    }

    /// A todos los conectados con versión nueva.
    pub fn broadcast(&self, packet: &Packet) {
        let ids: Vec<u64> = self.shared.lock().unwrap().peers.keys().copied().collect();
        self.send_to(&ids, packet, None);
    }

    /// Mensaje de texto a un compañero con versión 0.1/0.2 (solo #general y privados).
    pub fn send_legacy(&self, id: u64, msg: WireMsg) {
        let Some((addr, _)) = self.addr_of(id) else { return };
        let Ok(mut line) = serde_json::to_string(&msg) else { return };
        line.push('\n');
        thread::spawn(move || {
            let _ = send_line(addr, None, &line);
        });
    }

    pub fn legacy_peers(&self) -> Vec<u64> {
        let s = self.shared.lock().unwrap();
        s.peers.iter().filter(|(_, p)| p.legacy()).map(|(id, _)| *id).collect()
    }

    pub fn request_sync(&self, peer: u64, since: i64) {
        let Some((addr, pk)) = self.addr_of(peer) else { return };
        if self.peer(peer).is_some_and(|p| p.legacy) {
            return;
        }
        let me = self.shared.lock().unwrap().my_id;
        let (tx, ctx) = (self.events.clone(), self.ctx.clone());
        thread::spawn(move || {
            if let Ok(result) = do_sync(addr, pk, me, since) {
                notify(&tx, &ctx, NetEvent::Synced(Box::new(result)));
            }
        });
    }

    /// ¿Hay alguien conectado que pueda tener este archivo? `audience` es
    /// `Store::audience` de la conversación (None = canal, cualquiera).
    ///
    /// No toma el candado de `Store` a propósito: la interfaz lo llama mientras
    /// dibuja los mensajes con ese candado tomado, y volver a pedirlo trababa la
    /// app para siempre (v0.5.0–0.6.0, al abrir un chat con un archivo sin bajar).
    pub fn anyone_for(&self, audience: Option<&[u64]>) -> bool {
        let s = self.shared.lock().unwrap();
        s.peers.iter().any(|(id, p)| !p.legacy() && audience.as_ref().is_none_or(|a| a.contains(id)))
    }

    /// Descarga un archivo: primero de su autor y, si no está o ya no lo tiene,
    /// de cualquier compañero conectado que lo haya descargado antes.
    pub fn download_file(&self, author: u64, conv: Conv, msg_id: u64, file_id: u64, name: String, dir: PathBuf) {
        if self.downloads.lock().unwrap().contains_key(&msg_id) {
            return;
        }
        let audience = self.store.lock().unwrap().audience(&conv);
        let (me, candidates) = {
            let s = self.shared.lock().unwrap();
            let allowed = |id: &u64| audience.as_ref().is_none_or(|a| a.contains(id));
            let mut ids: Vec<u64> = s.peers.keys().copied().filter(|id| *id != author && allowed(id)).collect();
            ids.sort_unstable();
            if s.peers.contains_key(&author) {
                ids.insert(0, author);
            }
            let list: Vec<(SocketAddr, Option<[u8; 32]>)> =
                ids.iter().filter_map(|id| s.peers.get(id)).filter(|p| !p.legacy()).map(|p| (p.addr, p.pk)).collect();
            (s.my_id, list)
        };
        if candidates.is_empty() {
            let result = Err("Nadie que tenga el archivo está conectado ahora".to_string());
            notify(&self.events, &self.ctx, NetEvent::FileDone { conv, msg_id, result });
            return;
        }
        self.downloads.lock().unwrap().insert(msg_id, 0.0);
        let (tx, ctx, progress) = (self.events.clone(), self.ctx.clone(), self.downloads.clone());
        thread::spawn(move || {
            let mut result = Err(NO_FILE.to_string());
            for (addr, pk) in candidates {
                result = do_download(addr, pk, me, file_id, &name, &dir, &progress, msg_id, &ctx);
                if result.is_ok() {
                    break;
                }
            }
            if let Err(e) = &mut result {
                if e.as_str() == NO_FILE {
                    *e = "Nadie que esté conectado tiene el archivo".into();
                }
            }
            progress.lock().unwrap().remove(&msg_id);
            notify(&tx, &ctx, NetEvent::FileDone { conv, msg_id, result });
        });
    }

    pub fn download_progress(&self, msg_id: u64) -> Option<f32> {
        self.downloads.lock().unwrap().get(&msg_id).copied()
    }

    // ----- Actualizaciones

    pub fn best_update(&self) -> Option<(u64, String, String)> {
        let s = self.shared.lock().unwrap();
        s.peers
            .iter()
            .filter(|(_, p)| p.signed && update::is_newer(&p.version, update::VERSION))
            .max_by_key(|(_, p)| update::parse_version(&p.version))
            .map(|(id, p)| (*id, p.name.clone(), p.version.clone()))
    }

    pub fn update_status(&self) -> UpdateStatus {
        self.update.lock().unwrap().clone()
    }

    pub fn reset_update(&self) {
        *self.update.lock().unwrap() = UpdateStatus::Idle;
    }

    /// Descarga la versión del compañero, la verifica, la instala y reinicia.
    /// `before_restart` se ejecuta justo antes (p. ej. para guardar el historial).
    pub fn start_update(&self, peer_id: u64, before_restart: impl FnOnce() + Send + 'static) {
        let Some((name, addr, pk)) =
            self.shared.lock().unwrap().peers.get(&peer_id).map(|p| (p.name.clone(), p.addr, p.pk))
        else {
            *self.update.lock().unwrap() = UpdateStatus::Failed("Ese compañero ya no está conectado".into());
            return;
        };
        *self.update.lock().unwrap() = UpdateStatus::Downloading { from: name.clone(), progress: 0.0 };
        let (status, ctx, shared) = (self.update.clone(), self.ctx.clone(), self.shared.clone());
        let udp = self.udp.try_clone();
        thread::spawn(move || {
            let result = download_update(addr, pk, &status, &name, &ctx).and_then(|(bytes, sig)| {
                *status.lock().unwrap() = UpdateStatus::Installing;
                ctx.request_repaint();
                before_restart();
                if let Ok(udp) = &udp {
                    send_beacon(udp, &shared, true);
                }
                update::install_and_restart(&bytes, &sig)
            });
            if let Err(e) = result {
                if let Ok(exe) = std::env::current_exe() {
                    let when = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
                    let _ = std::fs::write(exe.with_file_name("chat-opc-actualizacion.log"), format!("{when}  {e}\n"));
                }
                *status.lock().unwrap() = UpdateStatus::Failed(e);
            }
            ctx.request_repaint();
        });
    }
}

impl Net {
    /// Avisa a los demás que este PC se desconecta.
    /// Vacaciones: qué anuncia este PC en su beacon (None: nada).
    pub fn set_vac(&self, anuncio: Option<VacAnuncio>) {
        self.shared.lock().unwrap().vac = anuncio;
    }

    /// Compañeros que anuncian tener la base de Vacaciones (solo con clave pública).
    pub fn vac_peers(&self) -> Vec<VacPeer> {
        let s = self.shared.lock().unwrap();
        s.peers
            .iter()
            .filter_map(|(id, p)| {
                Some(VacPeer { id: *id, name: p.name.clone(), addr: p.addr, pk: p.pk?, anuncio: p.vac.clone()? })
            })
            .collect()
    }

    /// Compañeros conectados con clave pública: (id, nombre, clave).
    pub fn secure_peers(&self) -> Vec<(u64, String, [u8; 32])> {
        let s = self.shared.lock().unwrap();
        s.peers.iter().filter_map(|(id, p)| Some((*id, p.name.clone(), p.pk?))).collect()
    }

    pub fn my_public_key(&self) -> [u8; 32] {
        self.shared.lock().unwrap().keys.public
    }

    pub fn keys(&self) -> Arc<Keys> {
        self.shared.lock().unwrap().keys.clone()
    }

    /// Conexión cifrada con un compañero. Solo responde quien tiene la clave
    /// privada de `pk`: así se sabe con qué PC se está hablando.
    pub fn connect_secure(addr: SocketAddr, pk: [u8; 32], read_timeout: u64) -> io::Result<Conn> {
        connect(addr, Some(pk), Duration::from_secs(3), read_timeout)
    }

    pub fn say_goodbye(&self) {
        send_beacon(&self.udp, &self.shared, true);
    }
}

impl Drop for Net {
    fn drop(&mut self) {
        send_beacon(&self.udp, &self.shared, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encuesta_con_votos_viaja_por_la_red() {
        use crate::store::{Body, Conv};
        let mut m = Message::new(
            Conv::general(),
            2002,
            "Ana",
            Body::Encuesta { question: "¿Hora?".into(), options: vec!["10".into(), "12".into()] },
        );
        m.set_vote(3003, Some(1));
        m.toggle_reaction(3003, "👍");
        m.set_pinned(true);

        let line = envelope_line(&Packet::Msg { msg: Box::new(m.clone()) }).unwrap();
        let Envelope { opc: Packet::Msg { msg } } = serde_json::from_str(&line).unwrap() else { panic!("tipo") };
        assert_eq!(msg.vote_of(3003), Some(1));
        assert!(msg.has_reacted(3003, "👍"));
        assert!(msg.pinned.v);

        let item = serde_json::to_string(&SyncItem::Msg { msg: Box::new(m) }).unwrap();
        let SyncItem::Msg { msg } = serde_json::from_str(&item).unwrap() else { panic!("tipo") };
        assert_eq!(msg.voters(1), vec![3003]);
    }

    /// Servidor real en localhost: comparte un archivo y otro "PC" lo descarga.
    #[test]
    fn comparte_y_descarga_un_archivo() {
        use crate::store::{random_id, Body, Conv};
        let tmp = std::env::temp_dir().join(format!("chatopc-test-files-{}", random_id()));
        let shared_dir = tmp.join("compartido");
        let downloads = tmp.join("descargas");
        std::fs::create_dir_all(&shared_dir).unwrap();
        let original: Vec<u8> = (0..700_000u32).map(|i| (i % 251) as u8).collect();
        let src = shared_dir.join("pliego.pdf");
        std::fs::write(&src, &original).unwrap();

        // El "PC" que comparte: un mensaje propio con la ruta local del archivo.
        let mut store = Store::open_at(tmp.join("datos"));
        let me = store.me();
        let file_id = 777;
        let mut m = Message::new(
            Conv::general(),
            me,
            "Yo",
            Body::Archivo { file_id, name: "pliego.pdf".into(), size: original.len() as u64 },
        );
        m.local.path = Some(src.to_string_lossy().to_string());
        store.merge(m);
        let store = Arc::new(Mutex::new(store));

        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, _rx) = mpsc::channel();
        let ctx = egui::Context::default();
        let keys = Arc::new(Keys::from_secret([7u8; 32]));
        let pk = Some(keys.public);
        {
            let (store, ctx, keys) = (store.clone(), ctx.clone(), keys.clone());
            thread::spawn(move || {
                for stream in listener.incoming().flatten().take(4) {
                    handle_connection(stream, &tx, &ctx, &store, &keys);
                }
            });
        }

        let progress = Mutex::new(HashMap::new());
        // 1) Descarga normal, cifrada
        let path = do_download(addr, pk, 5, file_id, "pliego.pdf", &downloads, &progress, 1, &ctx).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), original);
        // 2) Sin cifrar (compañero con versión anterior) y con un nombre malicioso,
        //    que no puede escaparse de la carpeta de descargas
        let path = do_download(addr, None, 5, file_id, "..\\..\\evil.exe", &downloads, &progress, 2, &ctx).unwrap();
        assert_eq!(path.parent().unwrap(), downloads.as_path());
        assert_eq!(path.file_name().unwrap(), "evil.exe");
        // 3) Un id que nadie compartió se rechaza
        assert!(do_download(addr, pk, 5, 999, "x", &downloads, &progress, 3, &ctx).is_err());
        // Repetir el nombre no pisa el archivo anterior
        assert!(downloads.join("pliego.pdf").exists());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Servidor real en localhost: sincroniza grupos y canales eliminados, y
    /// un compañero que no es del grupo no recibe nada de él.
    #[test]
    fn sincroniza_grupos_solo_con_integrantes() {
        use crate::store::{random_id, Body, Conv};
        let tmp = std::env::temp_dir().join(format!("chatopc-test-grupos-{}", random_id()));
        let mut store = Store::open_at(tmp.join("datos"));
        let me = store.me();
        let (ana, intruso) = (2002, 9009);
        let (gid, _) = store.create_group("Comisión", &[ana]).unwrap();
        store.merge(Message::new(Conv::Group(gid), me, "Yo", Body::Texto { text: "reservado".into() }));
        store.merge(Message::new(Conv::general(), me, "Yo", Body::Texto { text: "público".into() }));
        store.add_channel("viejo", 1);
        assert!(store.delete_channel("viejo", crate::store::now_ms(), me));
        let store = Arc::new(Mutex::new(store));

        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, _rx) = mpsc::channel();
        let ctx = egui::Context::default();
        let keys = Arc::new(Keys::from_secret([9u8; 32]));
        let pk = Some(keys.public);
        {
            let (store, ctx, keys) = (store.clone(), ctx.clone(), keys.clone());
            thread::spawn(move || {
                for stream in listener.incoming().flatten().take(2) {
                    handle_connection(stream, &tx, &ctx, &store, &keys);
                }
            });
        }

        let de_ana = do_sync(addr, pk, ana, 0).unwrap();
        assert_eq!(de_ana.groups.len(), 1);
        assert_eq!(de_ana.groups[0].1.name, "Comisión");
        assert!(de_ana.messages.iter().any(|m| m.conv == Conv::Group(gid)));
        assert!(de_ana.deleted.iter().any(|(id, _)| id == "viejo"));
        assert!(!de_ana.channels.iter().any(|(id, _)| id == "viejo"));

        let del_intruso = do_sync(addr, pk, intruso, 0).unwrap();
        assert!(del_intruso.groups.is_empty());
        assert!(!del_intruso.messages.iter().any(|m| m.conv.is_group()));
        assert!(del_intruso.messages.iter().any(|m| m.conv == Conv::general()));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Una versión 0.4 no conoce los grupos ni los borrados de canal: tiene que
    /// descartar esas líneas sin romperse y seguir leyendo las demás.
    #[test]
    fn version_anterior_ignora_lo_nuevo() {
        use crate::store::{Body, Conv};
        #[derive(Deserialize)]
        #[serde(tag = "t")]
        #[allow(dead_code)]
        enum SyncItemV04 {
            Channel { id: String, created: i64 },
            Msg { msg: Box<Message> },
            Meta { id: String, meta: ChannelMeta },
        }
        #[derive(Deserialize)]
        #[allow(dead_code)]
        enum ConvV04 {
            Channel(String),
            Dm(u64, u64),
        }
        let group_msg = Message::new(Conv::Group(5), 1, "Ana", Body::Texto { text: "x".into() });
        let lines = [
            serde_json::to_string(&SyncItem::ChannelDeleted { id: "a".into(), ts: 1 }).unwrap(),
            serde_json::to_string(&SyncItem::Group { id: 5, meta: GroupMeta::default() }).unwrap(),
            serde_json::to_string(&SyncItem::Channel { id: "b".into(), created: 2 }).unwrap(),
        ];
        let parsed: Vec<bool> = lines.iter().map(|l| serde_json::from_str::<SyncItemV04>(l).is_ok()).collect();
        assert_eq!(parsed, vec![false, false, true]);
        // Un Conv::Group no es un Conv de la 0.4: ese mensaje se descarta.
        let conv = serde_json::to_string(&group_msg.conv).unwrap();
        assert!(serde_json::from_str::<ConvV04>(&conv).is_err());
        assert!(serde_json::from_str::<ConvV04>(&serde_json::to_string(&Conv::general()).unwrap()).is_ok());
    }

    #[test]
    fn nombres_de_archivo_seguros() {
        assert_eq!(safe_file_name("..\\..\\Windows\\system32\\evil.exe"), "evil.exe");
        assert_eq!(safe_file_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_file_name("pliego: v2?.pdf"), "pliego_ v2_.pdf");
        assert_eq!(safe_file_name(".."), "archivo");
        assert_eq!(safe_file_name("Informe final.xlsx"), "Informe final.xlsx");
    }
}
