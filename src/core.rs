//! Núcleo de OPC: todo lo que tiene que seguir funcionando aunque la
//! ventana esté oculta en la bandeja (recibir y guardar mensajes, avisar,
//! recordatorios, mensajes programados, estado "Ausente" y guardado).
//!
//! Corre en su propio hilo. La interfaz lo usa para enviar y recibe de él los
//! eventos que solo le importan a la pantalla (avisos en el chat, "escribiendo…").

use crate::net::{self, Net, NetEvent, Packet, WireMsg, MAX_TEXT_CHARS};
use crate::platform;
use crate::store::{self, Body, Conv, Delivery, Merge, Message, Reminder, ReminderKind, Status, Store};
use eframe::egui;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Pasados estos segundos sin tocar el PC, el estado pasa a "Ausente".
const AWAY_AFTER_SECS: u64 = 10 * 60;
/// Imágenes hasta este tamaño se descargan solas para verlas en el chat.
pub const AUTO_IMAGE_BYTES: u64 = 25 * 1024 * 1024;

pub enum UiEvent {
    Notice(Conv, String),
    Typing(Conv, u64),
    StopTyping(Option<Conv>, u64),
    /// Abrir una conversación (por ejemplo, al pulsar una notificación).
    Open(Conv, Option<u64>),
    /// Una conversación dejó de existir para mí (canal eliminado, salí del grupo).
    Closed(Conv),
}

pub struct Core {
    pub store: Arc<Mutex<Store>>,
    pub net: Net,
    pub me: u64,
    /// Conversación abierta en pantalla.
    pub current: Mutex<Conv>,
    pub auto_away: AtomicBool,
    ui_tx: Sender<UiEvent>,
    ctx: egui::Context,
    last_toast: Mutex<HashMap<Conv, Instant>>,
    /// Descargas automáticas de imágenes (id de mensaje → último intento).
    auto_tries: Mutex<HashMap<u64, Instant>>,
}

pub fn images_dir(store: &Store) -> PathBuf {
    store.dir().join("imagenes")
}

pub fn pasted_dir(store: &Store) -> PathBuf {
    store.dir().join("enviadas")
}

pub fn is_image_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".bmp"].iter().any(|e| lower.ends_with(e))
}

impl Core {
    /// Abre los datos, arranca la red y el hilo del núcleo.
    pub fn start(ctx: egui::Context) -> (Arc<Core>, Receiver<UiEvent>) {
        let store = Store::open();
        platform::setup_notifications(store.dir());
        let (me, name, status) = (store.me(), store.cfg.name.clone(), store.cfg.status);
        let store = Arc::new(Mutex::new(store));
        let (net, net_rx) =
            net::start(me, name, status, store.clone(), ctx.clone()).expect("No se pudo iniciar la red de OPC");
        let (ui_tx, ui_rx) = mpsc::channel();
        let core = Arc::new(Core {
            store,
            net,
            me,
            current: Mutex::new(Conv::general()),
            auto_away: AtomicBool::new(false),
            ui_tx,
            ctx,
            last_toast: Mutex::new(HashMap::new()),
            auto_tries: Mutex::new(HashMap::new()),
        });
        let worker = core.clone();
        std::thread::Builder::new()
            .name("chat-opc-nucleo".into())
            .spawn(move || worker.run(net_rx))
            .expect("hilo del núcleo");
        (core, ui_rx)
    }

    fn run(self: Arc<Self>, rx: Receiver<NetEvent>) {
        let mut last_save = Instant::now();
        loop {
            match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(ev) => self.handle(ev),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.update_away();
            self.fire_due();
            if last_save.elapsed() > Duration::from_secs(2) {
                let mut st = self.store.lock().unwrap();
                if st.needs_save() {
                    st.save();
                }
                last_save = Instant::now();
            }
        }
    }

    fn ui(&self, ev: UiEvent) {
        let _ = self.ui_tx.send(ev);
        self.ctx.request_repaint();
    }

    pub fn notice(&self, conv: Conv, text: impl Into<String>) {
        self.ui(UiEvent::Notice(conv, text.into()));
    }

    pub fn my_name(&self) -> String {
        self.store.lock().unwrap().cfg.name.clone()
    }

    pub fn effective_status(&self) -> Status {
        if self.auto_away.load(Ordering::Relaxed) {
            Status::Ausente
        } else {
            self.store.lock().unwrap().cfg.status
        }
    }

    /// Guarda todo y avisa a los demás que nos vamos (al salir de la app).
    pub fn shutdown(&self) {
        if let Ok(mut st) = self.store.lock() {
            st.save();
        }
        self.net.say_goodbye();
    }

    // ================================================================ Red

    fn handle(&self, ev: NetEvent) {
        match ev {
            NetEvent::Packet(p) => self.on_packet(p),
            NetEvent::Legacy(w) => {
                let conv = if w.private { Conv::dm(self.me, w.from_id) } else { Conv::general() };
                let msg = Message::new(conv, w.from_id, &w.from_name, Body::Texto { text: w.text });
                self.on_incoming(msg);
            }
            NetEvent::PeerJoined(id) => {
                let Some(peer) = self.net.peer(id) else { return };
                self.notice(Conv::general(), format!("{} se ha conectado", peer.name));
                let (pending, since) = {
                    let mut st = self.store.lock().unwrap();
                    st.remember_name(id, &peer.name);
                    (st.pending_for(id), st.sync_since())
                };
                if !peer.legacy {
                    if let Some(pkt) = self.my_avatar_packet() {
                        self.net.send_to(&[id], &pkt, None);
                    }
                    for m in pending {
                        self.net.send_to(
                            &[id],
                            &Packet::Msg { msg: Box::new(m.for_wire()) },
                            Some((m.conv.clone(), m.id)),
                        );
                    }
                    self.net.request_sync(id, since);
                }
            }
            NetEvent::PeerLeft(id, name) => {
                self.ui(UiEvent::StopTyping(None, id));
                self.notice(Conv::general(), format!("{name} se ha desconectado"));
            }
            NetEvent::Delivered { conv, msg_id, ok } => {
                let d = if ok { Delivery::Enviado } else { Delivery::Pendiente };
                self.store.lock().unwrap().set_delivery(&conv, msg_id, d);
            }
            NetEvent::Synced(r) => {
                let mut st = self.store.lock().unwrap();
                // El compañero ya validó el permiso cuando aplicó el borrado.
                for (id, ts) in r.deleted {
                    st.apply_synced_deletion(&id, ts);
                }
                for (id, meta) in r.groups {
                    st.apply_group(id, meta);
                }
                for (id, created) in r.channels {
                    st.add_channel(&id, created);
                }
                for (id, m) in r.meta {
                    st.apply_meta(&id, m);
                }
                for m in r.messages {
                    st.merge(sanitize(m));
                }
                drop(st);
                self.ctx.request_repaint();
            }
            NetEvent::FileDone { conv, msg_id, result } => {
                let auto = self.auto_tries.lock().unwrap().contains_key(&msg_id);
                match result {
                    Ok(path) => {
                        self.auto_tries.lock().unwrap().remove(&msg_id);
                        self.store.lock().unwrap().set_local_path(&conv, msg_id, &path);
                    }
                    Err(e) if !auto => self.notice(conv, format!("No se pudo descargar el archivo: {e}")),
                    Err(_) => {} // se reintenta más tarde, sin molestar
                }
                self.ctx.request_repaint();
            }
        }
    }

    /// Mi foto de perfil para mandar (None si nunca puse ni quité una).
    fn my_avatar_packet(&self) -> Option<Packet> {
        let st = self.store.lock().unwrap();
        let ts = st.avatar_ts(self.me);
        if ts == 0 {
            return None;
        }
        let png = st.avatar_png(self.me).map(|b| hex_encode(&b)).unwrap_or_default();
        Some(Packet::Avatar { from: self.me, ts, png })
    }

    /// Cambia (o quita, con `None`) mi foto y se la manda a todos los conectados.
    /// `image` es el archivo tal cual; devuelve un error para mostrar si no sirve.
    pub fn set_my_avatar(&self, image: Option<&[u8]>) -> Result<(), String> {
        let png = match image {
            Some(bytes) => Some(
                crate::images::normalize_avatar(bytes, 12_000)
                    .ok_or("No se pudo leer esa imagen. Probá con una foto JPG o PNG.")?,
            ),
            None => None,
        };
        let ts = store::now_ms().max(self.store.lock().unwrap().avatar_ts(self.me) + 1);
        self.store.lock().unwrap().apply_avatar(self.me, ts, png.as_deref());
        if let Some(pkt) = self.my_avatar_packet() {
            self.net.broadcast(&pkt);
        }
        self.ctx.request_repaint();
        Ok(())
    }

    fn on_packet(&self, p: Packet) {
        match p {
            Packet::Msg { msg } => self.on_incoming(sanitize(*msg)),
            Packet::Channel { id, created } => {
                self.store.lock().unwrap().add_channel(&id, created);
                self.ctx.request_repaint();
            }
            Packet::Avatar { from, ts, png } => {
                if from == self.me || png.len() > 200_000 {
                    return;
                }
                let photo = if png.is_empty() {
                    None
                } else {
                    let Some(raw) = hex_decode(&png) else { return };
                    // Llega ya chica; se vuelve a procesar para no guardar nada raro.
                    let Some(clean) = crate::images::normalize_avatar(&raw, 512) else { return };
                    Some(clean)
                };
                if self.store.lock().unwrap().apply_avatar(from, ts, photo.as_deref()) {
                    self.ctx.request_repaint();
                }
            }
            Packet::Meta { id, meta } => {
                self.store.lock().unwrap().apply_meta(&id, meta);
                self.ctx.request_repaint();
            }
            Packet::ChannelDeleted { id, ts, by } => {
                if self.store.lock().unwrap().delete_channel(&id, ts, by) {
                    self.ui(UiEvent::Closed(Conv::Channel(id)));
                }
                self.ctx.request_repaint();
            }
            Packet::Group { id, meta } => {
                let (was, now, name, who) = {
                    let mut st = self.store.lock().unwrap();
                    let was = st.group(id).is_some_and(|g| g.has(self.me));
                    st.apply_group(id, meta);
                    let g = st.group(id).cloned().unwrap_or_default();
                    let who = st.name_of(g.by).unwrap_or("Alguien").to_string();
                    (was, g.has(self.me), g.name, who)
                };
                if !was && now {
                    self.toast(
                        &format!("Te sumaron al grupo «{name}»"),
                        &format!("{who} te agregó."),
                        Conv::Group(id),
                        None,
                    );
                } else if was && !now {
                    self.ui(UiEvent::Closed(Conv::Group(id)));
                }
                self.ctx.request_repaint();
            }
            Packet::Typing { from, conv } => {
                let valid = match &conv {
                    Conv::Channel(_) => true,
                    Conv::Dm(..) => conv.other(self.me) == Some(from),
                    Conv::Group(_) => self.store.lock().unwrap().can_see(&conv, from),
                };
                if from != self.me && valid {
                    self.ui(UiEvent::Typing(conv, from));
                }
            }
            Packet::Read { from, conv, up_to } => {
                if matches!(conv, Conv::Dm(..)) && conv.other(self.me) == Some(from) {
                    self.store.lock().unwrap().set_peer_read(&conv, up_to);
                    self.ctx.request_repaint();
                }
            }
            Packet::SyncRequest { .. } | Packet::FileRequest { .. } => {}
        }
    }

    fn on_incoming(&self, msg: Message) {
        let outcome = self.store.lock().unwrap().merge(msg.clone());
        if outcome == Merge::New && msg.author != self.me {
            self.ui(UiEvent::StopTyping(Some(msg.conv.clone()), msg.author));
            self.maybe_notify(&msg);
        }
        self.ctx.request_repaint();
    }

    fn maybe_notify(&self, msg: &Message) {
        if msg.deleted.v {
            return;
        }
        // Aviso urgente: siempre, aunque esté silenciado u ocupado. La ventana se
        // trae al frente y muestra el aviso hasta que lo confirme.
        let recent = msg.ts > store::now_ms() - 3 * 24 * 3600 * 1000;
        if msg.urgent && recent {
            self.toast(
                &format!("Aviso urgente de {}", msg.author_name),
                &msg.preview(),
                msg.conv.clone(),
                Some(msg.id),
            );
            platform::show_main_window();
            self.ctx.request_repaint();
            return;
        }
        let watching = platform::main_window_active() && *self.current.lock().unwrap() == msg.conv;
        if watching {
            return;
        }
        let (my_name, notify_channels, muted) = {
            let st = self.store.lock().unwrap();
            (st.cfg.name.clone(), st.cfg.notify_channels, st.is_muted(&msg.conv))
        };
        if muted && !msg.mentions(&my_name) {
            return;
        }
        // Los grupos avisan como los privados: son conversaciones con pocas personas.
        let is_dm = matches!(msg.conv, Conv::Dm(..) | Conv::Group(_));
        let mention = msg.mentions(&my_name);
        let busy = matches!(self.effective_status(), Status::Ocupado | Status::Reunion);
        if !(is_dm || mention || (notify_channels && !busy)) {
            return;
        }
        // Antispam para canales con mucho movimiento (nunca para privados ni menciones).
        let routine = !is_dm && !mention;
        {
            let mut last = self.last_toast.lock().unwrap();
            if routine && last.get(&msg.conv).is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
                return;
            }
            last.insert(msg.conv.clone(), Instant::now());
        }
        let group_name = match &msg.conv {
            Conv::Group(id) => self.store.lock().unwrap().group(*id).map(|g| g.name.clone()).unwrap_or_default(),
            _ => String::new(),
        };
        let title = match (&msg.conv, mention) {
            (Conv::Dm(..), _) => msg.author_name.clone(),
            (Conv::Group(_), _) => format!("{} en «{group_name}»", msg.author_name),
            (Conv::Channel(id), true) => format!("{} te mencionó en #{id}", msg.author_name),
            (Conv::Channel(id), false) => format!("{} en #{id}", msg.author_name),
        };
        self.toast(&title, &msg.preview(), msg.conv.clone(), None);
    }

    /// Notificación de Windows que, al pulsarla, abre la app en esa conversación.
    pub fn toast(&self, title: &str, body: &str, conv: Conv, msg_id: Option<u64>) {
        let (tx, ctx) = (self.ui_tx.clone(), self.ctx.clone());
        platform::toast(title, body, move || {
            let _ = tx.send(UiEvent::Open(conv.clone(), msg_id));
            platform::show_main_window();
            ctx.request_repaint();
        });
    }

    // ================================================================ Envío

    /// Guarda y envía un mensaje propio nuevo.
    pub fn publish(&self, mut msg: Message) {
        let conv = msg.conv.clone();
        match conv.other(self.me) {
            Some(peer) => {
                msg.local.delivery = Delivery::Pendiente;
                self.store.lock().unwrap().merge(msg.clone());
                match self.net.peer(peer) {
                    Some(p) if p.legacy => {
                        if let Some(text) = msg.text() {
                            let wire = WireMsg {
                                from_id: self.me,
                                from_name: msg.author_name.clone(),
                                text: text.to_string(),
                                private: true,
                            };
                            self.net.send_legacy(peer, wire);
                            self.store.lock().unwrap().set_delivery(&conv, msg.id, Delivery::Enviado);
                        } else {
                            self.notice(
                                conv.clone(),
                                format!("{} usa una versión antigua: solo puede recibir texto", p.name),
                            );
                        }
                    }
                    Some(_) => self.net.send_to(
                        &[peer],
                        &Packet::Msg { msg: Box::new(msg.for_wire()) },
                        Some((conv.clone(), msg.id)),
                    ),
                    None => {} // queda pendiente hasta que se conecte
                }
            }
            None if conv.is_group() => {
                // A los integrantes conectados; los demás lo reciben al sincronizar.
                let audience = {
                    let mut st = self.store.lock().unwrap();
                    st.merge(msg.clone());
                    st.audience(&conv).unwrap_or_default()
                };
                self.net.send_to(&audience, &Packet::Msg { msg: Box::new(msg.for_wire()) }, None);
            }
            None => {
                self.store.lock().unwrap().merge(msg.clone());
                self.net.broadcast(&Packet::Msg { msg: Box::new(msg.for_wire()) });
                if conv == Conv::general() {
                    if let Some(text) = msg.text() {
                        for id in self.net.legacy_peers() {
                            let wire = WireMsg {
                                from_id: self.me,
                                from_name: msg.author_name.clone(),
                                text: text.to_string(),
                                private: false,
                            };
                            self.net.send_legacy(id, wire);
                        }
                    }
                }
            }
        }
        self.store.lock().unwrap().mark_read(&conv);
        self.ctx.request_repaint();
    }

    /// Reenvía un mensaje tras cambiar reacciones, votos, fijado, edición o borrado.
    pub fn share_update(&self, msg: Message) {
        let pkt = Packet::Msg { msg: Box::new(msg.for_wire()) };
        self.send_to_audience(&msg.conv, &pkt);
    }

    /// Manda un paquete a quienes participan de la conversación (a todos si es un canal).
    pub fn send_to_audience(&self, conv: &Conv, pkt: &Packet) {
        let audience = self.store.lock().unwrap().audience(conv);
        match audience {
            Some(ids) => self.net.send_to(&ids, pkt, None),
            None => self.net.broadcast(pkt),
        }
    }

    /// Confirma que leí un aviso urgente (lo ven todos, como una reacción).
    pub fn ack_urgent(&self, conv: &Conv, id: u64) {
        let me = self.me;
        self.edit_message(conv, id, |m| {
            if !m.acked_by().contains(&me) {
                m.toggle_reaction(me, store::ACK);
            }
        });
    }

    /// Cambia un mensaje guardado y lo comparte.
    pub fn edit_message(&self, conv: &Conv, id: u64, f: impl FnOnce(&mut Message)) {
        let edited = self.store.lock().unwrap().edit(conv, id, f);
        if let Some(m) = edited {
            self.share_update(m);
        }
        self.ctx.request_repaint();
    }

    /// ¿Puedo publicar en esta conversación? (canales de solo lectura).
    pub fn can_post(&self, conv: &Conv) -> bool {
        match conv {
            Conv::Channel(id) => self.store.lock().unwrap().channel_meta(id).can_post(self.me),
            Conv::Dm(..) => true,
            Conv::Group(id) => self.store.lock().unwrap().group(*id).is_some_and(|g| g.has(self.me)),
        }
    }

    /// Elimina un canal para todos (si tengo permiso).
    pub fn delete_channel(&self, id: &str) -> bool {
        let ts = store::now_ms();
        let done = {
            let mut st = self.store.lock().unwrap();
            st.can_delete_channel(id, self.me) && st.delete_channel(id, ts, self.me)
        };
        if done {
            self.net.broadcast(&Packet::ChannelDeleted { id: id.to_string(), ts, by: self.me });
        }
        self.ctx.request_repaint();
        done
    }

    /// Crea un grupo y avisa a sus integrantes. Devuelve su conversación.
    pub fn create_group(&self, name: &str, members: &[u64]) -> Option<Conv> {
        let (id, meta) = self.store.lock().unwrap().create_group(name, members)?;
        let others: Vec<u64> = meta.members.iter().copied().filter(|m| *m != self.me).collect();
        self.net.send_to(&others, &Packet::Group { id, meta }, None);
        self.ctx.request_repaint();
        Some(Conv::Group(id))
    }

    /// Cambia un grupo (nombre, integrantes, salir) y avisa a los de antes y de ahora.
    pub fn change_group(&self, id: u64, f: impl FnOnce(&mut store::GroupMeta)) -> bool {
        let changed = self.store.lock().unwrap().change_group(id, f);
        let ok = changed.is_some();
        if let Some((meta, notify)) = changed {
            self.net.send_to(&notify, &Packet::Group { id, meta }, None);
        }
        self.ctx.request_repaint();
        ok
    }

    pub fn change_channel_meta(&self, id: &str, f: impl FnOnce(&mut store::ChannelMeta)) {
        let changed = self.store.lock().unwrap().change_meta(id, f);
        if let Some(meta) = changed {
            self.net.broadcast(&Packet::Meta { id: id.to_string(), meta });
        }
        self.ctx.request_repaint();
    }

    /// Envía archivos desde rutas locales (se sirven desde donde están).
    pub fn send_files(&self, conv: &Conv, paths: Vec<PathBuf>) {
        for path in paths {
            if path.is_dir() {
                self.notice(conv.clone(), "No se pueden enviar carpetas: comprimila en un .zip primero");
                continue;
            }
            let Ok(meta) = std::fs::metadata(&path) else { continue };
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "archivo".into());
            let body = Body::Archivo { file_id: store::random_id(), name, size: meta.len() };
            let mut msg = Message::new(conv.clone(), self.me, &self.my_name(), body);
            msg.local.path = Some(path.to_string_lossy().to_string());
            self.publish(msg);
        }
    }

    /// Guarda una imagen pegada como PNG y la envía.
    pub fn send_pasted_image(&self, conv: &Conv, width: usize, height: usize, rgba: &[u8]) {
        let dir = pasted_dir(&self.store.lock().unwrap());
        let _ = std::fs::create_dir_all(&dir);
        let name = format!("captura {}.png", chrono::Local::now().format("%Y-%m-%d %H.%M.%S"));
        let path = unique(&dir, &name);
        match image::save_buffer(&path, rgba, width as u32, height as u32, image::ExtendedColorType::Rgba8) {
            Ok(()) => self.send_files(conv, vec![path]),
            Err(e) => self.notice(conv.clone(), format!("No se pudo pegar la imagen: {e}")),
        }
    }

    /// Descarga sola una imagen para verla en el chat (con reintentos espaciados).
    pub fn auto_download(&self, m: &Message) {
        let Body::Archivo { file_id, name, size } = &m.body else { return };
        let audience = self.store.lock().unwrap().audience(&m.conv);
        if *size > AUTO_IMAGE_BYTES
            || self.net.download_progress(m.id).is_some()
            || !self.net.anyone_for(audience.as_deref())
        {
            return;
        }
        {
            let mut tries = self.auto_tries.lock().unwrap();
            if tries.get(&m.id).is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
                return;
            }
            tries.insert(m.id, Instant::now());
        }
        let dir = images_dir(&self.store.lock().unwrap());
        self.net.download_file(m.author, m.conv.clone(), m.id, *file_id, name.clone(), dir);
    }

    // ================================================================ Tiempo

    fn update_away(&self) {
        let idle = platform::idle_seconds();
        let chosen = self.store.lock().unwrap().cfg.status;
        let away = self.auto_away.load(Ordering::Relaxed);
        if !away && chosen == Status::Disponible && idle >= AWAY_AFTER_SECS {
            self.auto_away.store(true, Ordering::Relaxed);
            self.net.set_status(Status::Ausente);
            self.ctx.request_repaint();
        } else if away && (idle < 5 || chosen != Status::Disponible) {
            self.auto_away.store(false, Ordering::Relaxed);
            self.net.set_status(chosen);
            self.ctx.request_repaint();
        }
    }

    fn fire_due(&self) {
        let due = self.store.lock().unwrap().take_due(store::now_ms());
        for r in due {
            self.fire(r);
        }
    }

    fn fire(&self, r: Reminder) {
        match r.kind {
            ReminderKind::Recordatorio => {
                self.notice(r.conv.clone(), format!("⏰ Recordatorio: {}", r.text));
                self.toast("⏰ Recordatorio", &r.text, r.conv, r.msg_id);
            }
            ReminderKind::Mensaje => {
                if !self.can_post(&r.conv) {
                    let text = "No se pudo enviar un mensaje programado: el canal ahora es de solo lectura";
                    self.notice(r.conv.clone(), text);
                    self.toast("Mensaje programado no enviado", text, r.conv, None);
                    return;
                }
                let text: String = r.text.chars().take(MAX_TEXT_CHARS).collect();
                let msg = Message::new(r.conv.clone(), self.me, &self.my_name(), Body::Texto { text });
                self.publish(msg);
                self.notice(r.conv, "Se envió tu mensaje programado");
            }
        }
    }
}

/// Recorta lo que llega de la red a tamaños razonables.
fn sanitize(mut msg: Message) -> Message {
    if let Body::Texto { text } = &mut msg.body {
        *text = text.chars().take(MAX_TEXT_CHARS).collect();
    }
    if let Some(t) = &mut msg.edit.v {
        *t = t.chars().take(MAX_TEXT_CHARS).collect();
    }
    if let Some(r) = &mut msg.reply {
        r.preview = r.preview.chars().take(140).collect();
        r.author_name = r.author_name.chars().take(40).collect();
    }
    msg.author_name = msg.author_name.chars().take(40).collect();
    msg
}

fn unique(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let stem = name.trim_end_matches(".png");
    (1..).map(|i| dir.join(format!("{stem} ({i}).png"))).find(|p| !p.exists()).expect("siempre hay un nombre libre")
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn hexadecimal_ida_y_vuelta() {
        let data: Vec<u8> = (0..=255).collect();
        assert_eq!(super::hex_decode(&super::hex_encode(&data)).unwrap(), data);
        assert!(super::hex_decode("abc").is_none());
        assert!(super::hex_decode("zz").is_none());
    }
}
