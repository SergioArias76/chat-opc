//! Datos locales de OPC: identidad, configuración, canales e historial.
//!
//! Todo se guarda en `%APPDATA%\ChatOPC` (o en `perfiles\<nombre>` si se define
//! la variable `CHATOPC_PERFIL`, útil para abrir dos usuarios en el mismo PC).
//!
//! Reacciones, votos y fijados son campos "el último que escribe gana" (LWW):
//! así dos copias del mismo mensaje en PCs distintos se fusionan sin servidor.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::hash::{BuildHasher, RandomState};
use std::path::{Path, PathBuf};

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn random_id() -> u64 {
    RandomState::new().hash_one((std::time::SystemTime::now(), std::process::id()))
}

/// Reacciones disponibles, en el orden en que se muestran.
pub const REACTIONS: [&str; 6] = ["👍", "✅", "❤", "😂", "👀", "🎉"];

// ---------------------------------------------------------------- Estado

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, Debug)]
pub enum Status {
    #[default]
    Disponible,
    Ocupado,
    Reunion,
    Ausente,
}

impl Status {
    pub const ALL: [Status; 4] = [Status::Disponible, Status::Ocupado, Status::Reunion, Status::Ausente];

    pub fn label(self) -> &'static str {
        match self {
            Status::Disponible => "Disponible",
            Status::Ocupado => "Ocupado",
            Status::Reunion => "En reunión",
            Status::Ausente => "Ausente",
        }
    }
}

// ---------------------------------------------------------------- Conversaciones

/// Una conversación: un canal público, un privado entre dos personas o un
/// grupo privado (sus integrantes están en `GroupMeta`).
/// El privado guarda los dos ids ordenados, así ambos lados usan la misma clave.
/// Las versiones anteriores a la 0.5 no conocen `Group`: descartan esos
/// paquetes sin romperse (la red va de a una línea JSON por paquete).
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Debug)]
pub enum Conv {
    Channel(String),
    Dm(u64, u64),
    Group(u64),
}

impl Conv {
    pub fn general() -> Conv {
        Conv::Channel("general".into())
    }

    pub fn dm(a: u64, b: u64) -> Conv {
        Conv::Dm(a.min(b), a.max(b))
    }

    pub fn key(&self) -> String {
        match self {
            Conv::Channel(id) => format!("c:{id}"),
            Conv::Dm(a, b) => format!("d:{a}:{b}"),
            Conv::Group(id) => format!("g:{id}"),
        }
    }

    fn file_name(&self) -> String {
        match self {
            Conv::Channel(id) => format!("canal-{id}.json"),
            Conv::Dm(a, b) => format!("dm-{a}-{b}.json"),
            Conv::Group(id) => format!("grupo-{id}.json"),
        }
    }

    /// En un privado, el id de la otra persona.
    pub fn other(&self, me: u64) -> Option<u64> {
        match self {
            Conv::Dm(a, b) => Some(if *a == me { *b } else { *a }),
            Conv::Channel(_) | Conv::Group(_) => None,
        }
    }

    pub fn is_group(&self) -> bool {
        matches!(self, Conv::Group(_))
    }

    pub fn is_channel(&self) -> bool {
        matches!(self, Conv::Channel(_))
    }
}

/// Convierte "Compras Directas" en "compras-directas". Solo letras, números y guiones
/// (el id también se usa como nombre de archivo, así que se valida siempre).
pub fn sanitize_channel(raw: &str) -> Option<String> {
    let mut out = String::new();
    for c in raw.trim().trim_start_matches('#').chars().flat_map(char::to_lowercase) {
        let c = match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if matches!(c, ' ' | '-' | '_') && !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out: String = out.trim_end_matches('-').chars().take(30).collect();
    (!out.is_empty()).then_some(out)
}

// ---------------------------------------------------------------- Mensajes

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Debug)]
pub struct Lww<T> {
    pub v: T,
    pub ts: i64,
}

impl<T: Clone + PartialEq> Lww<T> {
    /// Adopta el valor ajeno si es más reciente. Devuelve si cambió algo.
    fn absorb(&mut self, other: &Lww<T>) -> bool {
        if other.ts > self.ts {
            *self = other.clone();
            true
        } else {
            false
        }
    }

    fn set(&mut self, v: T) {
        self.ts = now_ms().max(self.ts + 1);
        self.v = v;
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(tag = "tipo")]
pub enum Body {
    Texto { text: String },
    Archivo { file_id: u64, name: String, size: u64 },
    Encuesta { question: String, options: Vec<String> },
}

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize, Debug)]
pub enum Delivery {
    #[default]
    Ninguno,
    /// Privado a alguien desconectado: se entregará cuando se conecte.
    Pendiente,
    Enviado,
}

/// Datos que solo tienen sentido en este PC (nunca se envían).
#[derive(Clone, Default, Serialize, Deserialize, Debug)]
pub struct Local {
    #[serde(default)]
    pub delivery: Delivery,
    /// Archivo propio: ruta original. Archivo ajeno: dónde se descargó.
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Message {
    pub id: u64,
    pub conv: Conv,
    pub author: u64,
    pub author_name: String,
    pub ts: i64,
    pub body: Body,
    /// Clave "usuario|emoji".
    #[serde(default)]
    pub reactions: BTreeMap<String, Lww<bool>>,
    #[serde(default)]
    /// Clave: id del votante como texto (las claves numéricas no sobreviven
    /// dentro de los paquetes de red con etiqueta interna de serde).
    pub votes: BTreeMap<String, Lww<Option<usize>>>,
    #[serde(default)]
    pub pinned: Lww<bool>,
    /// Mensaje al que responde (copia breve, así se ve aunque el original no esté).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply: Option<ReplyRef>,
    /// Texto corregido por su autor.
    #[serde(default)]
    pub edit: Lww<Option<String>>,
    /// Borrado por su autor: se ve como "Mensaje eliminado" en todos los PCs.
    #[serde(default)]
    pub deleted: Lww<bool>,
    /// Aviso urgente (v0.6+): le aparece en pantalla a cada uno hasta que lo marca leído.
    #[serde(default, skip_serializing_if = "is_false")]
    pub urgent: bool,
    #[serde(default)]
    pub local: Local,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// "Reacción" oculta con la que cada uno confirma que leyó un aviso urgente
/// (viaja y se sincroniza como cualquier reacción).
pub const ACK: &str = "leído";

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct ReplyRef {
    pub id: u64,
    pub author: u64,
    pub author_name: String,
    pub preview: String,
}

impl Message {
    pub fn new(conv: Conv, author: u64, author_name: &str, body: Body) -> Self {
        Self {
            id: random_id(),
            conv,
            author,
            author_name: author_name.into(),
            ts: now_ms(),
            body,
            reactions: BTreeMap::new(),
            votes: BTreeMap::new(),
            pinned: Lww::default(),
            reply: None,
            edit: Lww::default(),
            deleted: Lww::default(),
            urgent: false,
            local: Local::default(),
        }
    }

    /// Texto vigente de un mensaje de texto (con la corrección, si la hay).
    pub fn text(&self) -> Option<&str> {
        match (&self.body, &self.edit.v) {
            _ if self.deleted.v => None,
            (Body::Texto { .. }, Some(edited)) => Some(edited),
            (Body::Texto { text }, None) => Some(text),
            _ => None,
        }
    }

    pub fn is_edited(&self) -> bool {
        self.edit.v.is_some() && !self.deleted.v
    }

    pub fn set_edit(&mut self, text: String) {
        self.edit.set(Some(text));
    }

    pub fn set_deleted(&mut self) {
        self.deleted.set(true);
        self.scrub();
    }

    /// Un mensaje borrado no conserva su contenido en ningún PC.
    fn scrub(&mut self) {
        if self.deleted.v {
            self.body = match &self.body {
                Body::Archivo { file_id, .. } => Body::Archivo { file_id: *file_id, name: String::new(), size: 0 },
                Body::Encuesta { .. } => Body::Encuesta { question: String::new(), options: Vec::new() },
                Body::Texto { .. } => Body::Texto { text: String::new() },
            };
            self.edit.v = None;
            self.reply = None;
            self.pinned.v = false;
        }
    }

    pub fn reply_ref(&self) -> ReplyRef {
        let preview: String = self.preview().replace('\n', " ").chars().take(140).collect();
        ReplyRef { id: self.id, author: self.author, author_name: self.author_name.clone(), preview }
    }

    pub fn for_wire(&self) -> Message {
        let mut m = self.clone();
        m.local = Local::default();
        m
    }

    /// Última vez que cambió algo del mensaje.
    pub fn updated(&self) -> i64 {
        let r = self.reactions.values().map(|l| l.ts).max().unwrap_or(0);
        let v = self.votes.values().map(|l| l.ts).max().unwrap_or(0);
        self.ts.max(r).max(v).max(self.pinned.ts).max(self.edit.ts).max(self.deleted.ts)
    }

    pub fn preview(&self) -> String {
        if self.deleted.v {
            return "Mensaje eliminado".into();
        }
        match &self.body {
            Body::Texto { .. } if self.text().and_then(crate::gifs::giphy_url).is_some() => "GIF".into(),
            Body::Texto { .. } => self.text().unwrap_or_default().to_string(),
            Body::Archivo { name, .. } => format!("📎 {name}"),
            Body::Encuesta { question, .. } => format!("📊 Encuesta: {question}"),
        }
    }

    fn search_text(&self) -> &str {
        if self.deleted.v {
            return "";
        }
        match &self.body {
            Body::Texto { .. } => self.text().unwrap_or_default(),
            Body::Archivo { name, .. } => name,
            Body::Encuesta { question, .. } => question,
        }
    }

    pub fn mentions(&self, name: &str) -> bool {
        let name = name.trim();
        match self.text() {
            Some(text) if !name.is_empty() => text.to_lowercase().contains(&format!("@{}", name.to_lowercase())),
            _ => false,
        }
    }

    /// (emoji, quiénes) en el orden de `REACTIONS`, solo los que tienen alguien.
    pub fn reaction_summary(&self) -> Vec<(String, Vec<u64>)> {
        let mut map: BTreeMap<&str, Vec<u64>> = BTreeMap::new();
        for (key, l) in &self.reactions {
            if let (true, Some((user, emoji))) = (l.v, key.split_once('|')) {
                if emoji == ACK {
                    continue;
                }
                if let Ok(user) = user.parse() {
                    map.entry(emoji).or_default().push(user);
                }
            }
        }
        let order = |e: &str| REACTIONS.iter().position(|r| *r == e).unwrap_or(99);
        let mut list: Vec<(String, Vec<u64>)> = map.into_iter().map(|(e, u)| (e.to_string(), u)).collect();
        list.sort_by_key(|(e, _)| order(e));
        list
    }

    pub fn has_reacted(&self, user: u64, emoji: &str) -> bool {
        self.reactions.get(&format!("{user}|{emoji}")).is_some_and(|l| l.v)
    }

    pub fn toggle_reaction(&mut self, user: u64, emoji: &str) {
        let on = !self.has_reacted(user, emoji);
        self.reactions.entry(format!("{user}|{emoji}")).or_default().set(on);
    }

    /// Quiénes confirmaron haber leído este aviso urgente.
    pub fn acked_by(&self) -> Vec<u64> {
        let suffix = format!("|{ACK}");
        self.reactions.iter().filter(|(_, l)| l.v).filter_map(|(k, _)| k.strip_suffix(&suffix)?.parse().ok()).collect()
    }

    pub fn voters(&self, option: usize) -> Vec<u64> {
        self.votes.iter().filter(|(_, l)| l.v == Some(option)).filter_map(|(u, _)| u.parse().ok()).collect()
    }

    pub fn vote_of(&self, user: u64) -> Option<usize> {
        self.votes.get(&user.to_string()).and_then(|l| l.v)
    }

    pub fn set_vote(&mut self, user: u64, option: Option<usize>) {
        self.votes.entry(user.to_string()).or_default().set(option);
    }

    pub fn set_pinned(&mut self, on: bool) {
        self.pinned.set(on);
    }

    fn absorb(&mut self, o: &Message) -> bool {
        let mut changed = false;
        for (k, l) in &o.reactions {
            changed |= self.reactions.entry(k.clone()).or_default().absorb(l);
        }
        for (k, l) in &o.votes {
            changed |= self.votes.entry(k.clone()).or_default().absorb(l);
        }
        changed |= self.pinned.absorb(&o.pinned);
        changed |= self.edit.absorb(&o.edit);
        if self.deleted.absorb(&o.deleted) {
            changed = true;
            self.scrub();
        }
        changed
    }
}

// ---------------------------------------------------------------- Configuración

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize)]
pub struct Config {
    pub my_id: u64,
    pub name: String,
    #[serde(default)]
    pub status: Status,
    /// true: avisar de todo; false: solo privados y menciones.
    #[serde(default = "yes")]
    pub notify_channels: bool,
    #[serde(default)]
    pub created: i64,
    #[serde(default)]
    pub last_read: HashMap<String, i64>,
    /// Hasta dónde leyó la otra persona cada privado (confirmaciones de lectura).
    #[serde(default)]
    pub peer_read: HashMap<String, i64>,
    /// Agenda: nombre de cada persona conocida.
    #[serde(default)]
    pub names: HashMap<u64, String>,
    /// Al cerrar la ventana la app sigue en la bandeja del sistema.
    #[serde(default = "yes")]
    pub tray: bool,
    /// Ya se explicó una vez que la app sigue en la bandeja.
    #[serde(default)]
    pub tray_hint_shown: bool,
    /// PCs a los que conectarse por IP o nombre (otras subredes).
    #[serde(default)]
    pub manual_peers: Vec<String>,
    /// Clave privada X25519 de este PC (hex) para cifrar la red.
    #[serde(default)]
    pub secret_key: String,
    #[serde(default)]
    pub reminders: Vec<Reminder>,
    /// Última versión cuyas novedades ya se mostraron.
    #[serde(default)]
    pub seen_version: String,
    /// Ya abrió "Tu perfil" alguna vez (hasta entonces se le sugiere).
    #[serde(default)]
    pub profile_seen: bool,
    /// Estado con texto ("Vuelvo 15 hs").
    #[serde(default)]
    pub status_note: String,
    /// Conversaciones silenciadas (clave de `Conv`): no avisan salvo @menciones.
    #[serde(default)]
    pub muted: std::collections::BTreeSet<String>,
}

/// Algo que tiene que pasar a una hora: un recordatorio para mí o un mensaje
/// programado que la app enviará sola.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Reminder {
    pub id: u64,
    pub due: i64,
    pub conv: Conv,
    /// Mensaje del que es el recordatorio (si lo hay).
    #[serde(default)]
    pub msg_id: Option<u64>,
    pub text: String,
    pub kind: ReminderKind,
}

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq)]
pub enum ReminderKind {
    Recordatorio,
    Mensaje,
}

/// Permisos de un canal. Se reemplaza entero ("el último que escribe gana"),
/// y solo lo puede cambiar un administrador (o cualquiera si no hay ninguno).
#[derive(Clone, Default, Serialize, Deserialize, Debug, PartialEq)]
pub struct ChannelMeta {
    /// Solo los administradores pueden publicar.
    pub readonly: bool,
    pub admins: Vec<u64>,
    pub ts: i64,
    /// Quién hizo el último cambio.
    pub by: u64,
}

impl ChannelMeta {
    pub fn can_post(&self, user: u64) -> bool {
        !self.readonly || self.admins.contains(&user)
    }

    pub fn can_manage(&self, user: u64) -> bool {
        self.admins.is_empty() || self.admins.contains(&user)
    }
}

/// Un grupo privado. Como los permisos de canal, se reemplaza entero ("el
/// último que escribe gana") y solo lo puede cambiar alguien que ya era integrante.
#[derive(Clone, Default, Serialize, Deserialize, Debug, PartialEq)]
pub struct GroupMeta {
    pub name: String,
    pub members: Vec<u64>,
    pub ts: i64,
    /// Quién hizo el último cambio.
    pub by: u64,
}

impl GroupMeta {
    pub fn has(&self, user: u64) -> bool {
        self.members.contains(&user)
    }
}

/// Nombre de grupo prolijo: sin saltos de línea, hasta 40 caracteres.
pub fn clean_group_name(raw: &str) -> Option<String> {
    let name: String = raw.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(40).collect();
    (!name.is_empty()).then_some(name)
}

/// Canales que no se pueden eliminar.
pub const FIXED_CHANNELS: [&str; 2] = ["general", "avisos"];

#[derive(PartialEq, Debug)]
pub enum Merge {
    New,
    Changed,
    Same,
    Rejected,
}

pub struct Hit {
    pub conv: Conv,
    pub id: u64,
    pub ts: i64,
    pub author: String,
    pub snippet: String,
}

// ---------------------------------------------------------------- Almacén

pub struct Store {
    dir: PathBuf,
    pub cfg: Config,
    pub channels: BTreeMap<String, i64>,
    pub meta: BTreeMap<String, ChannelMeta>,
    /// Canales eliminados y cuándo (para que otro PC no los vuelva a traer).
    pub deleted_channels: BTreeMap<String, i64>,
    pub groups: BTreeMap<u64, GroupMeta>,
    /// Fotos de perfil conocidas: id → versión (momento en que su dueño la cambió).
    /// Sin archivo = la quitó.
    avatars: BTreeMap<u64, i64>,
    /// Sube cada vez que cambia alguna foto (la interfaz recarga las imágenes).
    pub avatars_gen: u64,
    convs: HashMap<Conv, Vec<Message>>,
    index: HashMap<u64, Conv>,
    dirty: HashSet<Conv>,
    cfg_dirty: bool,
    channels_dirty: bool,
    meta_dirty: bool,
    groups_dirty: bool,
}

pub fn data_dir() -> PathBuf {
    let base = std::env::var("APPDATA").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("."));
    let mut dir = base.join("ChatOPC");
    if let Ok(profile) = std::env::var("CHATOPC_PERFIL") {
        if let Some(p) = sanitize_channel(&profile) {
            dir = dir.join("perfiles").join(p);
        }
    }
    dir
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)
}

impl Store {
    pub fn open() -> Store {
        Self::open_at(data_dir())
    }

    pub fn open_at(dir: PathBuf) -> Store {
        let _ = fs::create_dir_all(dir.join("historial"));

        let loaded: Option<Config> =
            fs::read(dir.join("config.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
        let cfg_dirty = loaded.is_none();
        let cfg = loaded.unwrap_or_else(|| Config {
            my_id: random_id(),
            name: std::env::var("USERNAME").unwrap_or_else(|_| "Anónimo".into()),
            status: Status::Disponible,
            notify_channels: true,
            created: now_ms(),
            last_read: HashMap::new(),
            peer_read: HashMap::new(),
            names: HashMap::new(),
            tray: true,
            tray_hint_shown: false,
            manual_peers: Vec::new(),
            secret_key: String::new(),
            reminders: Vec::new(),
            // Instalación nueva: no hay novedades que contar.
            seen_version: env!("CARGO_PKG_VERSION").into(),
            profile_seen: false,
            status_note: String::new(),
            muted: Default::default(),
        });

        let mut channels: BTreeMap<String, i64> =
            fs::read(dir.join("canales.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let defaults = ["general", "avisos"];
        let mut channels_dirty = false;
        for d in defaults {
            if !channels.contains_key(d) {
                channels.insert(d.into(), 0);
                channels_dirty = true;
            }
        }

        let meta: BTreeMap<String, ChannelMeta> = fs::read(dir.join("canales-permisos.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let deleted_channels: BTreeMap<String, i64> = fs::read(dir.join("canales-borrados.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let groups: BTreeMap<u64, GroupMeta> =
            fs::read(dir.join("grupos.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();

        let avatars: BTreeMap<u64, i64> = fs::read(dir.join("avatares").join("indice.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();

        let mut store = Store {
            avatars,
            avatars_gen: 1,
            dir,
            cfg,
            channels,
            meta,
            deleted_channels,
            groups,
            convs: HashMap::new(),
            index: HashMap::new(),
            dirty: HashSet::new(),
            cfg_dirty,
            channels_dirty,
            meta_dirty: false,
            groups_dirty: false,
        };

        if let Ok(entries) = fs::read_dir(store.dir.join("historial")) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().is_some_and(|e| e == "json") {
                    let list: Vec<Message> =
                        fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
                    for m in list {
                        store.insert_raw(m);
                    }
                }
            }
        }
        store.dirty.clear();
        store
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn me(&self) -> u64 {
        self.cfg.my_id
    }

    fn insert_raw(&mut self, m: Message) {
        let list = self.convs.entry(m.conv.clone()).or_default();
        let pos = list.partition_point(|x| (x.ts, x.id) < (m.ts, m.id));
        self.index.insert(m.id, m.conv.clone());
        list.insert(pos, m);
    }

    fn valid_conv(&self, conv: &Conv) -> bool {
        match conv {
            Conv::Channel(id) => sanitize_channel(id).as_deref() == Some(id.as_str()),
            Conv::Dm(a, b) => a < b && (*a == self.me() || *b == self.me()),
            Conv::Group(id) => self.groups.get(id).is_some_and(|g| g.has(self.me())),
        }
    }

    /// ¿Puede `user` ver esta conversación? (para sincronizar y servir archivos).
    pub fn can_see(&self, conv: &Conv, user: u64) -> bool {
        match conv {
            Conv::Channel(_) => true,
            Conv::Dm(a, b) => user == *a || user == *b,
            Conv::Group(id) => self.groups.get(id).is_some_and(|g| g.has(user)),
        }
    }

    /// A quiénes hay que mandarles lo de esta conversación (sin contarme):
    /// `None` = a todos (canales).
    pub fn audience(&self, conv: &Conv) -> Option<Vec<u64>> {
        let me = self.me();
        match conv {
            Conv::Channel(_) => None,
            Conv::Dm(..) => Some(conv.other(me).into_iter().collect()),
            Conv::Group(id) => Some(
                self.groups
                    .get(id)
                    .map(|g| g.members.iter().copied().filter(|m| *m != me).collect())
                    .unwrap_or_default(),
            ),
        }
    }

    /// Incorpora un mensaje (nuevo o una versión con reacciones/votos).
    pub fn merge(&mut self, mut m: Message) -> Merge {
        if !self.valid_conv(&m.conv) {
            return Merge::Rejected;
        }
        if let Conv::Channel(id) = &m.conv {
            // Mensajes de un canal eliminado que todavía tenía otro PC.
            if self.deleted_channels.get(id).is_some_and(|del| m.ts <= *del) {
                return Merge::Rejected;
            }
            if !self.channels.contains_key(id) {
                self.channels.insert(id.clone(), m.ts);
                self.channels_dirty = true;
            }
        }
        if let Conv::Group(id) = &m.conv {
            if !self.groups.get(id).is_some_and(|g| g.has(m.author)) {
                return Merge::Rejected;
            }
        }
        if m.author != self.me() {
            self.remember_name(m.author, &m.author_name);
        }
        if let Some(conv) = self.index.get(&m.id).cloned() {
            if conv != m.conv {
                return Merge::Rejected;
            }
            // Solo el autor puede corregir o borrar: las copias de otros no traen esos cambios.
            if self.get(&conv, m.id).is_some_and(|e| e.author != m.author) {
                return Merge::Rejected;
            }
            let list = self.convs.get_mut(&conv).expect("índice coherente");
            let Some(existing) = list.iter_mut().rev().find(|x| x.id == m.id) else {
                return Merge::Rejected;
            };
            if existing.absorb(&m) {
                self.dirty.insert(conv);
                Merge::Changed
            } else {
                Merge::Same
            }
        } else {
            if let Conv::Channel(id) = &m.conv {
                if let Some(meta) = self.meta.get(id) {
                    if !meta.can_post(m.author) && m.ts > meta.ts {
                        return Merge::Rejected;
                    }
                }
            }
            if m.author != self.me() {
                m.local = Local::default();
            }
            m.scrub();
            self.dirty.insert(m.conv.clone());
            self.insert_raw(m);
            Merge::New
        }
    }

    pub fn messages(&self, conv: &Conv) -> &[Message] {
        self.convs.get(conv).map(|v| v.as_slice()).unwrap_or(&[])
    }

    pub fn get(&self, conv: &Conv, id: u64) -> Option<&Message> {
        self.convs.get(conv)?.iter().rev().find(|m| m.id == id)
    }

    /// Modifica un mensaje propio del almacén y devuelve la copia resultante.
    pub fn edit(&mut self, conv: &Conv, id: u64, f: impl FnOnce(&mut Message)) -> Option<Message> {
        let m = self.convs.get_mut(conv)?.iter_mut().rev().find(|m| m.id == id)?;
        f(m);
        let copy = m.clone();
        self.dirty.insert(conv.clone());
        Some(copy)
    }

    pub fn add_channel(&mut self, id: &str, created: i64) -> bool {
        if sanitize_channel(id).as_deref() != Some(id) || self.channels.contains_key(id) {
            return false;
        }
        if self.deleted_channels.get(id).is_some_and(|del| created <= *del) {
            return false; // ya se eliminó después de crearse
        }
        self.channels.insert(id.into(), created);
        self.channels_dirty = true;
        true
    }

    // ----- Eliminar canales

    /// ¿Puede `user` eliminar este canal? Quien puede cambiar sus permisos,
    /// salvo #general y #avisos.
    pub fn can_delete_channel(&self, id: &str, user: u64) -> bool {
        !FIXED_CHANNELS.contains(&id) && self.channels.contains_key(id) && self.channel_meta(id).can_manage(user)
    }

    /// Aplica un borrado de canal hecho por `by` (yo u otro compañero). Devuelve si se borró.
    pub fn delete_channel(&mut self, id: &str, ts: i64, by: u64) -> bool {
        if self.channels.contains_key(id) && !self.channel_meta(id).can_manage(by) {
            return false;
        }
        self.apply_synced_deletion(id, ts)
    }

    /// Aplica un borrado que llegó al sincronizar (el compañero ya lo validó).
    pub fn apply_synced_deletion(&mut self, id: &str, ts: i64) -> bool {
        if FIXED_CHANNELS.contains(&id) || sanitize_channel(id).as_deref() != Some(id) {
            return false;
        }
        if self.deleted_channels.get(id).is_some_and(|d| *d >= ts) {
            return false;
        }
        match self.channels.get(id) {
            Some(created) if *created < ts => {}
            Some(_) => return false,
            None => {
                // No lo conocía: igual guardo el borrado, para no aceptarlo después.
                self.deleted_channels.insert(id.to_string(), ts);
                self.channels_dirty = true;
                return false;
            }
        }
        self.channels.remove(id);
        self.meta.remove(id);
        self.deleted_channels.insert(id.to_string(), ts);
        let conv = Conv::Channel(id.to_string());
        if let Some(list) = self.convs.remove(&conv) {
            for m in list {
                self.index.remove(&m.id);
            }
        }
        self.dirty.remove(&conv);
        let _ = fs::remove_file(self.dir.join("historial").join(conv.file_name()));
        self.cfg.last_read.remove(&conv.key());
        self.cfg.reminders.retain(|r| r.conv != conv);
        self.cfg_dirty = true;
        self.channels_dirty = true;
        self.meta_dirty = true;
        true
    }

    pub fn all_deleted_channels(&self) -> Vec<(String, i64)> {
        self.deleted_channels.iter().map(|(k, v)| (k.clone(), *v)).collect()
    }

    // ----- Grupos

    pub fn group(&self, id: u64) -> Option<&GroupMeta> {
        self.groups.get(&id)
    }

    /// Grupos de los que formo parte, por nombre.
    pub fn my_groups(&self) -> Vec<(u64, GroupMeta)> {
        let me = self.me();
        let mut list: Vec<(u64, GroupMeta)> =
            self.groups.iter().filter(|(_, g)| g.has(me)).map(|(k, v)| (*k, v.clone())).collect();
        list.sort_by_key(|(_, g)| g.name.to_lowercase());
        list
    }

    /// Aplica datos de un grupo recibidos (o propios). Solo vale si quien lo
    /// cambió ya era integrante (o si es un grupo nuevo que me incluye o lo armé yo).
    pub fn apply_group(&mut self, id: u64, mut new: GroupMeta) -> bool {
        let Some(name) = clean_group_name(&new.name) else { return false };
        new.name = name;
        new.members.sort_unstable();
        new.members.dedup();
        let allowed = match self.groups.get(&id) {
            Some(current) => new.ts > current.ts && current.has(new.by),
            None => new.has(new.by) || new.by == self.me(),
        };
        if !allowed {
            return false;
        }
        self.groups.insert(id, new);
        self.groups_dirty = true;
        true
    }

    /// Crea un grupo conmigo y las personas elegidas. Devuelve su id y sus datos.
    pub fn create_group(&mut self, name: &str, members: &[u64]) -> Option<(u64, GroupMeta)> {
        let me = self.me();
        let mut list: Vec<u64> = members.to_vec();
        list.push(me);
        let meta = GroupMeta { name: clean_group_name(name)?, members: list, ts: now_ms(), by: me };
        let id = random_id();
        self.apply_group(id, meta).then(|| (id, self.groups[&id].clone()))
    }

    /// Cambio hecho por mí (nombre, sumar personas, salir). Devuelve los
    /// datos nuevos y a quiénes avisar (integrantes de antes y de ahora).
    pub fn change_group(&mut self, id: u64, f: impl FnOnce(&mut GroupMeta)) -> Option<(GroupMeta, Vec<u64>)> {
        let me = self.me();
        let current = self.groups.get(&id)?.clone();
        if !current.has(me) {
            return None;
        }
        let mut meta = current.clone();
        f(&mut meta);
        meta.ts = now_ms().max(current.ts + 1);
        meta.by = me;
        if !self.apply_group(id, meta) {
            return None;
        }
        let meta = self.groups[&id].clone();
        let mut notify: Vec<u64> =
            current.members.iter().chain(meta.members.iter()).copied().filter(|m| *m != me).collect();
        notify.sort_unstable();
        notify.dedup();
        Some((meta, notify))
    }

    /// Grupos que le corresponde conocer a `requester` (al sincronizar).
    pub fn groups_for(&self, requester: u64) -> Vec<(u64, GroupMeta)> {
        self.groups.iter().filter(|(_, g)| g.has(requester)).map(|(k, v)| (*k, v.clone())).collect()
    }

    // ----- Permisos de canal

    pub fn channel_meta(&self, id: &str) -> ChannelMeta {
        self.meta.get(id).cloned().unwrap_or_default()
    }

    /// Aplica permisos recibidos (o propios). Devuelve si cambiaron.
    pub fn apply_meta(&mut self, id: &str, new: ChannelMeta) -> bool {
        if !self.channels.contains_key(id) {
            return false;
        }
        let current = self.channel_meta(id);
        if new.ts <= current.ts || !current.can_manage(new.by) {
            return false;
        }
        self.meta.insert(id.to_string(), new);
        self.meta_dirty = true;
        true
    }

    /// Cambio hecho por mí: devuelve los permisos nuevos para enviarlos.
    pub fn change_meta(&mut self, id: &str, f: impl FnOnce(&mut ChannelMeta)) -> Option<ChannelMeta> {
        let me = self.me();
        let mut meta = self.channel_meta(id);
        if !meta.can_manage(me) {
            return None;
        }
        f(&mut meta);
        if meta.readonly && meta.admins.is_empty() {
            meta.admins.push(me);
        }
        meta.ts = now_ms().max(meta.ts + 1);
        meta.by = me;
        self.apply_meta(id, meta.clone()).then_some(meta)
    }

    pub fn all_meta(&self) -> Vec<(String, ChannelMeta)> {
        self.meta.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
    }

    // ----- Configuración

    pub fn set_tray(&mut self, on: bool) {
        self.cfg.tray = on;
        self.cfg_dirty = true;
    }

    /// Novedades de las versiones que todavía no vio (se muestran una sola vez).
    pub fn take_news(&mut self) -> Vec<&'static crate::novedades::Version> {
        let current = env!("CARGO_PKG_VERSION");
        // Sin dato: viene de una versión anterior a la 0.5.1, que no lo guardaba.
        let seen = if self.cfg.seen_version.is_empty() { "0.4.1".to_string() } else { self.cfg.seen_version.clone() };
        let news = crate::novedades::since(&seen, current);
        if self.cfg.seen_version != current {
            self.cfg.seen_version = current.into();
            self.cfg_dirty = true;
        }
        news
    }

    pub fn mark_profile_seen(&mut self) {
        if !self.cfg.profile_seen {
            self.cfg.profile_seen = true;
            self.cfg_dirty = true;
        }
    }

    // ----- Fotos de perfil

    fn avatar_file(&self, id: u64) -> PathBuf {
        self.dir.join("avatares").join(format!("{id}.png"))
    }

    /// Versión de la foto de alguien (0 = nunca supimos de una).
    pub fn avatar_ts(&self, id: u64) -> i64 {
        self.avatars.get(&id).copied().unwrap_or(0)
    }

    pub fn avatar_png(&self, id: u64) -> Option<Vec<u8>> {
        fs::read(self.avatar_file(id)).ok()
    }

    /// Ids con foto, y su versión.
    pub fn avatars(&self) -> Vec<(u64, i64)> {
        self.avatars.iter().map(|(id, ts)| (*id, *ts)).filter(|(id, _)| self.avatar_file(*id).exists()).collect()
    }

    /// Guarda (o quita, con `None`) la foto de alguien si es más nueva que la conocida.
    /// `png` ya tiene que venir normalizada.
    pub fn apply_avatar(&mut self, id: u64, ts: i64, png: Option<&[u8]>) -> bool {
        if ts <= self.avatar_ts(id) {
            return false;
        }
        let file = self.avatar_file(id);
        let _ = fs::create_dir_all(self.dir.join("avatares"));
        let ok = match png {
            Some(bytes) => fs::write(&file, bytes).is_ok(),
            None => {
                let _ = fs::remove_file(&file);
                true
            }
        };
        if !ok {
            return false;
        }
        self.avatars.insert(id, ts);
        if let Ok(json) = serde_json::to_vec(&self.avatars) {
            let _ = fs::write(self.dir.join("avatares").join("indice.json"), json);
        }
        self.avatars_gen += 1;
        true
    }

    pub fn mark_tray_hint(&mut self) {
        self.cfg.tray_hint_shown = true;
        self.cfg_dirty = true;
    }

    pub fn set_manual_peers(&mut self, list: Vec<String>) {
        self.cfg.manual_peers = list;
        self.cfg_dirty = true;
    }

    /// Clave de cifrado de este PC; se crea la primera vez.
    pub fn secret_key(&mut self) -> [u8; 32] {
        let parsed = (self.cfg.secret_key.len() == 64)
            .then(|| {
                (0..32)
                    .map(|i| u8::from_str_radix(&self.cfg.secret_key[i * 2..i * 2 + 2], 16))
                    .collect::<Result<Vec<u8>, _>>()
            })
            .and_then(Result::ok);
        if let Some(bytes) = parsed {
            let mut key = [0u8; 32];
            key.copy_from_slice(&bytes);
            return key;
        }
        let mut key = [0u8; 32];
        getrandom::getrandom(&mut key).expect("generador aleatorio del sistema");
        self.cfg.secret_key = key.iter().map(|b| format!("{b:02x}")).collect();
        self.cfg_dirty = true;
        key
    }

    // ----- Recordatorios y mensajes programados

    pub fn add_reminder(&mut self, r: Reminder) {
        self.cfg.reminders.push(r);
        self.cfg.reminders.sort_by_key(|r| r.due);
        self.cfg_dirty = true;
    }

    pub fn remove_reminder(&mut self, id: u64) {
        self.cfg.reminders.retain(|r| r.id != id);
        self.cfg_dirty = true;
    }

    /// Saca y devuelve los que ya vencieron.
    pub fn take_due(&mut self, now: i64) -> Vec<Reminder> {
        if !self.cfg.reminders.iter().any(|r| r.due <= now) {
            return Vec::new();
        }
        let (due, rest) = std::mem::take(&mut self.cfg.reminders).into_iter().partition(|r| r.due <= now);
        self.cfg.reminders = rest;
        self.cfg_dirty = true;
        due
    }

    pub fn remember_name(&mut self, id: u64, name: &str) {
        if id == self.me() || name.trim().is_empty() {
            return;
        }
        if self.cfg.names.get(&id).map(String::as_str) != Some(name) {
            self.cfg.names.insert(id, name.to_string());
            self.cfg_dirty = true;
        }
    }

    pub fn name_of(&self, id: u64) -> Option<&str> {
        self.cfg.names.get(&id).map(String::as_str)
    }

    pub fn set_my_name(&mut self, name: &str) {
        self.cfg.name = name.into();
        self.cfg_dirty = true;
    }

    pub fn set_status(&mut self, status: Status) {
        self.cfg.status = status;
        self.cfg_dirty = true;
    }

    pub fn set_notify_channels(&mut self, on: bool) {
        self.cfg.notify_channels = on;
        self.cfg_dirty = true;
    }

    /// Personas con las que hay algún privado guardado.
    pub fn dm_peers(&self) -> Vec<u64> {
        let me = self.me();
        self.convs.iter().filter(|(_, l)| !l.is_empty()).filter_map(|(c, _)| c.other(me)).collect()
    }

    // ----- Lectura

    pub fn last_read(&self, conv: &Conv) -> i64 {
        self.cfg.last_read.get(&conv.key()).copied().unwrap_or(self.cfg.created)
    }

    /// (no leídos, alguno me menciona)
    pub fn unread(&self, conv: &Conv) -> (usize, bool) {
        let since = self.last_read(conv);
        let me = self.me();
        let mut count = 0;
        let mut mention = false;
        for m in self.messages(conv).iter().rev() {
            if m.ts <= since {
                break;
            }
            if m.author != me {
                count += 1;
                mention |= m.mentions(&self.cfg.name);
            }
        }
        (count, mention)
    }

    /// No leídos para el ícono de la bandeja (sin contar lo silenciado).
    pub fn total_unread(&self) -> usize {
        self.convs.keys().filter(|c| !self.is_muted(c)).map(|c| self.unread(c).0).sum()
    }

    pub fn is_muted(&self, conv: &Conv) -> bool {
        self.cfg.muted.contains(&conv.key())
    }

    pub fn set_muted(&mut self, conv: &Conv, on: bool) {
        if on {
            self.cfg.muted.insert(conv.key());
        } else {
            self.cfg.muted.remove(&conv.key());
        }
        self.cfg_dirty = true;
    }

    pub fn set_status_note(&mut self, note: &str) {
        self.cfg.status_note = note.into();
        self.cfg_dirty = true;
    }

    /// El aviso urgente más viejo (de los últimos 3 días) que todavía no confirmé.
    pub fn pending_urgent(&self) -> Option<&Message> {
        let me = self.me();
        let since = now_ms() - 3 * 24 * 3600 * 1000;
        self.convs
            .iter()
            .filter(|(c, _)| self.valid_conv(c))
            .flat_map(|(_, list)| list.iter().rev().take_while(|m| m.ts >= since))
            .filter(|m| m.urgent && !m.deleted.v && m.author != me && !m.acked_by().contains(&me))
            .min_by_key(|m| m.ts)
    }

    pub fn mark_read(&mut self, conv: &Conv) {
        let Some(last) = self.messages(conv).last().map(|m| m.ts) else { return };
        if last > self.last_read(conv) {
            self.cfg.last_read.insert(conv.key(), last);
            self.cfg_dirty = true;
        }
    }

    pub fn peer_read(&self, conv: &Conv) -> i64 {
        self.cfg.peer_read.get(&conv.key()).copied().unwrap_or(0)
    }

    pub fn set_peer_read(&mut self, conv: &Conv, up_to: i64) {
        if up_to > self.peer_read(conv) {
            self.cfg.peer_read.insert(conv.key(), up_to);
            self.cfg_dirty = true;
        }
    }

    // ----- Entrega y archivos

    pub fn pending_for(&self, peer: u64) -> Vec<Message> {
        let me = self.me();
        self.messages(&Conv::dm(me, peer))
            .iter()
            .filter(|m| m.author == me && m.local.delivery == Delivery::Pendiente)
            .cloned()
            .collect()
    }

    pub fn set_delivery(&mut self, conv: &Conv, id: u64, d: Delivery) {
        self.edit(conv, id, |m| m.local.delivery = d);
    }

    pub fn set_local_path(&mut self, conv: &Conv, id: u64, path: &Path) {
        let p = path.to_string_lossy().to_string();
        self.edit(conv, id, |m| m.local.path = Some(p));
    }

    /// Ruta local de un archivo para servírselo a `requester`: vale tanto si lo
    /// compartí yo como si lo descargué (así no depende solo de su autor). Solo se
    /// sirve si quien lo pide puede ver esa conversación y el archivo está intacto.
    pub fn file_path_for(&self, file_id: u64, requester: u64) -> Option<PathBuf> {
        self.convs.values().flatten().find_map(|m| {
            let (Body::Archivo { file_id: f, size, .. }, Some(p)) = (&m.body, &m.local.path) else { return None };
            if *f != file_id || m.deleted.v {
                return None;
            }
            // Las versiones 0.3 no dicen quién pide (requester 0): para ellas, como
            // antes, solo los archivos que compartí yo.
            let allowed = if requester == 0 { m.author == self.me() } else { self.can_see(&m.conv, requester) };
            let path = PathBuf::from(p);
            let intact = fs::metadata(&path).is_ok_and(|md| md.len() == *size);
            (allowed && intact).then_some(path)
        })
    }

    // ----- Sincronización

    /// Momento desde el que pedir novedades a un compañero (con margen de 1 h
    /// por si los relojes de los PCs no coinciden).
    pub fn sync_since(&self) -> i64 {
        let latest = self
            .convs
            .iter()
            .filter(|(c, _)| c.is_channel() || c.is_group())
            .flat_map(|(_, l)| l.iter().map(Message::updated))
            .max()
            .unwrap_or(0);
        (latest - 3_600_000).max(0)
    }

    /// Lo que se le envía a `requester` cuando pide sincronizar: canales y
    /// mensajes de canales (más nuestro privado con él y los grupos que
    /// compartimos) cambiados desde `since`.
    pub fn sync_payload(&self, since: i64, requester: u64) -> (Vec<(String, i64)>, Vec<Message>) {
        let dm = Conv::dm(self.me(), requester);
        let mut msgs: Vec<Message> = self
            .convs
            .iter()
            .filter(|(c, _)| c.is_channel() || **c == dm || (c.is_group() && self.can_see(c, requester)))
            .flat_map(|(_, l)| l.iter().filter(|m| m.updated() >= since).map(Message::for_wire))
            .collect();
        msgs.sort_by_key(Message::updated);
        let skip = msgs.len().saturating_sub(5000);
        let channels = self.channels.iter().map(|(k, v)| (k.clone(), *v)).collect();
        (channels, msgs.split_off(skip))
    }

    // ----- Búsqueda

    pub fn search(&self, query: &str, limit: usize) -> Vec<Hit> {
        let q = query.trim().to_lowercase();
        if q.chars().count() < 2 {
            return Vec::new();
        }
        let mut hits: Vec<Hit> = self
            .convs
            .values()
            .flatten()
            .filter(|m| m.search_text().to_lowercase().contains(&q) || m.author_name.to_lowercase().contains(&q))
            .map(|m| {
                let text = m.preview();
                let snippet: String = text.chars().take(140).collect();
                let snippet = if snippet.len() < text.len() { format!("{snippet}…") } else { snippet };
                Hit { conv: m.conv.clone(), id: m.id, ts: m.ts, author: m.author_name.clone(), snippet }
            })
            .collect();
        hits.sort_by_key(|h| std::cmp::Reverse(h.ts));
        hits.truncate(limit);
        hits
    }

    // ----- Guardado

    /// Datos de ejemplo para revisar el diseño (solo perfiles de prueba).
    pub fn seed_demo(&mut self) {
        if !self.messages(&Conv::general()).is_empty() {
            return;
        }
        let me = self.me();
        let (ana, beto, carla) = (1001, 1002, 1003);
        for (id, n) in [(ana, "Ana Gómez"), (beto, "Beto Ruiz"), (carla, "Carla Méndez")] {
            self.remember_name(id, n);
        }
        let base = now_ms() - 3 * 3600 * 1000;
        let t = std::cell::Cell::new(0i64);
        let put = |st: &mut Store, conv: Conv, who: u64, name: &str, body: Body| -> Message {
            t.set(t.get() + 1);
            let mut m = Message::new(conv, who, name, body);
            m.ts = base + t.get() * 7 * 60 * 1000;
            st.merge(m.clone());
            m
        };
        let g = Conv::general();
        let txt = |s: &str| Body::Texto { text: s.into() };
        put(self, g.clone(), ana, "Ana Gómez", txt("Buen día a todos 👋 Les recuerdo que hoy cierra la recepción de ofertas de la **Licitación Pública 45/2026**."));
        let m = put(
            self,
            g.clone(),
            beto,
            "Beto Ruiz",
            txt("Gracias Ana. ¿La apertura sigue siendo a las 10 en la sala 2?"),
        );
        let mut r = Message::new(g.clone(), ana, "Ana Gómez", txt("Sí, sala 2. Traigan el acta impresa."));
        r.reply = Some(m.reply_ref());
        t.set(t.get() + 1);
        r.ts = base + t.get() * 7 * 60 * 1000;
        r.toggle_reaction(beto, "👍");
        r.toggle_reaction(carla, "👍");
        r.toggle_reaction(me, "🙏");
        self.merge(r);
        let mut p = Message::new(
            g.clone(),
            carla,
            "Carla Méndez",
            Body::Encuesta {
                question: "¿Hacemos la capacitación el jueves o el viernes?".into(),
                options: vec!["Jueves 10 hs".into(), "Viernes 9 hs".into(), "Me da igual".into()],
            },
        );
        t.set(t.get() + 1);
        p.ts = base + t.get() * 7 * 60 * 1000;
        p.set_vote(ana, Some(0));
        p.set_vote(beto, Some(0));
        p.set_vote(me, Some(1));
        self.merge(p);
        let mut pin = put(
            self,
            g.clone(),
            ana,
            "Ana Gómez",
            txt("Recordatorio: el expediente 1234-2026 tiene que estar foliado antes del viernes."),
        );
        pin.set_pinned(true);
        self.merge(pin);
        put(self, g.clone(), me, "Yo", txt("Perfecto, lo dejo listo hoy a la tarde. @Ana Gómez te aviso cuando esté."));
        put(self, g.clone(), beto, "Beto Ruiz", txt("https://media.giphy.com/media/3oz8xIsloV7zOmt81G/giphy.gif"));
        put(
            self,
            g.clone(),
            carla,
            "Carla Méndez",
            txt("Les paso el pliego actualizado en un rato. Revisen el artículo 7, cambió la garantía de oferta."),
        );
        put(self, g.clone(), beto, "Beto Ruiz", txt("👏👏"));
        put(
            self,
            g.clone(),
            carla,
            "Carla Méndez",
            Body::Archivo { file_id: 424242, name: "Pliego LP 45-2026.pdf".into(), size: 5 * 1024 * 1024 },
        );
        let mut mine = Message::new(
            g.clone(),
            me,
            "Yo",
            txt("Se adelanta la apertura de sobres de la LP 45/2026 a las 9:30. Por favor confirmen."),
        );
        mine.urgent = true;
        t.set(t.get() + 1);
        mine.ts = base + t.get() * 7 * 60 * 1000;
        mine.toggle_reaction(ana, ACK);
        self.merge(mine);
        let mut aviso = Message::new(
            Conv::Channel("avisos".into()),
            ana,
            "Ana Gómez",
            txt("Corte de luz programado hoy a las 13 hs. Guarden todo antes y apaguen los equipos."),
        );
        aviso.urgent = true;
        aviso.ts = now_ms() - 60 * 1000;
        aviso.toggle_reaction(beto, ACK);
        self.merge(aviso);

        if let Some((id, _)) = self.create_group("Comisión evaluadora", &[ana, beto]) {
            let c = Conv::Group(id);
            put(self, c.clone(), ana, "Ana Gómez", txt("Armé el grupo para coordinar el dictamen."));
            put(self, c.clone(), beto, "Beto Ruiz", txt("Dale. Yo reviso las ofertas 1 a 3."));
            put(self, c, me, "Yo", txt("Yo la 4 y la 5 👌"));
        }
        self.set_muted(&Conv::Channel("avisos".into()), true);
        let d = Conv::dm(me, ana);
        put(self, d.clone(), ana, "Ana Gómez", txt("¿Tenés un minuto para ver lo del expediente?"));
        put(self, d, me, "Yo", txt("Sí, ahora te llamo."));
        self.save();
    }

    pub fn save(&mut self) {
        let hist = self.dir.join("historial");
        for conv in std::mem::take(&mut self.dirty) {
            if let Ok(bytes) = serde_json::to_vec(self.messages(&conv)) {
                let _ = write_atomic(&hist.join(conv.file_name()), &bytes);
            }
        }
        if std::mem::take(&mut self.cfg_dirty) {
            if let Ok(bytes) = serde_json::to_vec_pretty(&self.cfg) {
                let _ = write_atomic(&self.dir.join("config.json"), &bytes);
            }
        }
        if std::mem::take(&mut self.channels_dirty) {
            if let Ok(bytes) = serde_json::to_vec_pretty(&self.channels) {
                let _ = write_atomic(&self.dir.join("canales.json"), &bytes);
            }
            if let Ok(bytes) = serde_json::to_vec_pretty(&self.deleted_channels) {
                let _ = write_atomic(&self.dir.join("canales-borrados.json"), &bytes);
            }
        }
        if std::mem::take(&mut self.meta_dirty) {
            if let Ok(bytes) = serde_json::to_vec_pretty(&self.meta) {
                let _ = write_atomic(&self.dir.join("canales-permisos.json"), &bytes);
            }
        }
        if std::mem::take(&mut self.groups_dirty) {
            if let Ok(bytes) = serde_json::to_vec_pretty(&self.groups) {
                let _ = write_atomic(&self.dir.join("grupos.json"), &bytes);
            }
        }
    }

    pub fn needs_save(&self) -> bool {
        !self.dirty.is_empty() || self.cfg_dirty || self.channels_dirty || self.meta_dirty || self.groups_dirty
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(name: &str) -> Store {
        let dir = std::env::temp_dir().join(format!("chatopc-test-{name}-{}", random_id()));
        Store::open_at(dir)
    }

    #[test]
    fn nombres_de_canal() {
        assert_eq!(sanitize_channel("Compras Directas").as_deref(), Some("compras-directas"));
        assert_eq!(sanitize_channel("#Licitación 2027").as_deref(), Some("licitacion-2027"));
        assert_eq!(sanitize_channel("../../windows").as_deref(), Some("windows"));
        assert_eq!(sanitize_channel("  ?? ").as_deref(), None);
    }

    #[test]
    fn fusiona_reacciones_y_votos_sin_perder_nada() {
        let mut a = temp_store("a");
        let mut original = Message::new(
            Conv::general(),
            42,
            "Gaston",
            Body::Encuesta { question: "¿Pizza?".into(), options: vec!["Sí".into(), "No".into()] },
        );
        assert_eq!(a.merge(original.clone()), Merge::New);
        assert_eq!(a.merge(original.clone()), Merge::Same);

        // Otro PC vota y reacciona sobre su copia; llega la versión nueva.
        original.set_vote(7, Some(1));
        original.toggle_reaction(7, "👍");
        assert_eq!(a.merge(original.clone()), Merge::Changed);
        let m = a.get(&Conv::general(), original.id).unwrap();
        assert_eq!(m.vote_of(7), Some(1));
        assert!(m.has_reacted(7, "👍"));

        // Una copia vieja que llega tarde no deshace lo nuevo.
        let mut stale = m.clone();
        stale.votes.get_mut("7").unwrap().ts -= 10_000;
        stale.votes.get_mut("7").unwrap().v = Some(0);
        assert_eq!(a.merge(stale), Merge::Same);
        assert_eq!(a.get(&Conv::general(), original.id).unwrap().vote_of(7), Some(1));
    }

    #[test]
    fn rechaza_privados_ajenos_y_canales_raros() {
        let mut s = temp_store("b");
        let me = s.me();
        let ajeno = Message::new(Conv::dm(1, 2), 1, "X", Body::Texto { text: "hola".into() });
        assert_eq!(s.merge(ajeno), Merge::Rejected);
        let raro = Message::new(Conv::Channel("../hack".into()), 1, "X", Body::Texto { text: "x".into() });
        assert_eq!(s.merge(raro), Merge::Rejected);
        let mio = Message::new(Conv::dm(me, 9), 9, "Ana", Body::Texto { text: "hola @".into() });
        assert_eq!(s.merge(mio), Merge::New);
    }

    #[test]
    fn persiste_y_recarga() {
        let dir = std::env::temp_dir().join(format!("chatopc-test-persist-{}", random_id()));
        let mut s = Store::open_at(dir.clone());
        let m = Message::new(Conv::general(), 5, "Ana", Body::Texto { text: "hola @Sergio".into() });
        s.merge(m.clone());
        s.add_channel("licitaciones", 1);
        s.save();
        let s2 = Store::open_at(dir);
        assert_eq!(s2.me(), s.me());
        assert_eq!(s2.messages(&Conv::general()).len(), 1);
        assert!(s2.channels.contains_key("licitaciones"));
        assert!(s2.messages(&Conv::general())[0].mentions("sergio"));
    }

    #[test]
    fn editar_y_borrar_viajan_y_solo_valen_del_autor() {
        let mut a = temp_store("edit");
        let mut m =
            Message::new(Conv::general(), 42, "Gaston", Body::Texto { text: "Licitación 45/2026 el martes".into() });
        assert_eq!(a.merge(m.clone()), Merge::New);

        m.set_edit("Licitación 45/2026 el miércoles".into());
        assert_eq!(a.merge(m.clone()), Merge::Changed);
        let got = a.get(&Conv::general(), m.id).unwrap();
        assert_eq!(got.text(), Some("Licitación 45/2026 el miércoles"));
        assert!(got.is_edited());

        // Alguien que no es el autor no puede reescribir el mensaje.
        let mut falso = m.clone();
        falso.author = 99;
        falso.set_edit("otra cosa".into());
        assert_eq!(a.merge(falso), Merge::Rejected);

        m.set_deleted();
        assert_eq!(a.merge(m.clone()), Merge::Changed);
        let got = a.get(&Conv::general(), m.id).unwrap();
        assert_eq!(got.text(), None);
        assert_eq!(got.preview(), "Mensaje eliminado");
        assert!(got.search_text().is_empty() || !got.search_text().contains("Licitación"));

        // Una copia vieja (sin borrar) no lo resucita.
        let mut vieja = Message::new(Conv::general(), 42, "Gaston", Body::Texto { text: "x".into() });
        vieja.id = m.id;
        vieja.ts = m.ts;
        assert_eq!(a.merge(vieja), Merge::Same);
        assert!(a.get(&Conv::general(), m.id).unwrap().deleted.v);
    }

    #[test]
    fn canal_de_solo_lectura() {
        let mut s = temp_store("meta");
        let me = s.me();
        s.add_channel("avisos", 1);
        let meta = s.change_meta("avisos", |m| m.readonly = true).expect("puedo administrarlo");
        assert_eq!(meta.admins, vec![me]);
        assert!(!meta.can_post(7));
        assert!(meta.can_post(me));

        // Un no administrador no publica (salvo mensajes anteriores al cambio)...
        let mut nuevo = Message::new(Conv::Channel("avisos".into()), 7, "Ana", Body::Texto { text: "hola".into() });
        nuevo.ts = meta.ts + 10;
        assert_eq!(s.merge(nuevo), Merge::Rejected);
        let mut viejo = Message::new(Conv::Channel("avisos".into()), 7, "Ana", Body::Texto { text: "antes".into() });
        viejo.ts = meta.ts - 10;
        assert_eq!(s.merge(viejo), Merge::New);

        // ...ni puede cambiar los permisos desde su PC.
        let golpe = ChannelMeta { readonly: false, admins: vec![7], ts: meta.ts + 100, by: 7 };
        assert!(!s.apply_meta("avisos", golpe));
        assert!(s.channel_meta("avisos").readonly);

        // Un administrador sí.
        let ok = ChannelMeta { readonly: true, admins: vec![me, 7], ts: meta.ts + 100, by: me };
        assert!(s.apply_meta("avisos", ok));
        assert!(s.channel_meta("avisos").can_post(7));
    }

    #[test]
    fn recordatorios_vencen_en_orden() {
        let mut s = temp_store("rem");
        let r = |id: u64, due: i64| Reminder {
            id,
            due,
            conv: Conv::general(),
            msg_id: None,
            text: format!("r{id}"),
            kind: ReminderKind::Recordatorio,
        };
        s.add_reminder(r(1, 300));
        s.add_reminder(r(2, 100));
        s.add_reminder(r(3, 200));
        assert_eq!(s.cfg.reminders.iter().map(|r| r.id).collect::<Vec<_>>(), vec![2, 3, 1]);
        let due = s.take_due(250);
        assert_eq!(due.iter().map(|r| r.id).collect::<Vec<_>>(), vec![2, 3]);
        assert_eq!(s.cfg.reminders.len(), 1);
        s.remove_reminder(1);
        assert!(s.take_due(i64::MAX).is_empty());
    }

    #[test]
    fn archivos_solo_para_quien_puede_verlos() {
        let mut s = temp_store("files");
        let me = s.me();
        let dir = std::env::temp_dir().join(format!("chatopc-test-archivos-{}", random_id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pliego.pdf");
        fs::write(&path, b"12345").unwrap();

        let dm = Conv::dm(me, 9);
        let privado =
            Message::new(dm.clone(), 9, "Ana", Body::Archivo { file_id: 77, name: "pliego.pdf".into(), size: 5 });
        s.merge(privado.clone());
        s.set_local_path(&dm, privado.id, &path);
        assert_eq!(s.file_path_for(77, 9).as_deref(), Some(path.as_path()));
        assert_eq!(s.file_path_for(77, 5), None, "un tercero no puede pedir un archivo de un privado");

        let canal =
            Message::new(Conv::general(), 9, "Ana", Body::Archivo { file_id: 78, name: "pliego.pdf".into(), size: 5 });
        s.merge(canal.clone());
        s.set_local_path(&Conv::general(), canal.id, &path);
        assert!(s.file_path_for(78, 5).is_some(), "en un canal lo puede pedir cualquiera");

        assert_eq!(s.file_path_for(78, 0), None, "una 0.3 (sin identificarse) solo recibe archivos míos");

        fs::write(&path, b"cambiado").unwrap();
        assert_eq!(s.file_path_for(78, 5), None, "si el archivo cambió de tamaño no se sirve");
        let _ = fs::remove_dir_all(dir);
    }

    // ----- Grupos

    fn texto(conv: Conv, author: u64, text: &str) -> Message {
        Message::new(conv, author, "Alguien", Body::Texto { text: text.into() })
    }

    #[test]
    fn grupo_solo_para_sus_integrantes() {
        let mut st = temp_store("grupo");
        let me = st.me();
        let (ana, beto, intruso) = (11, 22, 99);
        let (id, meta) = st.create_group("  Comisión   45/2026 ", &[ana, beto]).unwrap();
        assert_eq!(meta.name, "Comisión 45/2026");
        assert!(meta.has(me) && meta.has(ana) && meta.has(beto));
        let conv = Conv::Group(id);

        // Mensajes: de integrantes sí, de otros no.
        assert_eq!(st.merge(texto(conv.clone(), ana, "hola")), Merge::New);
        assert_eq!(st.merge(texto(conv.clone(), intruso, "me cuelo")), Merge::Rejected);

        // Se reparte solo a los integrantes; se sincroniza solo con ellos.
        let mut aud = st.audience(&conv).unwrap();
        aud.sort_unstable();
        assert_eq!(aud, vec![ana, beto]);
        assert_eq!(st.sync_payload(0, beto).1.iter().filter(|m| m.conv == conv).count(), 1);
        assert_eq!(st.sync_payload(0, intruso).1.iter().filter(|m| m.conv == conv).count(), 0);
        assert_eq!(st.groups_for(intruso).len(), 0);
        assert!(!st.can_see(&conv, intruso));

        // Un no integrante no puede cambiar el grupo; un integrante sí.
        let mut falso = meta.clone();
        falso.members.push(intruso);
        falso.by = intruso;
        falso.ts += 10;
        assert!(!st.apply_group(id, falso));
        let mut nuevo = st.group(id).unwrap().clone();
        nuevo.members.push(33);
        nuevo.by = ana;
        nuevo.ts += 10;
        assert!(st.apply_group(id, nuevo));
        assert!(st.group(id).unwrap().has(33));

        // Salir: deja de estar en mi lista y no acepto más mensajes.
        let (after, notify) = st.change_group(id, |g| g.members.retain(|m| *m != me)).unwrap();
        assert!(!after.has(me));
        assert!(notify.contains(&ana) && notify.contains(&33));
        assert!(st.my_groups().is_empty());
        assert_eq!(st.merge(texto(conv, ana, "¿seguís?")), Merge::Rejected);
    }

    #[test]
    fn grupo_ajeno_no_se_acepta() {
        let mut st = temp_store("grupo-ajeno");
        // Un grupo nuevo armado por alguien que no figura en él: se rechaza.
        let meta = GroupMeta { name: "x".into(), members: vec![1, 2], ts: 5, by: 3 };
        assert!(!st.apply_group(7, meta));
        assert!(st.group(7).is_none());
        assert_eq!(clean_group_name("   \n  "), None);
    }

    // ----- Eliminar canales

    #[test]
    fn canal_eliminado_no_vuelve() {
        let mut st = temp_store("borrar-canal");
        let me = st.me();
        assert!(st.add_channel("compras", 100));
        assert_eq!(st.merge(texto(Conv::Channel("compras".into()), 5, "viejo")), Merge::New);

        // #general y #avisos no se pueden eliminar.
        assert!(!st.can_delete_channel("general", me));
        assert!(!st.delete_channel("avisos", now_ms(), me));

        let ts = now_ms();
        assert!(st.can_delete_channel("compras", me));
        assert!(st.delete_channel("compras", ts, me));
        assert!(!st.channels.contains_key("compras"));
        assert!(st.messages(&Conv::Channel("compras".into())).is_empty());

        // Otro PC que todavía lo tiene no lo puede traer de vuelta...
        assert!(!st.add_channel("compras", 100));
        let mut viejo = texto(Conv::Channel("compras".into()), 5, "de antes");
        viejo.ts = ts - 1000;
        assert_eq!(st.merge(viejo), Merge::Rejected);
        // ...pero sí se puede crear de nuevo más adelante.
        assert!(st.add_channel("compras", ts + 1));
    }

    #[test]
    fn solo_admins_eliminan_canal_con_dueños() {
        let mut st = temp_store("borrar-permisos");
        let me = st.me();
        st.add_channel("avisos-rrhh", 100);
        let meta = ChannelMeta { readonly: true, admins: vec![42], ts: 200, by: 42 };
        assert!(st.apply_meta("avisos-rrhh", meta));
        assert!(!st.can_delete_channel("avisos-rrhh", me));
        assert!(!st.delete_channel("avisos-rrhh", now_ms(), me));
        assert!(st.delete_channel("avisos-rrhh", now_ms(), 42));
    }

    // ----- Fotos de perfil

    #[test]
    fn foto_de_perfil_solo_si_es_mas_nueva() {
        let mut st = temp_store("foto");
        let (a, b) = (b"vieja".to_vec(), b"nueva".to_vec());
        assert!(st.apply_avatar(7, 100, Some(&a)));
        assert!(st.apply_avatar(7, 200, Some(&b)));
        // Una copia vieja que llega tarde no pisa la nueva.
        assert!(!st.apply_avatar(7, 150, Some(&a)));
        assert_eq!(st.avatar_png(7).unwrap(), b);
        // Quitarla deja constancia (la vieja no vuelve).
        assert!(st.apply_avatar(7, 300, None));
        assert!(st.avatar_png(7).is_none());
        assert!(!st.apply_avatar(7, 250, Some(&a)));
        assert!(st.avatars().is_empty());
        // Se recuerda al reabrir.
        let dir = st.dir().to_path_buf();
        st.apply_avatar(8, 5, Some(&a));
        let st2 = Store::open_at(dir);
        assert_eq!(st2.avatar_ts(7), 300);
        assert_eq!(st2.avatars(), vec![(8, 5)]);
    }
}
