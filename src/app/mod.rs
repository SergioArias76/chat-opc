//! Interfaz de OPC. Lo que tiene que funcionar con la ventana oculta
//! (red, avisos, recordatorios) vive en `core.rs`; acá solo se dibuja y se
//! traducen los clics en acciones.

use crate::core::{self, Core, UiEvent};
use crate::gifs::GifPicker;
use crate::icons::{self, Icon};
use crate::images::{self, Thumb, Thumbs};
use crate::net::{self, PeerInfo, UpdateStatus, MAX_TEXT_CHARS};
use crate::platform;
use crate::richtext::{self, Block, Look, RichAction};
use crate::store::{
    self, sanitize_channel, Body, Conv, Delivery, Message, Reminder, ReminderKind, ReplyRef, Status, Store, REACTIONS,
};
use crate::theme::*;
use crate::tray::Tray;
use crate::update;
use crate::view::*;
use chrono::{Datelike, Duration as Days, Local, NaiveDate, TimeZone, Timelike, Weekday};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, Frame, Id, Key, Layout, Margin, Modifiers, Order, Rect,
    RichText, Sense, Stroke, TextureHandle, Vec2, ViewportCommand,
};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};

mod composer;
mod dialogs;
mod forms;
#[cfg(feature = "video")]
mod guion;
mod header;
mod messages;
mod sidebar;

/// Duración mínima de un fotograma: 60 FPS.
const FRAME_TIME: Duration = Duration::from_micros(16_667);
/// Mensajes que se muestran de golpe (más con "Ver mensajes anteriores").
const PAGE: usize = 150;
const GUTTER: f32 = 46.0;
const AVATAR_R: f32 = 16.0;
const COMPOSER_ID: &str = "composer-input";
/// Alto máximo de la caja de texto (≈ 8 renglones); más allá, barra de desplazamiento.
const COMPOSER_MAX_H: f32 = 180.0;

struct PollDraft {
    question: String,
    options: Vec<String>,
}

#[derive(PartialEq, Clone, Copy)]
enum Side {
    None,
    Search,
    Reminders,
}

/// Qué está haciendo la caja de texto.
enum Compose {
    Normal,
    Reply(ReplyRef),
    Edit(Conv, u64),
}

struct ReminderDraft {
    kind: ReminderKind,
    conv: Conv,
    msg_id: Option<u64>,
    text: String,
    date: NaiveDate,
    /// Mes que muestra el calendario.
    view: NaiveDate,
    hour: u32,
    minute: u32,
    /// Fecha y hora a elección (si no, botones rápidos).
    custom: bool,
}

enum PendingKind {
    Image { width: usize, height: usize, rgba: Vec<u8>, preview: TextureHandle },
    Files(Vec<PathBuf>),
}

/// Algo pegado con Ctrl+V que espera confirmación antes de enviarse.
struct PendingSend {
    conv: Conv,
    kind: PendingKind,
}

struct SettingsDraft {
    new_ip: String,
    autostart: bool,
    error: Option<String>,
}

struct PermsDraft {
    channel: String,
    add: Option<u64>,
}

struct ProfileDraft {
    name: String,
    note: String,
    error: Option<String>,
}

/// Diálogo de un grupo: crear uno nuevo (`id: None`) o ver/cambiar uno existente.
struct GroupDraft {
    id: Option<u64>,
    name: String,
    /// Personas elegidas (sin contarme).
    members: BTreeSet<u64>,
    filter: String,
    confirm_leave: bool,
}

enum Action {
    React(Conv, u64, String),
    /// Confirmar que leí un aviso urgente.
    Ack(Conv, u64),
    Mute(Conv, bool),
    Pin(Conv, u64, bool),
    Vote(Conv, u64, Option<usize>),
    Download(Conv, u64),
    AutoDownload(Conv, u64),
    Open(PathBuf),
    ShowInFolder(PathBuf),
    SaveCopy(PathBuf, String),
    Jump(Conv, u64),
    Reply(Conv, u64),
    Edit(Conv, u64),
    Delete(Conv, u64),
    Remind(Conv, u64),
    Rich(RichAction),
}

pub struct OfiChat {
    core: Arc<Core>,
    ui_rx: Receiver<UiEvent>,
    me: u64,
    current: Conv,
    input: String,
    name_edit: String,
    /// El próximo mensaje sale como aviso urgente.
    urgent_next: bool,
    /// Ventana "Tu perfil" (nombre, foto, estado).
    profile: Option<ProfileDraft>,
    /// Logo de la marca (arriba a la izquierda).
    /// Última versión de las fotos de perfil cargada en texturas.
    avatar_gen: u64,
    my_ip: String,
    focus_input: bool,
    last_frame: Instant,
    /// Con `--actualizar`, instala sola la primera versión nueva que encuentre.
    auto_update: bool,
    notices: HashMap<Conv, Vec<(i64, String)>>,
    typing: HashMap<Conv, HashMap<u64, Instant>>,
    last_typing_sent: Instant,
    read_sent: HashMap<Conv, i64>,
    /// Mensaje con la barra de acciones visible y el rectángulo de esa barra.
    hover: Option<(u64, Rect)>,
    hover_next: Option<(u64, Rect)>,
    /// Pasos a seguir en lugar del mouse y el teclado (solo para grabar videos).
    #[cfg(feature = "video")]
    guion: Option<guion::Guion>,
    side: Side,
    search: String,
    search_focus: bool,
    jump: Option<(u64, Instant, bool)>,
    show_count: usize,
    new_channel: Option<String>,
    poll: Option<PollDraft>,
    gif: Option<GifPicker>,
    show_pins: bool,
    compose: Compose,
    confirm_delete: Option<(Conv, u64)>,
    /// Canal a eliminar, esperando confirmación.
    confirm_delete_channel: Option<String>,
    group_edit: Option<GroupDraft>,
    /// Ventana "OPC se actualizó" con lo nuevo.
    news: Vec<&'static crate::novedades::Version>,
    reminder: Option<ReminderDraft>,
    perms: Option<PermsDraft>,
    settings: Option<SettingsDraft>,
    pending: Option<PendingSend>,
    tray: Option<Tray>,
    /// Arrancó con Windows: se esconde en la bandeja tras el primer fotograma.
    start_hidden: bool,
    frames: u64,
    paste_down: bool,
    was_active: bool,
    /// Desde dónde no leíste la conversación abierta (y si ya se desplazó hasta ahí).
    unread_marker: Option<(Conv, i64, bool)>,
    thumbs: Thumbs,
    /// Ancho real del contenido de cada mensaje propio (medido el cuadro anterior),
    /// para que el globo se ajuste al texto y quede contra la derecha.
    bubble_w: HashMap<u64, f32>,
    rich_cache: HashMap<u64, (i64, usize, Rc<Vec<Block>>)>,
    mention_names: Vec<String>,
    flash: Option<(String, Instant)>,
    last_title: String,
    /// Programa de OPC que se ve: el chat o Vacaciones.
    programa: crate::vacaciones::pantalla::Programa,
    vacaciones: crate::vacaciones::pantalla::Pantalla,
}

impl OfiChat {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install(&cc.egui_ctx);
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(h) = cc.window_handle() {
                if let RawWindowHandle::Win32(w) = h.as_raw() {
                    platform::set_main_window(w.hwnd.get());
                }
            }
        }
        let (core, ui_rx) = Core::start(cc.egui_ctx.clone());
        // Vacaciones atiende la red aunque nadie lo abra (puede ser la principal o un respaldo).
        let vac = crate::vacaciones::red::Servicio::iniciar(core.clone());
        let tray = Tray::create(core.clone(), cc.egui_ctx.clone());
        // Si se abre OPC otra vez, se muestra esta ventana en lugar de abrir otra copia.
        let show_ctx = cc.egui_ctx.clone();
        platform::listen_show_requests(move || show_ctx.request_repaint());
        let (me, name) = (core.me, core.my_name());
        let mut app = Self {
            core,
            ui_rx,
            me,
            current: Conv::general(),
            input: String::new(),
            name_edit: name,
            profile: None,
            avatar_gen: 0,
            urgent_next: false,
            my_ip: net::local_ip().unwrap_or_else(|| "sin red".into()),
            focus_input: true,
            last_frame: Instant::now(),
            auto_update: std::env::args().any(|a| a == "--actualizar"),
            notices: HashMap::new(),
            typing: HashMap::new(),
            last_typing_sent: Instant::now() - Duration::from_secs(10),
            read_sent: HashMap::new(),
            hover: None,
            hover_next: None,
            side: Side::None,
            search: String::new(),
            search_focus: false,
            jump: None,
            show_count: PAGE,
            new_channel: None,
            poll: None,
            gif: None,
            show_pins: false,
            compose: Compose::Normal,
            confirm_delete: None,
            confirm_delete_channel: None,
            group_edit: None,
            news: Vec::new(),
            reminder: None,
            perms: None,
            settings: None,
            pending: None,
            start_hidden: tray.is_some() && std::env::args().any(|a| a == "--bandeja"),
            tray,
            frames: 0,
            paste_down: false,
            was_active: true,
            unread_marker: None,
            thumbs: Thumbs::default(),
            rich_cache: HashMap::new(),
            bubble_w: HashMap::new(),
            mention_names: Vec::new(),
            flash: None,
            last_title: String::new(),
            programa: match std::env::var("CHATOPC_PROGRAMA").as_deref() {
                Ok("vacaciones") => crate::vacaciones::pantalla::Programa::Vacaciones,
                _ => Default::default(),
            },
            vacaciones: crate::vacaciones::pantalla::Pantalla::new(vac, cc.egui_ctx.clone()),
            #[cfg(feature = "video")]
            guion: guion::Guion::desde_entorno(),
        };
        // Solo para pruebas, y solo en un perfil de prueba: datos de ejemplo.
        if std::env::var("CHATOPC_PERFIL").is_ok() && std::env::var("CHATOPC_DEMO").is_ok() {
            app.store().seed_demo();
        }
        let news = app.store().take_news();
        app.news = news;
        // Solo para pruebas: poner una foto de perfil al arrancar.
        if let (Ok(_), Ok(foto)) = (std::env::var("CHATOPC_PERFIL"), std::env::var("CHATOPC_FOTO")) {
            if let Ok(bytes) = std::fs::read(foto) {
                let _ = app.core.set_my_avatar(Some(&bytes));
            }
        }
        // Solo para pruebas: estado con texto al arrancar.
        if let (Ok(_), Ok(nota)) = (std::env::var("CHATOPC_PERFIL"), std::env::var("CHATOPC_NOTA")) {
            app.store().set_status_note(&nota);
            app.core.net.set_note(nota);
        }
        // Solo para pruebas: abrir directamente un canal (CHATOPC_CANAL=avisos).
        let start = std::env::var("CHATOPC_CANAL").ok().and_then(|c| sanitize_channel(&c)).map(Conv::Channel);
        app.current = Conv::Channel("__inicio__".into());
        app.select(start.unwrap_or_else(Conv::general));
        // Solo para pruebas: abrir una ventana de diálogo al arrancar.
        match std::env::var("CHATOPC_DIALOGO").as_deref() {
            Ok("ajustes") => {
                app.settings =
                    Some(SettingsDraft { new_ip: String::new(), autostart: platform::autostart_enabled(), error: None })
            }
            Ok("permisos") => app.perms = Some(PermsDraft { channel: "avisos".into(), add: None }),
            Ok("programar") => {
                let mut d = app.reminder_for(
                    ReminderKind::Mensaje,
                    app.current.clone(),
                    None,
                    "Mañana 10 hs: apertura de sobres de la Licitación Pública 45/2026".into(),
                );
                d.hour = 10;
                app.reminder = Some(d);
            }
            Ok("recordar") => {
                app.reminder = Some(app.reminder_for(
                    ReminderKind::Recordatorio,
                    app.current.clone(),
                    None,
                    "Beto: Apertura de la Licitación Pública N° 45/2026 mañana 10 hs.".into(),
                ))
            }
            Ok("recordatorios") => app.side = Side::Reminders,
            Ok("grupo-demo") => {
                let g = app.store().my_groups().first().map(|(id, _)| *id);
                if let Some(id) = g {
                    app.select(Conv::Group(id));
                }
            }
            Ok("perfil") => app.open_profile(),
            Ok("emojis") => cc.egui_ctx.memory_mut(|m| m.open_popup(Id::new("selector-emojis"))),
            Ok("mas") => cc.egui_ctx.memory_mut(|m| m.open_popup(Id::new("menu-mas"))),
            Ok("sin-urgentes") => {
                let pending: Vec<(Conv, u64)> = {
                    let st = app.store();
                    st.pending_urgent().map(|m| (m.conv.clone(), m.id)).into_iter().collect()
                };
                for (c, id) in pending {
                    app.core.ack_urgent(&c, id);
                }
            }
            Ok("novedades") => app.news = crate::novedades::since("0.4.1", env!("CARGO_PKG_VERSION")),
            Ok("privado-demo") => app.select(Conv::dm(app.me, 1001)),
            Ok("gif") => app.gif = Some(GifPicker::open(&cc.egui_ctx)),
            Ok("grupo") => {
                app.group_edit = Some(GroupDraft {
                    id: None,
                    name: String::new(),
                    members: BTreeSet::new(),
                    filter: String::new(),
                    confirm_leave: false,
                })
            }
            _ => {}
        }
        app.notice(
            Conv::general(),
            "Bienvenido al chat de la Oficina Provincial de Contrataciones · tus compañeros aparecerán a la izquierda"
                .into(),
        );
        app
    }

    // ================================================================ Lógica

    fn store(&self) -> std::sync::MutexGuard<'_, Store> {
        self.core.store.lock().unwrap()
    }

    fn my_name(&self) -> String {
        self.core.my_name()
    }

    fn notice(&mut self, conv: Conv, text: String) {
        let list = self.notices.entry(conv).or_default();
        list.push((store::now_ms(), text));
        if list.len() > 50 {
            list.remove(0);
        }
    }

    fn flash(&mut self, text: impl Into<String>) {
        self.flash = Some((text.into(), Instant::now()));
    }

    fn person_name(&self, st: &Store, id: u64) -> String {
        if id == self.me {
            return "Tú".into();
        }
        self.core
            .net
            .peer(id)
            .map(|p| p.name)
            .or_else(|| st.name_of(id).map(String::from))
            .unwrap_or_else(|| "Alguien".into())
    }

    fn conv_title(&self, st: &Store, conv: &Conv) -> String {
        match conv {
            Conv::Channel(id) => format!("#{id}"),
            Conv::Dm(..) => self.person_name(st, conv.other(self.me).unwrap_or(0)),
            Conv::Group(id) => st.group(*id).map(|g| g.name.clone()).unwrap_or_else(|| "Grupo".into()),
        }
    }

    /// Personas conocidas (agenda y conectadas), sin contarme, por nombre.
    fn known_people(&self) -> Vec<(u64, String)> {
        let st = self.store();
        let mut people: Vec<(u64, String)> =
            st.cfg.names.iter().filter(|(id, _)| **id != self.me).map(|(id, n)| (*id, n.clone())).collect();
        for p in self.core.net.peers() {
            match people.iter_mut().find(|(id, _)| *id == p.id) {
                Some(entry) => entry.1 = p.name,
                None => people.push((p.id, p.name)),
            }
        }
        people.sort_by_key(|(_, n)| n.to_lowercase());
        people
    }

    fn select(&mut self, conv: Conv) {
        if self.current != conv {
            self.show_count = PAGE;
            self.show_pins = false;
            if !matches!(self.compose, Compose::Normal) {
                self.cancel_compose();
            }
            let (unread, since) = {
                let st = self.store();
                (st.unread(&conv).0, st.last_read(&conv))
            };
            self.unread_marker = (unread > 0).then(|| (conv.clone(), since, false));
        }
        *self.core.current.lock().unwrap() = conv.clone();
        self.current = conv;
        self.focus_input = true;
        self.hover = None;
    }

    fn poll_ui_events(&mut self) {
        while let Ok(ev) = self.ui_rx.try_recv() {
            match ev {
                UiEvent::Notice(conv, text) => self.notice(conv, text),
                UiEvent::Closed(conv) => {
                    if self.current == conv {
                        let what = if conv.is_group() {
                            "Ya no formás parte de ese grupo."
                        } else {
                            "Ese canal se eliminó."
                        };
                        self.select(Conv::general());
                        self.flash = Some((what.to_string(), Instant::now()));
                    }
                }
                UiEvent::Typing(conv, from) => {
                    self.typing.entry(conv).or_default().insert(from, Instant::now());
                }
                UiEvent::StopTyping(conv, from) => match conv {
                    Some(c) => {
                        if let Some(t) = self.typing.get_mut(&c) {
                            t.remove(&from);
                        }
                    }
                    None => {
                        for t in self.typing.values_mut() {
                            t.remove(&from);
                        }
                    }
                },
                UiEvent::Open(conv, msg) => {
                    self.select(conv);
                    if let Some(id) = msg {
                        self.jump = Some((id, Instant::now(), false));
                    }
                }
            }
        }
    }

    fn modal_open(&self) -> bool {
        self.new_channel.is_some()
            || self.poll.is_some()
            || self.gif.is_some()
            || self.confirm_delete.is_some()
            || self.confirm_delete_channel.is_some()
            || self.group_edit.is_some()
            || !self.news.is_empty()
            || self.profile.is_some()
            || self.reminder.is_some()
            || self.perms.is_some()
            || self.settings.is_some()
            || self.pending.is_some()
    }

    // ----- Envío

    fn cancel_compose(&mut self) {
        if matches!(self.compose, Compose::Edit(..)) {
            self.input.clear();
        }
        self.compose = Compose::Normal;
    }

    fn send_text(&mut self) {
        let text: String = self.input.trim().chars().take(MAX_TEXT_CHARS).collect();
        if text.is_empty() {
            return;
        }
        self.input.clear();
        match std::mem::replace(&mut self.compose, Compose::Normal) {
            Compose::Edit(conv, id) => {
                self.core.edit_message(&conv, id, |m| m.set_edit(text));
            }
            Compose::Reply(r) => {
                let mut msg = Message::new(self.current.clone(), self.me, &self.my_name(), Body::Texto { text });
                msg.reply = Some(r);
                msg.urgent = std::mem::take(&mut self.urgent_next);
                self.core.publish(msg);
                self.unread_marker = None;
            }
            Compose::Normal => {
                let mut msg = Message::new(self.current.clone(), self.me, &self.my_name(), Body::Texto { text });
                msg.urgent = std::mem::take(&mut self.urgent_next);
                self.core.publish(msg);
                self.unread_marker = None;
            }
        }
    }

    /// Manda un GIF de GIPHY (como mensaje con su dirección; ver `gifs.rs`).
    fn send_gif(&mut self, url: String) {
        let mut msg = Message::new(self.current.clone(), self.me, &self.my_name(), Body::Texto { text: url });
        if let Compose::Reply(r) = &self.compose {
            msg.reply = Some(r.clone());
            self.compose = Compose::Normal;
        }
        self.core.publish(msg);
        self.unread_marker = None;
    }

    fn send_typing(&mut self) {
        if self.last_typing_sent.elapsed() < Duration::from_millis(2500) || matches!(self.compose, Compose::Edit(..)) {
            return;
        }
        self.last_typing_sent = Instant::now();
        let pkt = net::Packet::Typing { from: self.me, conv: self.current.clone() };
        self.core.send_to_audience(&self.current, &pkt);
    }

    fn send_read_receipt(&mut self) {
        let Some(peer) = self.current.other(self.me) else { return };
        let latest = {
            let st = self.store();
            st.messages(&self.current).iter().rev().find(|m| m.author == peer).map(|m| m.ts)
        };
        let Some(ts) = latest else { return };
        if self.read_sent.get(&self.current).copied().unwrap_or(0) >= ts || self.core.net.peer(peer).is_none() {
            return;
        }
        self.read_sent.insert(self.current.clone(), ts);
        let pkt = net::Packet::Read { from: self.me, conv: self.current.clone(), up_to: ts };
        self.core.net.send_to(&[peer], &pkt, None);
    }

    fn create_channel(&mut self, raw: &str) {
        let Some(id) = sanitize_channel(raw) else { return };
        let created = store::now_ms();
        if self.store().add_channel(&id, created) {
            self.core.net.broadcast(&net::Packet::Channel { id: id.clone(), created });
        }
        self.select(Conv::Channel(id));
    }

    fn start_edit_input(&mut self, ctx: &egui::Context, text: String) {
        self.input = text;
        self.focus_input = true;
        let id = Id::new(COMPOSER_ID);
        if let Some(mut state) = egui::TextEdit::load_state(ctx, id) {
            let end = egui::text::CCursor::new(self.input.chars().count());
            state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
            state.store(ctx, id);
        }
    }

    fn reminder_for(&self, kind: ReminderKind, conv: Conv, msg_id: Option<u64>, text: String) -> ReminderDraft {
        let tomorrow = Local::now().date_naive() + Days::days(1);
        ReminderDraft {
            kind,
            conv,
            msg_id,
            text,
            date: tomorrow,
            view: tomorrow,
            hour: 9,
            minute: 0,
            custom: kind == ReminderKind::Mensaje,
        }
    }

    fn save_reminder(&mut self, d: &ReminderDraft, due: i64) {
        let r = Reminder {
            id: store::random_id(),
            due,
            conv: d.conv.clone(),
            msg_id: d.msg_id,
            text: d.text.clone(),
            kind: d.kind,
        };
        self.store().add_reminder(r);
        let what = match d.kind {
            ReminderKind::Recordatorio => "Te lo recuerdo",
            ReminderKind::Mensaje => "Se enviará",
        };
        self.flash(format!("{what} {}", due_label(due)));
    }

    fn apply(&mut self, ctx: &egui::Context, action: Action) {
        let me = self.me;
        match action {
            Action::Ack(conv, id) => self.core.ack_urgent(&conv, id),
            Action::Mute(conv, on) => self.store().set_muted(&conv, on),
            Action::React(conv, id, emoji) => self.core.edit_message(&conv, id, |m| m.toggle_reaction(me, &emoji)),
            Action::Vote(conv, id, opt) => self.core.edit_message(&conv, id, |m| m.set_vote(me, opt)),
            Action::Pin(conv, id, on) => self.core.edit_message(&conv, id, |m| m.set_pinned(on)),
            Action::Download(conv, id) => {
                let info = self.store().get(&conv, id).and_then(|m| match &m.body {
                    Body::Archivo { file_id, name, .. } => Some((m.author, *file_id, name.clone())),
                    _ => None,
                });
                if let Some((author, file_id, name)) = info {
                    self.core.net.download_file(author, conv, id, file_id, name, net::downloads_dir());
                }
            }
            Action::AutoDownload(conv, id) => {
                let m = self.store().get(&conv, id).cloned();
                if let Some(m) = m {
                    self.core.auto_download(&m);
                }
            }
            Action::Open(p) => platform::open_file(&p),
            Action::ShowInFolder(p) => platform::show_in_folder(&p),
            Action::SaveCopy(p, name) => {
                let dest = rfd::FileDialog::new().set_title("Guardar una copia").set_file_name(&name).save_file();
                if let Some(dest) = dest {
                    match std::fs::copy(&p, &dest) {
                        Ok(_) => self.flash(format!("Guardado en {}", dest.display())),
                        Err(e) => self.flash(format!("No se pudo guardar: {e}")),
                    }
                }
            }
            Action::Jump(conv, id) => {
                self.select(conv);
                self.jump = Some((id, Instant::now(), false));
            }
            Action::Reply(conv, id) => {
                let r = self.store().get(&conv, id).map(Message::reply_ref);
                if let Some(r) = r {
                    if matches!(self.compose, Compose::Edit(..)) {
                        self.input.clear();
                    }
                    self.compose = Compose::Reply(r);
                    self.focus_input = true;
                }
            }
            Action::Edit(conv, id) => {
                let text = self.store().get(&conv, id).and_then(|m| m.text().map(String::from));
                if let Some(text) = text {
                    self.compose = Compose::Edit(conv, id);
                    self.start_edit_input(ctx, text);
                }
            }
            Action::Delete(conv, id) => self.confirm_delete = Some((conv, id)),
            Action::Remind(conv, id) => {
                let text = self.store().get(&conv, id).map(|m| format!("{}: {}", m.author_name, m.preview()));
                if let Some(text) = text {
                    let text: String = text.replace('\n', " ").chars().take(200).collect();
                    self.reminder = Some(self.reminder_for(ReminderKind::Recordatorio, conv, Some(id), text));
                }
            }
            Action::Rich(RichAction::Copied(t)) => self.flash(format!("Copiado: {t}")),
            Action::Rich(RichAction::Search(t)) => {
                self.side = Side::Search;
                self.search = t;
                self.search_focus = true;
            }
        }
    }

    /// Texto analizado de un mensaje (se recalcula solo si cambia).
    fn rich(&mut self, m: &Message) -> Rc<Vec<Block>> {
        let key_names = self.mention_names.len();
        if let Some((ts, n, blocks)) = self.rich_cache.get(&m.id) {
            if *ts == m.edit.ts && *n == key_names {
                return blocks.clone();
            }
        }
        let blocks = Rc::new(richtext::parse(m.text().unwrap_or_default(), &self.mention_names));
        self.rich_cache.insert(m.id, (m.edit.ts, key_names, blocks.clone()));
        blocks
    }

    /// Ctrl+V con una imagen o archivos copiados: se prepara para enviar.
    fn check_paste(&mut self, ctx: &egui::Context) {
        let down = platform::paste_keys_down();
        let edge = down && !self.paste_down;
        self.paste_down = down;
        if !edge || !platform::main_window_active() || self.modal_open() || !self.core.can_post(&self.current) {
            return;
        }
        let Some(clip) = platform::clipboard_non_text() else { return };
        let kind = match clip {
            platform::Clip::Files(files) => PendingKind::Files(files),
            platform::Clip::Image { width, height, rgba } => {
                let Some(img) = image::RgbaImage::from_raw(width as u32, height as u32, rgba.clone()) else { return };
                let small =
                    if width > 1600 || height > 1600 { image::imageops::thumbnail(&img, 1600, 1600) } else { img };
                let color = egui::ColorImage::from_rgba_unmultiplied(
                    [small.width() as usize, small.height() as usize],
                    small.as_raw(),
                );
                let preview = ctx.load_texture("pegado", color, egui::TextureOptions::LINEAR);
                PendingKind::Image { width, height, rgba, preview }
            }
        };
        self.pending = Some(PendingSend { conv: self.current.clone(), kind });
    }
}

impl eframe::App for OfiChat {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Límite de 60 FPS (en reposo la app ni siquiera redibuja).
        let elapsed = self.last_frame.elapsed();
        if elapsed < FRAME_TIME {
            std::thread::sleep(FRAME_TIME - elapsed);
        }
        self.last_frame = Instant::now();
        self.load_avatars(ctx);
        // Solo para pruebas: abrir el privado con el primer compañero que aparezca.
        if std::env::var("CHATOPC_PERFIL").is_ok()
            && std::env::var("CHATOPC_DIALOGO").as_deref() == Ok("privado-conectado")
            && !matches!(self.current, Conv::Dm(..))
        {
            if let Some(p) = self.core.net.peers().first() {
                self.select(Conv::dm(self.me, p.id));
            }
        }
        self.frames += 1;
        if self.start_hidden && self.frames >= 2 {
            self.start_hidden = false;
            platform::hide_main_window();
        }

        // Cerrar la ventana = seguir en la bandeja (si está activado).
        if ctx.input(|i| i.viewport().close_requested()) {
            let to_tray = self.tray.is_some() && self.store().cfg.tray;
            if to_tray {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                platform::hide_main_window();
                let first = !self.store().cfg.tray_hint_shown;
                if first {
                    self.store().mark_tray_hint();
                    self.core.toast(
                        "OPC sigue abierto",
                        "Está junto al reloj y te avisa de los mensajes. Para salir del todo: clic derecho en el ícono → Salir.",
                        self.current.clone(),
                        None,
                    );
                }
            }
        }

        self.poll_ui_events();
        ctx.request_repaint_after(Duration::from_secs(1));

        let active = platform::main_window_active();
        if active && !self.was_active {
            // Al volver a la ventana, marcar desde dónde no leíste.
            let (unread, since) = {
                let st = self.store();
                (st.unread(&self.current).0, st.last_read(&self.current))
            };
            if unread > 0 {
                self.unread_marker = Some((self.current.clone(), since, false));
            }
        }
        self.was_active = active;

        if self.auto_update && matches!(self.core.net.update_status(), UpdateStatus::Idle) {
            if let Some((id, _, _)) = self.core.net.best_update() {
                self.auto_update = false;
                let store = self.core.store.clone();
                self.core.net.start_update(id, move || store.lock().unwrap().save());
            }
        }

        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() && self.core.can_post(&self.current) {
            self.core.send_files(&self.current, dropped);
        }
        self.check_paste(ctx);

        let peers = self.core.net.peers();
        self.mention_names = {
            let st = self.store();
            let mut names: Vec<String> = peers.iter().map(|p| p.name.clone()).collect();
            names.extend(st.cfg.names.values().cloned());
            names.push(st.cfg.name.clone());
            names.sort_by_key(|n| n.to_lowercase());
            names.dedup_by_key(|n| n.to_lowercase());
            names
        };

        let unread = {
            let mut st = self.store();
            if active {
                st.mark_read(&self.current);
            }
            st.total_unread()
        };
        let title =
            if unread > 0 { format!("({unread}) {}", crate::BRAND_SHORT) } else { crate::BRAND_SHORT.to_string() };
        if title != self.last_title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }

        if self.programa == crate::vacaciones::pantalla::Programa::Vacaciones {
            let mut programa = self.programa;
            self.vacaciones.ui(ctx, &mut programa, unread);
            self.programa = programa;
            self.draw_flash(ctx);
            self.hover = self.hover_next.take();
            return;
        }

        egui::SidePanel::left("sidebar")
            .resizable(false)
            .exact_width(272.0)
            .frame(Frame::new().fill(SIDEBAR).inner_margin(Margin::same(14)))
            .show(ctx, |ui| self.sidebar(ui, &peers));

        match self.side {
            Side::Search => {
                egui::SidePanel::right("side")
                    .resizable(false)
                    .exact_width(330.0)
                    .frame(Frame::new().fill(SIDEBAR).inner_margin(Margin::same(14)))
                    .show(ctx, |ui| self.search_panel(ctx, ui));
            }
            Side::Reminders => {
                egui::SidePanel::right("side")
                    .resizable(false)
                    .exact_width(330.0)
                    .frame(Frame::new().fill(SIDEBAR).inner_margin(Margin::same(14)))
                    .show(ctx, |ui| self.reminders_panel(ctx, ui));
            }
            Side::None => {}
        }

        egui::TopBottomPanel::top("header")
            .frame(Frame::new().fill(BG).inner_margin(Margin::symmetric(22, 12)))
            .show(ctx, |ui| self.header(ctx, ui, &peers));

        egui::TopBottomPanel::bottom("composer")
            .frame(Frame::new().fill(BG).inner_margin(Margin { left: 22, right: 22, top: 2, bottom: 14 }))
            .show_separator_line(false)
            .show(ctx, |ui| self.composer(ui));

        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(Margin::symmetric(22, 0)))
            .show(ctx, |ui| self.messages(ctx, ui));

        self.dialogs(ctx);
        self.draw_flash(ctx);

        if active {
            self.send_read_receipt();
        }
        self.hover = self.hover_next.take();
        #[cfg(feature = "video")]
        self.guion_captura(ctx);
    }

    #[cfg(feature = "video")]
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.guion_entrada(ctx, raw_input);
    }
}

impl Drop for OfiChat {
    fn drop(&mut self) {
        self.core.shutdown();
    }
}
