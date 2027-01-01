//! Pantalla de Control de personal dentro de OPC.
//!
//! Todo pedido a la principal corre en otro hilo: la ventana nunca se traba
//! esperando la red. Cada respuesta llega como una función que actualiza la
//! pantalla (ver `pedir`).

use super::api::{Adjunto, ArchivoResp, CustodioFila, FichaResp, PanelResp, Peticion, TramiteResp};
use super::dominio::{etiqueta, Evento, Legajo, Obj, Saldo, Tramite, CAMPOS_LEGAJO, TIPOS};
use super::red::{Rol, Servicio, SesionCli, Vista, SESION_VENCIDA};
use super::reportes::{self, Tabla};
use crate::icons::{self, Icon};
use crate::theme::*;
use crate::view::{accent_button, danger_button, modal, quiet_button, section_label};
use chrono::{Datelike, Local, NaiveDate};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, Frame, Layout, Margin, RichText, Sense, Stroke, TextEdit,
    Ui,
};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;

// ---------------------------------------------------------------- Selector de programas

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Programa {
    #[default]
    Chat,
    Vacaciones,
}

/// Arriba de la barra lateral: los programas de OPC, como un lanzador.
pub fn selector(ui: &mut Ui, actual: &mut Programa, avisos_chat: usize) {
    let programas =
        [(Programa::Chat, Icon::Chat, "Chat"), (Programa::Vacaciones, Icon::Calendar, "Control de personal")];
    let w = ui.available_width();
    let alto = 6.0 + programas.len() as f32 * 34.0 + 6.0;
    let (r, _) = ui.allocate_exact_size(vec2(w, alto), Sense::hover());
    ui.painter().rect_filled(r, CornerRadius::same(12), SURFACE);
    for (n, (prog, icono, texto)) in programas.into_iter().enumerate() {
        let celda =
            egui::Rect::from_min_size(pos2(r.left() + 6.0, r.top() + 6.0 + n as f32 * 34.0), vec2(w - 12.0, 34.0));
        let resp = ui.interact(celda, ui.id().with(("programa", n)), Sense::click());
        let sel = *actual == prog;
        let p = ui.painter();
        if sel {
            p.rect_filled(celda, CornerRadius::same(8), SURFACE_HI);
        } else if resp.hovered() {
            p.rect_filled(celda, CornerRadius::same(8), FLOAT);
        }
        let color = if sel { TEXT } else { TEXT_DIM };
        icons::paint(p, pos2(celda.left() + 18.0, celda.center().y), 17.0, icono, if sel { ACCENT } else { TEXT_DIM });
        p.text(
            pos2(celda.left() + 38.0, celda.center().y),
            Align2::LEFT_CENTER,
            texto,
            if sel { font_bold(14.0) } else { font(14.0) },
            color,
        );
        if prog == Programa::Chat && !sel && avisos_chat > 0 {
            crate::view::paint_badge(
                p,
                pos2(celda.right() - 10.0, celda.center().y),
                &crate::view::count_text(avisos_chat),
                ACCENT,
            );
        }
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            *actual = prog;
        }
    }
    ui.add_space(4.0);
}

// ---------------------------------------------------------------- Formularios

#[derive(Clone, Debug, PartialEq)]
enum Tipo {
    Texto,
    Notas,
    Fecha,
    Hora,
    Numero,
    Clave,
    Opciones(Vec<(&'static str, &'static str)>),
    Archivo,
}

#[derive(Clone, Debug)]
struct Campo {
    clave: &'static str,
    etiqueta: String,
    tipo: Tipo,
    valor: String,
    ayuda: String,
}

fn c(clave: &'static str, etiqueta: &str, tipo: Tipo) -> Campo {
    let valor = match &tipo {
        Tipo::Opciones(o) => o.first().map(|(v, _)| v.to_string()).unwrap_or_default(),
        _ => String::new(),
    };
    Campo { clave, etiqueta: etiqueta.into(), tipo, valor, ayuda: String::new() }
}

impl Campo {
    fn v(mut self, valor: impl Into<String>) -> Self {
        self.valor = valor.into();
        self
    }
    fn hoy(self) -> Self {
        self.v(Local::now().format("%d/%m/%Y").to_string())
    }
    fn ayuda(mut self, t: impl Into<String>) -> Self {
        self.ayuda = t.into();
        self
    }
}

#[derive(Clone, Debug)]
enum Accion {
    CrearBase,
    Alta,
    Editar(i64),
    Acceso(i64),
    Cupo(i64),
    Novedad(i64),
    Nuevo(Option<i64>, &'static str),
    Intervenir(i64, &'static str),
    Escaneo(i64, i64),
    AdjuntarLegajo(i64),
    MiClave,
}

struct Formulario {
    titulo: String,
    subtitulo: String,
    accion: Accion,
    campos: Vec<Campo>,
    error: Option<String>,
    enviando: bool,
}

/// "10/12/2026" → "2026-12-10". Lo que no tiene esa forma se deja igual.
fn a_iso(s: &str) -> String {
    let p: Vec<&str> = s.trim().split('/').collect();
    if let [d, m, y] = p[..] {
        if let (Ok(d), Ok(m), Ok(y)) = (d.parse::<u32>(), m.parse::<u32>(), y.parse::<i32>()) {
            if let Some(f) = NaiveDate::from_ymd_opt(y, m, d) {
                return f.to_string();
            }
        }
    }
    s.trim().to_string()
}

/// "2026-12-10" → "10/12/2026".
pub fn fecha(s: &str) -> String {
    s.parse::<NaiveDate>().map(|d| d.format("%d/%m/%Y").to_string()).unwrap_or_else(|_| s.to_string())
}

fn instante(s: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(s)
        .map(|d| d.with_timezone(&Local).format("%d/%m/%Y %H:%M").to_string())
        .unwrap_or_else(|_| s.chars().take(16).collect())
}

fn campos_legajo(p: Option<&Legajo>) -> Vec<Campo> {
    let val = |k: &str| p.map(|p| p.campo(k).to_string()).unwrap_or_default();
    let mut v = Vec::new();
    for k in CAMPOS_LEGAJO {
        let tipo = match k {
            "nacimiento" | "ingreso_ap" | "ingreso_opc" => Tipo::Fecha,
            "observaciones" => Tipo::Notas,
            _ => Tipo::Texto,
        };
        let valor = if tipo == Tipo::Fecha { fecha(&val(k)) } else { val(k) };
        let opcional = matches!(k, "correo" | "telefono" | "observaciones");
        let nombre = super::dominio::nombre_campo(k);
        v.push(c(k, &if opcional { format!("{nombre} (opcional)") } else { nombre.to_string() }, tipo).v(valor));
    }
    v
}

fn campos_cuenta() -> Vec<Campo> {
    vec![
        c("usuario", "Usuario", Tipo::Texto).ayuda("Letras sin tilde, números, puntos y guiones. Ej.: maria.perez"),
        c("clave", "Contraseña inicial", Tipo::Clave).ayuda("Al menos 8 caracteres, que no sea solo números."),
    ]
}

// ---------------------------------------------------------------- Pantalla

#[derive(Clone, Debug, PartialEq)]
enum Seccion {
    Inicio,
    Personal,
    Bandeja,
    Ficha(Option<i64>),
    Tramite(i64),
    Reportes,
    Respaldo,
}

type Respuesta = Box<dyn FnOnce(&mut Pantalla) + Send>;

pub struct Pantalla {
    srv: Arc<Servicio>,
    ctx: egui::Context,
    tx: Sender<Respuesta>,
    rx: Receiver<Respuesta>,
    pendientes: usize,
    vista: Vista,
    sesion: Option<SesionCli>,
    usuario: String,
    clave: String,
    ingresando: bool,
    error: Option<String>,
    flash: Option<(String, std::time::Instant)>,
    seccion: Seccion,
    atras: Vec<Seccion>,
    panel: Option<PanelResp>,
    personal: Option<Vec<Legajo>>,
    filtro_personal: (String, u8),
    bandeja: Option<Vec<Tramite>>,
    filtro_tipo: String,
    filtro_estado: String,
    ficha: Option<FichaResp>,
    tramite: Option<TramiteResp>,
    reporte: Option<Vec<Tabla>>,
    rep_anio: i32,
    rep_mes: Option<u32>,
    rep_agente: Option<i64>,
    custodios: Option<Vec<CustodioFila>>,
    form: Option<Formulario>,
    confirmar: Option<(String, String, i64, &'static str)>,
    /// En qué PC se abrió la sesión (None: en esta).
    sesion_en: Option<u64>,
    /// Solo pruebas: ingresar solo con este usuario y clave.
    auto: Option<(String, String)>,
    /// Versión de la base con la que se cargó lo que está en pantalla.
    version: (u64, u64),
}

impl Pantalla {
    pub fn new(srv: Arc<Servicio>, ctx: egui::Context) -> Pantalla {
        let (tx, rx) = mpsc::channel();
        let hoy = Local::now();
        Pantalla {
            vista: srv.vista(),
            srv,
            ctx,
            tx,
            rx,
            pendientes: 0,
            sesion: None,
            usuario: String::new(),
            clave: String::new(),
            ingresando: false,
            error: None,
            flash: None,
            seccion: Seccion::Inicio,
            atras: Vec::new(),
            panel: None,
            personal: None,
            filtro_personal: (String::new(), 0),
            bandeja: None,
            filtro_tipo: String::new(),
            filtro_estado: String::new(),
            ficha: None,
            tramite: None,
            reporte: None,
            rep_anio: hoy.year(),
            rep_mes: Some(hoy.month()),
            rep_agente: None,
            custodios: None,
            form: None,
            confirmar: None,
            sesion_en: None,
            auto: std::env::var("CHATOPC_PERFIL")
                .ok()
                .and(std::env::var("CHATOPC_VAC_USUARIO").ok())
                .map(|u| (u, std::env::var("CHATOPC_VAC_CLAVE").unwrap_or_default())),
            version: (0, 0),
        }
    }

    fn donde(&self) -> Option<u64> {
        if self.vista.rol == Rol::Principal {
            None
        } else {
            self.vista.principal.as_ref().map(|p| p.0)
        }
    }

    fn admin(&self) -> bool {
        self.sesion.as_ref().is_some_and(|s| s.usuario.admin)
    }

    fn fallo(&mut self, e: String) {
        if e == SESION_VENCIDA {
            self.sesion = None;
            self.form = None;
        }
        if let Some(f) = self.form.as_mut() {
            f.error = Some(e);
            f.enviando = false;
        } else {
            self.error = Some(e);
        }
    }

    /// Pide algo a la principal en otro hilo; `listo` corre con la respuesta.
    fn pedir<T: DeserializeOwned + Send + 'static>(
        &mut self,
        p: Peticion,
        listo: impl FnOnce(&mut Pantalla, T) + Send + 'static,
    ) {
        let Some(token) = self.sesion.as_ref().map(|s| s.token.clone()) else { return };
        let (srv, tx, ctx) = (self.srv.clone(), self.tx.clone(), self.ctx.clone());
        self.pendientes += 1;
        std::thread::spawn(move || {
            let r = srv.pedir::<T>(&token, p);
            let _ = tx.send(Box::new(move |s: &mut Pantalla| match r {
                Ok(v) => listo(s, v),
                Err(e) => s.fallo(e),
            }));
            ctx.request_repaint();
        });
    }

    fn avisar(&mut self, t: impl Into<String>) {
        self.flash = Some((t.into(), std::time::Instant::now()));
    }

    fn ir(&mut self, s: Seccion) {
        if self.seccion != s {
            self.atras.push(self.seccion.clone());
            if self.atras.len() > 30 {
                self.atras.remove(0);
            }
        }
        self.seccion = s;
        self.error = None;
        self.cargar();
    }

    fn volver(&mut self) {
        if let Some(s) = self.atras.pop() {
            self.seccion = s;
            self.cargar();
        }
    }

    fn cargar(&mut self) {
        match self.seccion.clone() {
            Seccion::Inicio => self.pedir(Peticion::Panel, |s, v: PanelResp| s.panel = Some(v)),
            Seccion::Personal => self.pedir(Peticion::Personal, |s, v: Vec<Legajo>| s.personal = Some(v)),
            Seccion::Bandeja => self.pedir(Peticion::Bandeja, |s, v: Vec<Tramite>| s.bandeja = Some(v)),
            Seccion::Ficha(a) => {
                if self.ficha.as_ref().map(|f| Some(f.legajo.id)) != Some(a) {
                    self.ficha = None;
                }
                self.pedir(Peticion::Ficha { agente: a }, |s, v: FichaResp| s.ficha = Some(v))
            }
            Seccion::Tramite(id) => {
                if self.tramite.as_ref().map(|t| t.tramite.id) != Some(id) {
                    self.tramite = None;
                }
                self.pedir(Peticion::Tramite { id }, |s, v: TramiteResp| s.tramite = Some(v))
            }
            Seccion::Reportes => {
                if self.personal.is_none() {
                    self.pedir(Peticion::Personal, |s, v: Vec<Legajo>| s.personal = Some(v));
                }
            }
            Seccion::Respaldo => self.pedir(Peticion::Custodios, |s, v: Vec<CustodioFila>| s.custodios = Some(v)),
        }
    }

    fn ingresar(&mut self) {
        if self.ingresando || self.usuario.trim().is_empty() || self.clave.is_empty() {
            return;
        }
        self.ingresando = true;
        self.error = None;
        let (srv, tx, ctx) = (self.srv.clone(), self.tx.clone(), self.ctx.clone());
        let (u, k) = (self.usuario.trim().to_string(), std::mem::take(&mut self.clave));
        std::thread::spawn(move || {
            let r = srv.ingresar(&u, &k);
            let _ = tx.send(Box::new(move |s: &mut Pantalla| {
                s.ingresando = false;
                match r {
                    Ok(ses) => {
                        s.sesion = Some(ses);
                        s.sesion_en = s.donde();
                        s.atras.clear();
                        s.seccion = Seccion::Inicio;
                        s.cargar();
                    }
                    Err(e) => s.error = Some(e),
                }
            }));
            ctx.request_repaint();
        });
    }

    fn salir(&mut self) {
        if let Some(s) = self.sesion.take() {
            let srv = self.srv.clone();
            std::thread::spawn(move || srv.salir(&s.token));
        }
        self.panel = None;
        self.personal = None;
        self.bandeja = None;
        self.ficha = None;
        self.tramite = None;
        self.reporte = None;
        self.custodios = None;
        self.form = None;
    }

    /// Dibuja Vacaciones en toda la ventana (menos la barra de programas).
    pub fn ui(&mut self, ctx: &egui::Context, programa: &mut Programa, avisos_chat: usize) {
        while let Ok(f) = self.rx.try_recv() {
            self.pendientes = self.pendientes.saturating_sub(1);
            f(self);
        }
        self.vista = self.srv.vista();
        // Alguien cambió algo (en esta PC o en otra): se recarga lo que está a la vista,
        // salvo que haya un formulario abierto o un pedido en curso.
        if self.sesion.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_secs(2));
            if self.vista.version != self.version
                && self.form.is_none()
                && self.confirmar.is_none()
                && self.pendientes == 0
            {
                let antes = std::mem::replace(&mut self.version, self.vista.version);
                if antes != (0, 0) && self.seccion != Seccion::Reportes {
                    self.cargar();
                }
            }
        }
        // La base pasó a otra PC: la sesión quedó en la anterior.
        if self.sesion.is_some()
            && (self.vista.rol == Rol::Principal || self.vista.principal.is_some())
            && self.donde() != self.sesion_en
        {
            self.salir();
            self.error = Some("La base de Control de personal pasó a otra PC. Volvé a ingresar.".into());
        }
        if self.sesion.is_none() && (self.vista.rol == Rol::Principal || self.vista.principal.is_some()) {
            if let Some((u, k)) = self.auto.take() {
                self.usuario = u;
                self.clave = k;
                self.ingresar();
            }
        }
        egui::SidePanel::left("vac_nav")
            .resizable(false)
            .exact_width(272.0)
            .frame(Frame::new().fill(SIDEBAR).inner_margin(Margin::same(14)))
            .show(ctx, |ui| {
                egui::TopBottomPanel::top("vac_programas")
                    .frame(Frame::new())
                    .show_separator_line(false)
                    .show_inside(ui, |ui| selector(ui, programa, avisos_chat));
                self.navegacion(ui);
            });
        egui::CentralPanel::default().frame(Frame::new().fill(BG).inner_margin(Margin::symmetric(30, 0))).show(
            ctx,
            |ui| {
                if let Some(a) = self.vista.aviso.clone() {
                    ui.add_space(14.0);
                    if banda(ui, &a, AMBER, true) {
                        self.srv.cerrar_aviso();
                    }
                }
                if self.sesion.is_none() {
                    self.pantalla_ingreso(ui);
                } else {
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        ui.add_space(22.0);
                        ui.set_max_width(ui.available_width().min(1040.0));
                        if let Some(e) = self.error.clone() {
                            if banda(ui, &e, DANGER, true) {
                                self.error = None;
                            }
                            ui.add_space(10.0);
                        }
                        match self.seccion.clone() {
                            Seccion::Inicio => self.ver_inicio(ui),
                            Seccion::Personal => self.ver_personal(ui),
                            Seccion::Bandeja => self.ver_bandeja(ui),
                            Seccion::Ficha(_) => self.ver_ficha(ui),
                            Seccion::Tramite(_) => self.ver_tramite(ui),
                            Seccion::Reportes => self.ver_reportes(ui),
                            Seccion::Respaldo => self.ver_respaldo(ui),
                        }
                        ui.add_space(40.0);
                    });
                }
            },
        );
        self.dibujar_form(ctx);
        self.dibujar_confirmar(ctx);
        if let Some((t, at)) = self.flash.clone() {
            if at.elapsed().as_secs_f32() > 3.5 {
                self.flash = None;
            } else {
                egui::Area::new(egui::Id::new("vac_flash")).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -28.0)).show(
                    ctx,
                    |ui| {
                        Frame::new()
                            .fill(FLOAT)
                            .stroke(Stroke::new(1.0_f32, BORDER))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(16, 10))
                            .show(ui, |ui| ui.label(RichText::new(t).font(font(14.0)).color(TEXT)));
                    },
                );
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
        }
        if self.pendientes > 0 || self.ingresando {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        } else if self.sesion.is_none() {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
    }

    // ------------------------------------------------------------ Navegación

    fn navegacion(&mut self, ui: &mut Ui) {
        egui::TopBottomPanel::bottom("vac_yo")
            .frame(Frame::new().inner_margin(Margin { top: 10, ..Default::default() }))
            .show_separator_line(false)
            .show_inside(ui, |ui| self.tarjeta_red(ui));
        egui::CentralPanel::default().frame(Frame::new()).show_inside(ui, |ui| {
            ui.add_space(14.0);
            let Some(s) = self.sesion.clone() else {
                section_label(ui, "CONTROL DE PERSONAL");
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Licencias, artículo 125, salidas particulares y tardanzas del personal.")
                        .font(font(13.0))
                        .color(TEXT_WEAK),
                );
                return;
            };
            section_label(ui, if s.usuario.admin { "ADMINISTRACIÓN" } else { "MI ESPACIO" });
            ui.add_space(4.0);
            let mut items: Vec<(Icon, &str, Seccion)> = vec![(Icon::Sparkle, "Inicio", Seccion::Inicio)];
            if s.usuario.admin {
                items.push((Icon::Users, "Personal", Seccion::Personal));
                items.push((Icon::Folder, "Solicitudes", Seccion::Bandeja));
                items.push((Icon::Poll, "Reportes", Seccion::Reportes));
                items.push((Icon::Lock, "Respaldo y red", Seccion::Respaldo));
            } else {
                items.push((Icon::Folder, "Mis solicitudes", Seccion::Bandeja));
                items.push((Icon::Users, "Mi legajo", Seccion::Ficha(None)));
            }
            for (icono, texto, sec) in items {
                let sel = std::mem::discriminant(&self.seccion) == std::mem::discriminant(&sec)
                    && (sec != Seccion::Ficha(None) || self.seccion == sec);
                if nav_item(ui, icono, texto, sel).clicked() {
                    self.atras.clear();
                    self.ir(sec);
                }
            }
            ui.add_space(14.0);
            if accent_button(ui, "+  Nueva solicitud", true).clicked() {
                self.elegir_tipo(None);
            }
        });
    }

    fn tarjeta_red(&mut self, ui: &mut Ui) {
        if let Some(s) = self.sesion.clone() {
            ui.horizontal(|ui| {
                avatar(ui, &s.usuario.username);
                ui.vertical(|ui| {
                    ui.label(RichText::new(&s.usuario.username).font(font_bold(14.0)).color(TEXT));
                    ui.label(
                        RichText::new(if s.usuario.admin { "Administración" } else { "Agente" })
                            .font(font(12.5))
                            .color(TEXT_WEAK),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if crate::view::icon_button(ui, "✕", "Salir de Control de personal", false).clicked() {
                        self.salir();
                    }
                    if crate::view::icon_button(ui, "🔒", "Cambiar mi contraseña", false).clicked() {
                        self.form = Some(Formulario {
                            titulo: "Cambiar mi contraseña".into(),
                            subtitulo: String::new(),
                            accion: Accion::MiClave,
                            campos: vec![
                                c("actual", "Contraseña actual", Tipo::Clave),
                                c("nueva", "Contraseña nueva", Tipo::Clave),
                                c("repetir", "Repetí la contraseña nueva", Tipo::Clave),
                            ],
                            error: None,
                            enviando: false,
                        });
                    }
                });
            });
            ui.add_space(10.0);
        }
        let v = &self.vista;
        let (color, titulo, detalle) = match (v.rol, &v.principal) {
            (Rol::Principal, _) => {
                (ONLINE, "Esta PC tiene la base".to_string(), format!("Principal · cambio {}", v.cambio))
            }
            (_, Some((_, n))) => (
                ONLINE,
                format!("Conectado a {n}"),
                if v.rol == Rol::Respaldo { "Esta PC guarda una copia".into() } else { "PC principal".into() },
            ),
            (Rol::Respaldo, None) if v.retomando => {
                (TEXT_WEAK, "Abriendo la base…".into(), "Esta PC era la principal".into())
            }
            (Rol::Respaldo, None) => {
                (AMBER, "Principal sin conexión".into(), "Esta PC tiene copia y puede tomar el relevo".into())
            }
            (Rol::Ninguno, None) => (TEXT_WEAK, "Buscando la base…".into(), "En la red de la oficina".into()),
        };
        Frame::new().fill(SURFACE).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(12)).show(
            ui,
            |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(10.0, 18.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 4.5, color);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(titulo).font(font_bold(13.0)).color(TEXT));
                        ui.label(RichText::new(detalle).font(font(12.0)).color(TEXT_WEAK));
                    });
                });
            },
        );
    }

    // ------------------------------------------------------------ Ingreso

    fn pantalla_ingreso(&mut self, ui: &mut Ui) {
        let v = self.vista.clone();
        ui.add_space((ui.available_height() * 0.16).max(30.0));
        ui.vertical_centered(|ui| {
            ui.set_max_width(400.0);
            let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(16), ACCENT.gamma_multiply(0.16));
            icons::paint(ui.painter(), r.center(), 30.0, Icon::Calendar, ACCENT);
            ui.add_space(14.0);
            ui.label(RichText::new("Control de personal").font(font_bold(26.0)).color(TEXT));
            ui.label(
                RichText::new("Licencias y novedades del personal de la oficina").font(font(14.0)).color(TEXT_DIM),
            );
            ui.add_space(24.0);
            let hay_base = v.rol == Rol::Principal || v.principal.is_some();
            tarjeta(ui, |ui| {
                if hay_base {
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        etiqueta_campo(ui, "Usuario");
                        let u = ui.add(
                            TextEdit::singleline(&mut self.usuario)
                                .desired_width(f32::INFINITY)
                                .margin(Margin::symmetric(10, 8))
                                .hint_text("ej.: maria.perez"),
                        );
                        if self.usuario.is_empty() && !u.has_focus() && ui.memory(|m| m.focused().is_none()) {
                            u.request_focus();
                        }
                        ui.add_space(10.0);
                        etiqueta_campo(ui, "Contraseña");
                        let k = ui.add(
                            TextEdit::singleline(&mut self.clave)
                                .password(true)
                                .desired_width(f32::INFINITY)
                                .margin(Margin::symmetric(10, 8)),
                        );
                        let enter = (k.lost_focus() || u.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if let Some(e) = &self.error {
                            ui.add_space(10.0);
                            ui.label(RichText::new(e).font(font(13.0)).color(DANGER));
                        }
                        ui.add_space(14.0);
                        let listo = !self.usuario.trim().is_empty() && !self.clave.is_empty() && !self.ingresando;
                        let b = ui.add_sized(
                            [ui.available_width(), 38.0],
                            egui::Button::new(
                                RichText::new(if self.ingresando { "Ingresando…" } else { "Ingresar" })
                                    .font(font_bold(14.0))
                                    .color(if listo { ON_ACCENT } else { TEXT_WEAK }),
                            )
                            .fill(if listo { ACCENT } else { SURFACE_HI })
                            .corner_radius(CornerRadius::same(10)),
                        );
                        if (b.clicked() || enter) && listo {
                            self.ingresar();
                        }
                        ui.add_space(8.0);
                        let donde = match &v.principal {
                            Some((_, n)) => format!("La base está en la PC de {n}."),
                            None => "La base está en esta PC.".into(),
                        };
                        ui.label(RichText::new(donde).font(font(12.5)).color(TEXT_WEAK));
                    });
                } else if v.nadie {
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.label(RichText::new("Todavía no hay una base en la red").font(font_bold(15.0)).color(TEXT));
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(
                                "Si es la primera vez, creala en esta PC con tu cuenta de administración. \
                                 Si alguna PC de la oficina ya la tiene, esperá a que se encienda.",
                            )
                            .font(font(13.0))
                            .color(TEXT_DIM),
                        );
                        if let Some(e) = &self.error {
                            ui.add_space(8.0);
                            ui.label(RichText::new(e).font(font(13.0)).color(DANGER));
                        }
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            if accent_button(ui, "Crear la base en esta PC", true).clicked() {
                                let mut campos = campos_cuenta();
                                campos.extend(campos_legajo(None));
                                self.form = Some(Formulario {
                                    titulo: "Crear la base de Control de personal".into(),
                                    subtitulo: "Tu cuenta de administración y tu legajo".into(),
                                    accion: Accion::CrearBase,
                                    campos,
                                    error: None,
                                    enviando: false,
                                });
                            }
                            if quiet_button(ui, "Importar una base…")
                                .on_hover_text("Un archivo .sqlite3 del sistema anterior")
                                .clicked()
                            {
                                if let Some(f) = rfd::FileDialog::new()
                                    .set_title("Elegí la base de Control de personal")
                                    .add_filter("Base de datos", &["sqlite3", "sqlite", "db"])
                                    .pick_file()
                                {
                                    match self.srv.importar(&f) {
                                        Ok(()) => {
                                            self.avisar("Base importada. Ya podés ingresar con las cuentas que tenía.")
                                        }
                                        Err(e) => self.error = Some(e),
                                    }
                                }
                            }
                        });
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        let t = if v.retomando {
                            "Abriendo la base de esta PC…"
                        } else {
                            "Buscando la base de Control de personal en la red…"
                        };
                        ui.label(RichText::new(t).font(font(14.0)).color(TEXT_DIM));
                    });
                }
            });
        });
    }

    // ------------------------------------------------------------ Inicio

    fn ver_inicio(&mut self, ui: &mut Ui) {
        let Some(p) = self.panel.clone() else { return cargando(ui) };
        if self.admin() {
            titulo(ui, "Panel de administración", &Local::now().format("%d/%m/%Y").to_string());
            ui.add_space(14.0);
            indicadores(ui, &p.indicadores);
            ui.add_space(22.0);
            subtitulo(ui, "Para atender");
            if p.tramites.is_empty() {
                vacio(ui, "No hay solicitudes pendientes. ¡Todo al día!");
            }
            self.lista_tramites(ui, &p.tramites, true);
            ui.add_space(22.0);
            subtitulo(ui, "Últimos movimientos");
            lista_eventos(ui, &p.eventos, true);
        } else {
            let Some(l) = &p.legajo else { return };
            titulo(ui, &format!("Hola, {}", l.nombre), "Tu panel personal");
            ui.add_space(14.0);
            if let Some(s) = &p.saldos {
                let lic: Vec<&Tramite> =
                    p.tramites.iter().filter(|t| matches!(t.tipo.as_str(), "vacaciones" | "art125" | "otra")).collect();
                let pend = lic.iter().filter(|t| t.formal == "pendiente" && t.interno != "rechazado").count();
                let conc = lic.iter().filter(|t| t.formal == "concedida").count();
                let mes = format!("{}-{:02}", s.ejercicio, s.mes);
                let salidas = p.tramites.iter().filter(|t| t.tipo == "salida" && t.inicio.starts_with(&mes)).count();
                let disp = s.salida.restante.unwrap_or(0);
                indicadores(
                    ui,
                    &[
                        (
                            "Licencias".into(),
                            lic.len().to_string(),
                            format!(
                                "{pend} {} · {conc} {}",
                                if pend == 1 { "pendiente" } else { "pendientes" },
                                if conc == 1 { "autorizada" } else { "autorizadas" }
                            ),
                        ),
                        (
                            "Salidas del mes".into(),
                            format!("{} h {:02} min", disp / 60, disp % 60),
                            if salidas == 1 {
                                "1 salida registrada".into()
                            } else {
                                format!("{salidas} salidas registradas")
                            },
                        ),
                        (
                            "Artículo 125".into(),
                            num(s.art125.restante),
                            format!("{} utilizadas este año", s.art125.usado),
                        ),
                        (
                            "Vacaciones".into(),
                            s.vacaciones.restante.map(|n| n.to_string()).unwrap_or_else(|| "Sin cargar".into()),
                            format!("Días disponibles · {}", s.ejercicio),
                        ),
                    ],
                );
            }
            ui.add_space(22.0);
            subtitulo(ui, "Mis solicitudes");
            if p.tramites.is_empty() {
                vacio(ui, "Todavía no presentaste solicitudes. Usá «Nueva solicitud».");
            }
            let ultimas: Vec<Tramite> = p.tramites.iter().take(8).cloned().collect();
            self.lista_tramites(ui, &ultimas, false);
            ui.add_space(22.0);
            subtitulo(ui, "Últimos movimientos");
            lista_eventos(ui, &p.eventos, false);
        }
    }

    fn lista_tramites(&mut self, ui: &mut Ui, lista: &[Tramite], persona: bool) {
        for t in lista {
            let resp = fila(ui, |ui| {
                ui.label(RichText::new(format!("Nº {:04}", t.id)).font(font_mono(12.5)).color(TEXT_WEAK));
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new(etiqueta(&t.tipo)).font(font_bold(14.0)).color(TEXT));
                    let mut sub = rango(t);
                    if persona {
                        sub = format!("{} · {sub}", t.persona);
                    }
                    ui.label(RichText::new(sub).font(font(12.5)).color(TEXT_DIM));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    estados(ui, t);
                });
            });
            if resp.clicked() {
                self.ir(Seccion::Tramite(t.id));
            }
        }
    }

    // ------------------------------------------------------------ Personal

    fn ver_personal(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            titulo(ui, "Personal", "Legajos de la oficina");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if accent_button(ui, "+  Alta de agente", true).clicked() {
                    let mut campos = campos_cuenta();
                    campos.push(c(
                        "perfil",
                        "Perfil",
                        Tipo::Opciones(vec![("agente", "Agente"), ("admin", "Administración")]),
                    ));
                    campos.extend(campos_legajo(None));
                    self.form = Some(Formulario {
                        titulo: "Alta de usuario y legajo".into(),
                        subtitulo: String::new(),
                        accion: Accion::Alta,
                        campos,
                        error: None,
                        enviando: false,
                    });
                }
            });
        });
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.filtro_personal.0)
                    .hint_text("Buscar por apellido, nombre, DNI o área")
                    .desired_width(320.0)
                    .margin(Margin::symmetric(10, 7)),
            );
            ui.add_space(8.0);
            for (n, t) in ["Activos", "Inactivos", "Todos"].iter().enumerate() {
                if chip(ui, t, self.filtro_personal.1 == n as u8).clicked() {
                    self.filtro_personal.1 = n as u8;
                }
            }
        });
        ui.add_space(12.0);
        let Some(lista) = self.personal.clone() else { return cargando(ui) };
        let q = self.filtro_personal.0.to_lowercase();
        let visibles: Vec<&Legajo> = lista
            .iter()
            .filter(|p| match self.filtro_personal.1 {
                0 => p.activo,
                1 => !p.activo,
                _ => true,
            })
            .filter(|p| {
                q.is_empty()
                    || [&p.apellido, &p.nombre, &p.dni, &p.area, &p.username]
                        .iter()
                        .any(|v| v.to_lowercase().contains(&q))
            })
            .collect();
        if visibles.is_empty() {
            vacio(ui, "No hay legajos con ese filtro.");
        }
        for p in visibles {
            let resp = fila(ui, |ui| {
                avatar(ui, &p.nombre_completo());
                ui.vertical(|ui| {
                    ui.label(RichText::new(p.nombre_completo()).font(font_bold(14.0)).color(if p.activo {
                        TEXT
                    } else {
                        TEXT_WEAK
                    }));
                    ui.label(
                        RichText::new(format!("{} · {} · DNI {}", p.cargo, p.area, p.dni))
                            .font(font(12.5))
                            .color(TEXT_DIM),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !p.activo {
                        pastilla(ui, "Inactivo", TEXT_WEAK);
                    }
                    if p.admin {
                        pastilla(ui, "Administración", ACCENT);
                    }
                    ui.label(RichText::new(&p.username).font(font_mono(12.0)).color(TEXT_WEAK));
                });
            });
            if resp.clicked() {
                self.ir(Seccion::Ficha(Some(p.id)));
            }
        }
    }

    // ------------------------------------------------------------ Legajo

    fn ver_ficha(&mut self, ui: &mut Ui) {
        let Some(f) = self.ficha.clone() else { return cargando(ui) };
        let p = &f.legajo;
        let admin = self.admin();
        if admin && !self.atras.is_empty() && boton_volver(ui) {
            return self.volver();
        }
        ui.horizontal(|ui| {
            avatar(ui, &p.nombre_completo());
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(p.nombre_completo()).font(font_bold(24.0)).color(TEXT));
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{} · {}", p.cargo, p.area)).font(font(14.0)).color(TEXT_DIM));
                    if !f.cuenta.activo {
                        pastilla(ui, "Cuenta inactiva", DANGER);
                    }
                    if f.cuenta.admin {
                        pastilla(ui, "Administración", ACCENT);
                    }
                });
            });
        });
        ui.add_space(14.0);
        if admin {
            ui.horizontal_wrapped(|ui| {
                if quiet_button(ui, "Editar legajo").clicked() {
                    self.form = Some(Formulario {
                        titulo: "Editar legajo".into(),
                        subtitulo: p.nombre_completo(),
                        accion: Accion::Editar(p.id),
                        campos: campos_legajo(Some(p)),
                        error: None,
                        enviando: false,
                    });
                }
                if quiet_button(ui, "Acceso y contraseña").clicked() {
                    self.form = Some(Formulario {
                        titulo: "Gestionar acceso".into(),
                        subtitulo: format!("{} · {}", p.nombre_completo(), f.cuenta.username),
                        accion: Accion::Acceso(p.id),
                        campos: vec![
                            c(
                                "perfil",
                                "Perfil",
                                Tipo::Opciones(vec![("agente", "Agente"), ("admin", "Administración")]),
                            )
                            .v(if f.cuenta.admin { "admin" } else { "agente" }),
                            c("clave", "Nueva contraseña (opcional)", Tipo::Clave)
                                .ayuda("Dejala vacía para no cambiarla."),
                        ],
                        error: None,
                        enviando: false,
                    });
                }
                if quiet_button(ui, "Asignar cupo").clicked() {
                    self.form = Some(Formulario {
                        titulo: "Asignar cupo".into(),
                        subtitulo: p.nombre_completo(),
                        accion: Accion::Cupo(p.id),
                        campos: vec![
                            c(
                                "tipo",
                                "Cupo",
                                Tipo::Opciones(vec![
                                    ("vacaciones", "Vacaciones · días"),
                                    ("art125", "Artículo 125 · unidades"),
                                ]),
                            ),
                            c("ejercicio", "Año", Tipo::Numero).v(Local::now().year().to_string()),
                            c("cantidad", "Asignación total", Tipo::Numero),
                            c("motivo", "Fundamento de la carga", Tipo::Notas),
                        ],
                        error: None,
                        enviando: false,
                    });
                }
                if quiet_button(ui, "Registrar novedad").clicked() {
                    self.form = Some(Formulario {
                        titulo: "Registrar novedad".into(),
                        subtitulo: p.nombre_completo(),
                        accion: Accion::Novedad(p.id),
                        campos: vec![c("motivo", "Detalle", Tipo::Notas)],
                        error: None,
                        enviando: false,
                    });
                }
                if quiet_button(ui, "Adjuntar documento").clicked() {
                    self.form = Some(Formulario {
                        titulo: "Adjuntar al legajo".into(),
                        subtitulo: p.nombre_completo(),
                        accion: Accion::AdjuntarLegajo(p.id),
                        campos: vec![c("archivo", "Documento · PDF, JPEG o PNG (hasta 5 MiB)", Tipo::Archivo)],
                        error: None,
                        enviando: false,
                    });
                }
                if quiet_button(ui, "Nueva solicitud").clicked() {
                    self.elegir_tipo(Some(p.id));
                }
                if f.cuenta.activo {
                    if danger_button(ui, "Dar de baja").clicked() {
                        self.confirmar = Some((
                            "Dar de baja la cuenta".into(),
                            format!(
                                "{} no va a poder ingresar. El legajo y su historial se conservan.",
                                p.nombre_completo()
                            ),
                            p.id,
                            "baja",
                        ));
                    }
                } else if quiet_button(ui, "Reactivar cuenta").clicked() {
                    self.pedir(Peticion::EstadoCuenta { agente: p.id, accion: "reactivar".into() }, |s, m: String| {
                        s.avisar(m);
                        s.cargar();
                    });
                }
                if f.cuenta.ultimo_ingreso.is_none() && danger_button(ui, "Eliminar").clicked() {
                    self.confirmar = Some((
                        "Eliminar la cuenta".into(),
                        "Solo se puede si nunca ingresó y no tiene actividad. No se puede deshacer.".into(),
                        p.id,
                        "eliminar",
                    ));
                }
            });
            ui.add_space(16.0);
        }
        saldos(ui, &f.saldos);
        ui.add_space(18.0);
        ui.columns(2, |cols| {
            tarjeta(&mut cols[0], |ui| {
                subtitulo(ui, "Datos del legajo");
                egui::Grid::new("legajo").num_columns(2).spacing(vec2(16.0, 8.0)).show(ui, |ui| {
                    for k in CAMPOS_LEGAJO.iter().skip(2) {
                        let v = p.campo(k);
                        let v = if k.starts_with("ingreso") || *k == "nacimiento" { fecha(v) } else { v.to_string() };
                        ui.label(RichText::new(super::dominio::nombre_campo(k)).font(font(13.0)).color(TEXT_WEAK));
                        ui.add(
                            egui::Label::new(
                                RichText::new(if v.is_empty() { "—".into() } else { v }).font(font(13.5)).color(TEXT),
                            )
                            .wrap(),
                        );
                        ui.end_row();
                    }
                    ui.label(RichText::new("Usuario").font(font(13.0)).color(TEXT_WEAK));
                    ui.label(RichText::new(&f.cuenta.username).font(font_mono(13.0)).color(TEXT));
                    ui.end_row();
                });
            });
            tarjeta(&mut cols[1], |ui| {
                subtitulo(ui, "Cupos asignados");
                if f.cupos.is_empty() {
                    ui.label(
                        RichText::new("Sin cupos cargados. El artículo 125 vale 6 por año si no se carga otro.")
                            .font(font(13.0))
                            .color(TEXT_WEAK),
                    );
                }
                for cu in &f.cupos {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{} {}", etiqueta(&cu.tipo), cu.ejercicio))
                                .font(font(13.5))
                                .color(TEXT),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(cu.cantidad.to_string()).font(font_bold(14.0)).color(TEXT));
                        });
                    });
                }
                ui.add_space(14.0);
                subtitulo(ui, "Documentos");
                if f.archivos.is_empty() {
                    ui.label(RichText::new("Sin documentos adjuntos.").font(font(13.0)).color(TEXT_WEAK));
                }
                for a in &f.archivos {
                    if archivo(ui, a) {
                        self.descargar(a.id, &a.nombre);
                    }
                }
            });
        });
        ui.add_space(18.0);
        subtitulo(ui, "Solicitudes");
        if f.tramites.is_empty() {
            vacio(ui, "Sin solicitudes.");
        }
        self.lista_tramites(ui, &f.tramites, false);
        ui.add_space(18.0);
        subtitulo(ui, "Historial");
        lista_eventos(ui, &f.eventos, false);
    }

    fn descargar(&mut self, id: i64, nombre: &str) {
        let Some(destino) = rfd::FileDialog::new().set_title("Guardar el documento").set_file_name(nombre).save_file()
        else {
            return;
        };
        self.pedir(Peticion::Archivo { id }, move |s, a: ArchivoResp| {
            match (Adjunto { nombre: a.nombre, datos: a.datos })
                .bytes()
                .map_err(|e| e.0)
                .and_then(|b| std::fs::write(&destino, b).map_err(|e| e.to_string()))
            {
                Ok(()) => {
                    s.avisar("Documento guardado.");
                    crate::platform::open_file(&destino);
                }
                Err(e) => s.error = Some(e),
            }
        });
    }

    // ------------------------------------------------------------ Solicitudes

    fn ver_bandeja(&mut self, ui: &mut Ui) {
        titulo(
            ui,
            if self.admin() { "Solicitudes" } else { "Mis solicitudes" },
            "Todas, de la más nueva a la más vieja",
        );
        ui.add_space(14.0);
        ui.horizontal_wrapped(|ui| {
            if chip(ui, "Todos los tipos", self.filtro_tipo.is_empty()).clicked() {
                self.filtro_tipo.clear();
            }
            for (k, v) in TIPOS {
                if chip(ui, v, self.filtro_tipo == k).clicked() {
                    self.filtro_tipo = k.into();
                }
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            for (k, v) in
                [("", "Todas"), ("pendiente", "Pendientes"), ("aprobado", "Aprobadas"), ("rechazado", "Rechazadas")]
            {
                if chip(ui, v, self.filtro_estado == k).clicked() {
                    self.filtro_estado = k.into();
                }
            }
        });
        ui.add_space(12.0);
        let Some(lista) = self.bandeja.clone() else { return cargando(ui) };
        let v: Vec<Tramite> = lista
            .into_iter()
            .filter(|t| self.filtro_tipo.is_empty() || t.tipo == self.filtro_tipo)
            .filter(|t| self.filtro_estado.is_empty() || t.interno == self.filtro_estado)
            .collect();
        if v.is_empty() {
            vacio(ui, "No hay solicitudes con ese filtro.");
        }
        let admin = self.admin();
        self.lista_tramites(ui, &v, admin);
    }

    fn elegir_tipo(&mut self, agente: Option<i64>) {
        // Primero se elige el tipo: el formulario cambia según cuál.
        self.form = Some(Formulario {
            titulo: "Nueva solicitud".into(),
            subtitulo: "¿Qué querés presentar?".into(),
            accion: Accion::Nuevo(agente, ""),
            campos: vec![c("tipo", "Tipo de solicitud", Tipo::Opciones(TIPOS.to_vec()))],
            error: None,
            enviando: false,
        });
    }

    fn form_nuevo(agente: Option<i64>, tipo: &'static str) -> Formulario {
        let hoy = Local::now();
        let mut v = Vec::new();
        if matches!(tipo, "vacaciones" | "art125") {
            v.push(c("fecha_peticion", "Fecha de la solicitud", Tipo::Fecha).hoy());
        }
        v.push(c("inicio", if matches!(tipo, "salida" | "tardanza") { "Fecha" } else { "Desde" }, Tipo::Fecha).hoy());
        if matches!(tipo, "vacaciones" | "art125" | "otra") {
            v.push(c("fin", "Hasta", Tipo::Fecha).hoy());
            v.push(c("dias", "Días solicitados", Tipo::Numero));
        }
        if tipo == "vacaciones" {
            v.push(c("ejercicio", "Año de actividad que origina el derecho", Tipo::Numero).v(hoy.year().to_string()));
            v.push(c(
                "periodo",
                "Período",
                Tipo::Opciones(vec![
                    ("Adelanto", "Adelanto"),
                    ("1° período", "1° período"),
                    ("2° período", "2° período"),
                    ("3° período", "3° período"),
                ]),
            ));
        }
        if tipo == "art125" {
            v.push(c(
                "modalidad",
                "Petición",
                Tipo::Opciones(vec![("concedida", "Concesión"), ("justificada", "Justificación")]),
            ));
        }
        if tipo == "tardanza" {
            v.push(c("retraso", "Minutos de retraso", Tipo::Numero));
            v.push(c("destinatario", "Señor · destinatario de la notificación", Tipo::Texto));
        }
        let motivo = match tipo {
            "art125" => "Causas declaradas bajo juramento",
            "otra" => "Tipo de licencia y motivo",
            "vacaciones" => "Motivo o concepto (opcional)",
            _ => "Motivo o concepto",
        };
        v.push(c("motivo", motivo, Tipo::Notas));
        v.push(c("respaldo", "Respaldo opcional · PDF, JPEG o PNG (hasta 5 MiB)", Tipo::Archivo));
        Formulario {
            titulo: etiqueta(tipo).into(),
            subtitulo: "Nueva solicitud".into(),
            accion: Accion::Nuevo(agente, tipo),
            campos: v,
            error: None,
            enviando: false,
        }
    }

    fn ver_tramite(&mut self, ui: &mut Ui) {
        let Some(r) = self.tramite.clone() else { return cargando(ui) };
        let t = &r.tramite;
        if !self.atras.is_empty() && boton_volver(ui) {
            return self.volver();
        }
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(format!("Solicitud Nº {:04}", t.id)).font(font_mono(13.0)).color(TEXT_WEAK));
                ui.label(RichText::new(etiqueta(&t.tipo)).font(font_bold(24.0)).color(TEXT));
                ui.label(
                    RichText::new(format!("{} · {}", r.legajo.nombre_completo(), rango(t)))
                        .font(font(14.0))
                        .color(TEXT_DIM),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| estados(ui, t));
        });
        ui.add_space(14.0);
        let admin = self.admin();
        // Acciones según el estado, como en el circuito en papel.
        let mut acciones: Vec<(&'static str, &'static str)> = Vec::new();
        if admin {
            if t.interno == "pendiente" {
                acciones.push(("aprobar", "Aprobar internamente"));
                acciones.push(("rechazar", "Rechazar"));
            }
            if t.interno == "aprobado" {
                if r.falta_declaracion {
                    acciones.push(("declaracion", "Transcribir declaración"));
                }
                if t.tipo == "salida" && t.control != "validado" {
                    acciones.push(("validar", "Validar salida y regreso"));
                }
                let lic = matches!(t.tipo.as_str(), "vacaciones" | "art125");
                if lic {
                    for (k, n) in [
                        ("opinion", "Informe del jefe directo"),
                        ("control", "Control de licencias"),
                        ("notificacion", "Notificación"),
                    ] {
                        if !t.impresion.contains_key(k) && (k != "notificacion" || t.formal != "pendiente") {
                            acciones.push((k, n));
                        }
                    }
                }
                if t.formal == "pendiente" {
                    acciones.push(("resolver", "Resolución formal"));
                }
                if r.falta_disposicion {
                    acciones.push(("disposicion", "Completar disposición"));
                }
                if t.firma.is_empty() {
                    acciones.push(("firma", "Registrar firma en papel"));
                } else {
                    acciones.push(("escaneo", "Adjuntar escaneo firmado"));
                }
                acciones.push(("intervencion", "Otra intervención"));
            }
        }
        if !acciones.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for (n, (k, texto)) in acciones.iter().enumerate() {
                    let b = if n == 0 { accent_button(ui, texto, true) } else { quiet_button(ui, texto) };
                    if b.clicked() {
                        self.form = Some(form_intervenir(&r, k));
                    }
                }
            });
            ui.add_space(14.0);
        }
        if t.interno == "aprobado" && t.tipo != "otra" {
            tarjeta(ui, |ui| {
                ui.horizontal(|ui| {
                    icons::paint(ui.painter(), ui.cursor().min + vec2(10.0, 11.0), 20.0, Icon::Printer, ACCENT);
                    ui.add_space(26.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Formulario oficial").font(font_bold(14.0)).color(TEXT));
                        let det = if r.pendientes.is_empty() {
                            "Completo: listo para la impresión definitiva.".to_string()
                        } else {
                            format!("Falta: {}.", r.pendientes.join(", "))
                        };
                        ui.label(RichText::new(det).font(font(12.5)).color(TEXT_DIM));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if accent_button(ui, "Imprimir definitiva", r.pendientes.is_empty()).clicked() {
                            self.imprimir(&r, true);
                        }
                        if quiet_button(ui, "Vista previa").clicked() {
                            self.imprimir(&r, false);
                        }
                    });
                });
            });
            ui.add_space(14.0);
        }
        ui.columns(2, |cols| {
            tarjeta(&mut cols[0], |ui| {
                subtitulo(ui, "Datos de la solicitud");
                egui::Grid::new("tramite").num_columns(2).spacing(vec2(16.0, 8.0)).show(ui, |ui| {
                    let mut par = |k: &str, v: String| {
                        if !v.is_empty() {
                            ui.label(RichText::new(k).font(font(13.0)).color(TEXT_WEAK));
                            ui.add(egui::Label::new(RichText::new(v).font(font(13.5)).color(TEXT)).wrap());
                            ui.end_row();
                        }
                    };
                    let d = |k: &str| match t.detalle.get(k) {
                        Some(Value::String(s)) => s.clone(),
                        Some(Value::Number(n)) => n.to_string(),
                        _ => String::new(),
                    };
                    par("Fechas", rango(t));
                    par("Días", d("dias"));
                    par("Período", d("periodo"));
                    par(
                        "Petición",
                        match d("modalidad").as_str() {
                            "concedida" => "Concesión".into(),
                            "justificada" => "Justificación".into(),
                            o => o.into(),
                        },
                    );
                    par(
                        "Retraso",
                        if d("retraso").is_empty() { String::new() } else { format!("{} minutos", d("retraso")) },
                    );
                    par("Destinatario", d("destinatario"));
                    par("Fecha de solicitud", fecha(&d("fecha_peticion")));
                    par("Año imputado", t.ejercicio.to_string());
                    par("Motivo", t.motivo.clone());
                    par(
                        "Consumo",
                        if t.consumo > 0 {
                            format!("{}{}", t.consumo, if t.tipo == "salida" { " minutos" } else { "" })
                        } else {
                            String::new()
                        },
                    );
                    let res = |k: &str| t.resolucion.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
                    par("Resolución", res("referencia"));
                    par("Autoridad", res("autoridad"));
                    par(
                        "Firma en papel",
                        if t.firma.is_empty() {
                            String::new()
                        } else {
                            format!("{} · {}", fecha(&t.firma), t.constancia)
                        },
                    );
                    if let Some(Value::String(sal)) = t.efectivo.get("salida") {
                        let reg = t.efectivo.get("regreso").and_then(Value::as_str).unwrap_or_default();
                        par("Salida efectiva", format!("{sal} a {reg}"));
                    }
                });
            });
            tarjeta(&mut cols[1], |ui| {
                subtitulo(ui, "Documentos");
                if r.archivos.is_empty() {
                    ui.label(RichText::new("Sin documentos.").font(font(13.0)).color(TEXT_WEAK));
                }
                for a in &r.archivos {
                    if archivo(ui, a) {
                        self.descargar(a.id, &a.nombre);
                    }
                }
            });
        });
        ui.add_space(18.0);
        subtitulo(ui, "Historial de la solicitud");
        lista_eventos(ui, &r.eventos, false);
    }

    fn imprimir(&mut self, r: &TramiteResp, definitiva: bool) {
        match super::impresos::pdf(r, definitiva) {
            Ok(bytes) => {
                let dir = std::env::temp_dir().join("OPC-Control de personal");
                let _ = std::fs::create_dir_all(&dir);
                let nombre = format!(
                    "{} {:04} {}{}.pdf",
                    etiqueta(&r.tramite.tipo),
                    r.tramite.id,
                    r.legajo.apellido,
                    if definitiva { "" } else { " (borrador)" }
                );
                let ruta = dir.join(crate::net::safe_file_name(&nombre));
                match std::fs::write(&ruta, bytes) {
                    Ok(()) => crate::platform::open_file(&ruta),
                    Err(e) => self.error = Some(format!("No se pudo guardar el PDF: {e}")),
                }
            }
            Err(e) => self.error = Some(e),
        }
    }

    // ------------------------------------------------------------ Reportes

    fn ver_reportes(&mut self, ui: &mut Ui) {
        titulo(ui, "Reportes", "Trámites, saldos y auditoría por año, mes y agente");
        ui.add_space(14.0);
        tarjeta(ui, |ui| {
            ui.horizontal(|ui| {
                etiqueta_campo(ui, "Año");
                ui.add(egui::DragValue::new(&mut self.rep_anio).range(1900..=2200));
                ui.add_space(12.0);
                etiqueta_campo(ui, "Mes");
                egui::ComboBox::from_id_salt("rep_mes")
                    .selected_text(self.rep_mes.map(|m| format!("{m:02}")).unwrap_or_else(|| "Todo el año".into()))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.rep_mes, None, "Todo el año");
                        for m in 1..=12 {
                            ui.selectable_value(&mut self.rep_mes, Some(m), format!("{m:02}"));
                        }
                    });
                ui.add_space(12.0);
                etiqueta_campo(ui, "Agente");
                let personas = self.personal.clone().unwrap_or_default();
                let actual = self
                    .rep_agente
                    .and_then(|id| personas.iter().find(|p| p.id == id))
                    .map(|p| p.nombre_completo())
                    .unwrap_or_else(|| "Todos".into());
                egui::ComboBox::from_id_salt("rep_agente").selected_text(actual).width(220.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.rep_agente, None, "Todos");
                    for p in &personas {
                        ui.selectable_value(&mut self.rep_agente, Some(p.id), p.nombre_completo());
                    }
                });
                ui.add_space(12.0);
                if accent_button(ui, "Ver reporte", true).clicked() {
                    let (e, m, a) = (self.rep_anio, self.rep_mes, self.rep_agente);
                    self.pedir(Peticion::Reporte { ejercicio: e, mes: m, agente: a }, |s, v: Vec<Tabla>| {
                        s.reporte = Some(v)
                    });
                }
                if let Some(t) = self.reporte.clone() {
                    if quiet_button(ui, "Exportar a Excel").clicked() {
                        let nombre = format!(
                            "reporte-opc-{}{}.xlsx",
                            self.rep_anio,
                            self.rep_mes.map(|m| format!("-{m:02}")).unwrap_or_default()
                        );
                        if let Some(dest) =
                            rfd::FileDialog::new().set_title("Guardar el reporte").set_file_name(&nombre).save_file()
                        {
                            match reportes::libro_excel(&t)
                                .and_then(|b| std::fs::write(&dest, b).map_err(|e| e.to_string()))
                            {
                                Ok(()) => {
                                    self.avisar("Reporte exportado.");
                                    crate::platform::open_file(&dest);
                                }
                                Err(e) => self.error = Some(e),
                            }
                        }
                    }
                    if quiet_button(ui, "Exportar a PDF").clicked() {
                        let periodo = match self.rep_mes {
                            Some(m) => format!("{m:02}/{}", self.rep_anio),
                            None => format!("Año {}", self.rep_anio),
                        };
                        let nombre = format!(
                            "reporte-opc-{}{}.pdf",
                            self.rep_anio,
                            self.rep_mes.map(|m| format!("-{m:02}")).unwrap_or_default()
                        );
                        if let Some(dest) =
                            rfd::FileDialog::new().set_title("Guardar el reporte").set_file_name(&nombre).save_file()
                        {
                            let sub =
                                format!("{periodo} · generado el {}", chrono::Local::now().format("%d/%m/%Y %H:%M"));
                            let b = super::impresos::reporte_pdf("Reporte de Control de personal", &sub, &t);
                            match std::fs::write(&dest, b) {
                                Ok(()) => {
                                    self.avisar("Reporte exportado.");
                                    crate::platform::open_file(&dest);
                                }
                                Err(e) => self.error = Some(e.to_string()),
                            }
                        }
                    }
                }
            });
        });
        let Some(tablas) = self.reporte.clone() else { return };
        for (n, t) in tablas.iter().enumerate() {
            ui.add_space(18.0);
            subtitulo(ui, &format!("{} · {}", t.titulo, t.filas.len()));
            if t.filas.is_empty() {
                vacio(ui, "Sin datos en el período.");
                continue;
            }
            tarjeta(ui, |ui| {
                egui::ScrollArea::horizontal().id_salt(("rep", n)).show(ui, |ui| {
                    egui::Grid::new(("tabla", n)).striped(true).spacing(vec2(18.0, 6.0)).show(ui, |ui| {
                        for h in &t.cabecera {
                            ui.label(RichText::new(h).font(font_bold(12.5)).color(TEXT_DIM));
                        }
                        ui.end_row();
                        for f in &t.filas {
                            for celda in f {
                                ui.label(RichText::new(celda.mostrar()).font(font(13.0)).color(TEXT));
                            }
                            ui.end_row();
                        }
                    });
                });
            });
        }
        ui.add_space(8.0);
        ui.label(
            RichText::new("¹ Consumo: días u unidades concedidas; en salidas, minutos validados.")
                .font(font(12.0))
                .color(TEXT_WEAK),
        );
    }

    // ------------------------------------------------------------ Respaldo

    fn ver_respaldo(&mut self, ui: &mut Ui) {
        titulo(ui, "Respaldo y red", "Dónde está la base y qué PCs guardan una copia");
        ui.add_space(14.0);
        let v = self.vista.clone();
        tarjeta(ui, |ui| {
            subtitulo(ui, "Cómo funciona");
            ui.label(
                RichText::new(
                    "Una PC es la principal: tiene la base y atiende a todas. Las PCs de respaldo guardan una copia \
                     que se actualiza con cada cambio. Si la principal no aparece durante 3 minutos, el respaldo con la \
                     copia más nueva toma el relevo solo. Cuando la principal vuelve, se pone al día y no pisa nada.",
                )
                .font(font(13.5))
                .color(TEXT_DIM),
            );
            ui.add_space(10.0);
            let rol = match v.rol {
                Rol::Principal => "Esta PC es la principal.",
                Rol::Respaldo => "Esta PC es de respaldo.",
                Rol::Ninguno => "Esta PC no guarda la base.",
            };
            ui.label(
                RichText::new(format!("{rol}  Época {} · cambio {}.", v.epoca, v.cambio))
                    .font(font_bold(13.5))
                    .color(TEXT),
            );
        });
        ui.add_space(18.0);
        subtitulo(ui, "PCs autorizadas a guardar la base");
        let Some(lista) = self.custodios.clone() else { return cargando(ui) };
        let en_linea: Vec<u64> = self.srv_peers().into_iter().map(|(id, _, _)| id).collect();
        let me = self.srv_me();
        for f in &lista {
            let id: u64 = f.pc.parse().unwrap_or(0);
            let conectada = id == me || en_linea.contains(&id);
            fila(ui, |ui| {
                let (r, _) = ui.allocate_exact_size(vec2(10.0, 18.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.5, if conectada { ONLINE } else { TEXT_WEAK });
                ui.vertical(|ui| {
                    ui.label(RichText::new(&f.nombre).font(font_bold(14.0)).color(TEXT));
                    let quien = if f.agregado_por == "sistema" {
                        "Tuvo la base como principal".to_string()
                    } else {
                        format!("Agregada por {}", f.agregado_por)
                    };
                    ui.label(RichText::new(quien).font(font(12.5)).color(TEXT_DIM));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if f.agregado_por != "sistema" && quiet_button(ui, "Quitar").clicked() {
                        let pc = f.pc.clone();
                        self.pedir(Peticion::QuitarCustodio { pc }, |s, _: bool| {
                            s.avisar("La PC ya no guarda copia.");
                            s.cargar();
                        });
                    }
                    if id == me {
                        pastilla(ui, "Esta PC", ACCENT);
                    }
                });
            });
        }
        ui.add_space(18.0);
        subtitulo(ui, "Agregar una PC de respaldo");
        ui.label(
            RichText::new("Elegí 1 o 2 PCs que estén encendidas casi siempre. Guardan datos personales del personal: que sean de confianza.")
                .font(font(13.0))
                .color(TEXT_WEAK),
        );
        ui.add_space(6.0);
        let ya: Vec<String> = lista.iter().map(|f| f.pc.clone()).collect();
        let candidatos: Vec<(u64, String, [u8; 32])> =
            self.srv_peers().into_iter().filter(|(id, _, _)| !ya.contains(&id.to_string())).collect();
        if candidatos.is_empty() {
            vacio(ui, "No hay otras PCs con OPC conectadas en este momento.");
        }
        for (id, nombre, pk) in candidatos {
            fila(ui, |ui| {
                avatar(ui, &nombre);
                ui.label(RichText::new(&nombre).font(font_bold(14.0)).color(TEXT));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if quiet_button(ui, "Agregar como respaldo").clicked() {
                        let p = Peticion::AgregarCustodio {
                            pc: id.to_string(),
                            nombre: nombre.clone(),
                            pk: crate::crypto::to_hex(&pk),
                        };
                        self.pedir(p, |s, _: bool| {
                            s.avisar("Listo: en unos segundos esa PC se baja la copia.");
                            s.cargar();
                        });
                    }
                });
            });
        }
    }

    fn srv_peers(&self) -> Vec<(u64, String, [u8; 32])> {
        self.srv.compañeros()
    }

    fn srv_me(&self) -> u64 {
        self.srv.yo()
    }

    // ------------------------------------------------------------ Formularios (modal)

    fn dibujar_confirmar(&mut self, ctx: &egui::Context) {
        let Some((tit, texto, agente, accion)) = self.confirmar.clone() else { return };
        let mut cerrar = false;
        modal(ctx, egui::Id::new("vac_confirmar")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(RichText::new(tit).font(font_bold(18.0)).color(TEXT));
            ui.add_space(8.0);
            ui.label(RichText::new(texto).font(font(14.0)).color(TEXT_DIM));
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                if danger_button(ui, "Confirmar").clicked() {
                    cerrar = true;
                    self.pedir(Peticion::EstadoCuenta { agente, accion: accion.into() }, move |s, m: String| {
                        s.avisar(m);
                        if accion == "eliminar" {
                            s.atras.clear();
                            s.seccion = Seccion::Personal;
                        }
                        s.cargar();
                    });
                }
                if quiet_button(ui, "Cancelar").clicked() {
                    cerrar = true;
                }
            });
        });
        if cerrar {
            self.confirmar = None;
        }
    }

    fn dibujar_form(&mut self, ctx: &egui::Context) {
        let Some(f) = self.form.as_mut() else { return };
        let mut enviar = false;
        let mut cerrar = false;
        let alto = ctx.screen_rect().height() - 160.0;
        let r = modal(ctx, egui::Id::new("vac_form")).show(ctx, |ui| {
            ui.set_width(520.0);
            ui.label(RichText::new(&f.titulo).font(font_bold(19.0)).color(TEXT));
            if !f.subtitulo.is_empty() {
                ui.label(RichText::new(&f.subtitulo).font(font(13.5)).color(TEXT_DIM));
            }
            ui.add_space(14.0);
            egui::ScrollArea::vertical().max_height(alto.max(200.0)).show(ui, |ui| {
                for campo in f.campos.iter_mut() {
                    etiqueta_campo(ui, &campo.etiqueta);
                    let ancho = ui.available_width();
                    match &campo.tipo {
                        Tipo::Opciones(op) => {
                            let sel = op.iter().find(|(k, _)| *k == campo.valor).map(|(_, v)| *v).unwrap_or("");
                            egui::ComboBox::from_id_salt(campo.clave).selected_text(sel).width(ancho - 8.0).show_ui(
                                ui,
                                |ui| {
                                    for (k, v) in op {
                                        ui.selectable_value(&mut campo.valor, k.to_string(), *v);
                                    }
                                },
                            );
                        }
                        Tipo::Notas => {
                            ui.add(
                                TextEdit::multiline(&mut campo.valor)
                                    .desired_rows(3)
                                    .desired_width(ancho)
                                    .margin(Margin::symmetric(10, 8)),
                            );
                        }
                        Tipo::Archivo => {
                            ui.horizontal(|ui| {
                                if quiet_button(ui, "Elegir archivo…").clicked() {
                                    if let Some(p) = rfd::FileDialog::new()
                                        .add_filter("Documento", &["pdf", "jpg", "jpeg", "png"])
                                        .pick_file()
                                    {
                                        campo.valor = p.display().to_string();
                                    }
                                }
                                let nombre = std::path::Path::new(&campo.valor)
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string());
                                ui.label(
                                    RichText::new(nombre.unwrap_or_else(|| "Ninguno".into()))
                                        .font(font(13.0))
                                        .color(TEXT_DIM),
                                );
                                if !campo.valor.is_empty() && ui.small_button("✕").clicked() {
                                    campo.valor.clear();
                                }
                            });
                        }
                        t => {
                            let hint = match t {
                                Tipo::Fecha => "dd/mm/aaaa",
                                Tipo::Hora => "hh:mm",
                                _ => "",
                            };
                            ui.add(
                                TextEdit::singleline(&mut campo.valor)
                                    .password(*t == Tipo::Clave)
                                    .hint_text(hint)
                                    .desired_width(if matches!(t, Tipo::Fecha | Tipo::Hora | Tipo::Numero) {
                                        180.0
                                    } else {
                                        ancho
                                    })
                                    .margin(Margin::symmetric(10, 7)),
                            );
                        }
                    }
                    if !campo.ayuda.is_empty() {
                        ui.label(RichText::new(&campo.ayuda).font(font(12.0)).color(TEXT_WEAK));
                    }
                    ui.add_space(10.0);
                }
            });
            if let Some(e) = &f.error {
                ui.label(RichText::new(e).font(font(13.5)).color(DANGER));
                ui.add_space(8.0);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let texto = match f.accion {
                    Accion::Nuevo(_, "") => "Continuar",
                    _ if f.enviando => "Guardando…",
                    _ => "Guardar",
                };
                if accent_button(ui, texto, !f.enviando).clicked() {
                    enviar = true;
                }
                if quiet_button(ui, "Cancelar").clicked() {
                    cerrar = true;
                }
            });
        });
        if r.should_close() && !f.enviando {
            cerrar = true;
        }
        if cerrar {
            self.form = None;
        } else if enviar {
            self.enviar_form();
        }
    }

    fn enviar_form(&mut self) {
        let Some(f) = self.form.as_mut() else { return };
        let mut datos = Obj::new();
        for campo in &f.campos {
            let v = match campo.tipo {
                Tipo::Fecha => a_iso(&campo.valor),
                Tipo::Clave => campo.valor.clone(),
                _ => campo.valor.trim().to_string(),
            };
            datos.insert(campo.clave.into(), json!(v));
        }
        let x = |k: &str| datos.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let adjunto = |k: &str| -> Result<Option<Adjunto>, String> {
            let ruta = x(k);
            if ruta.is_empty() {
                return Ok(None);
            }
            let p = std::path::Path::new(&ruta);
            let meta = std::fs::metadata(p).map_err(|e| e.to_string())?;
            if meta.len() > super::dominio::MAX_ARCHIVO as u64 {
                return Err("El archivo debe pesar entre 1 byte y 5 MiB.".into());
            }
            let bytes = std::fs::read(p).map_err(|e| e.to_string())?;
            Ok(Some(Adjunto::de_bytes(
                &p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                &bytes,
            )))
        };
        let accion = f.accion.clone();
        let hecho = |msg: &'static str| {
            move |s: &mut Pantalla, _: Value| {
                s.form = None;
                s.avisar(msg);
                s.cargar();
            }
        };
        let p = match accion {
            Accion::Nuevo(agente, "") => {
                let tipo = TIPOS.iter().map(|(k, _)| *k).find(|k| *k == x("tipo")).unwrap_or("salida");
                *f = Self::form_nuevo(agente, tipo);
                return;
            }
            Accion::CrearBase => {
                f.enviando = true;
                let (srv, tx, ctx) = (self.srv.clone(), self.tx.clone(), self.ctx.clone());
                let (u, k) = (x("usuario"), x("clave"));
                std::thread::spawn(move || {
                    let r = srv.crear_base(&u, &k, &datos);
                    let _ = tx.send(Box::new(move |s: &mut Pantalla| match r {
                        Ok(()) => {
                            s.form = None;
                            s.usuario = u;
                            s.avisar("Base creada en esta PC. Ingresá con tu cuenta.");
                        }
                        Err(e) => s.fallo(e),
                    }));
                    ctx.request_repaint();
                });
                return;
            }
            Accion::MiClave => {
                if x("nueva") != x("repetir") {
                    f.error = Some("Las dos contraseñas nuevas no coinciden.".into());
                    return;
                }
                Peticion::MiClave { actual: x("actual"), nueva: x("nueva") }
            }
            Accion::Alta => {
                Peticion::Alta { usuario: x("usuario"), clave: x("clave"), admin: x("perfil") == "admin", datos }
            }
            Accion::Editar(agente) => Peticion::GuardarLegajo { agente, datos },
            Accion::Acceso(agente) => Peticion::Acceso { agente, admin: x("perfil") == "admin", clave: x("clave") },
            Accion::Cupo(agente) => {
                let (Ok(ej), Ok(cant)) = (x("ejercicio").parse::<i32>(), x("cantidad").parse::<i64>()) else {
                    f.error = Some("Revisá el año y la cantidad.".into());
                    return;
                };
                Peticion::Cupo { agente, tipo: x("tipo"), ejercicio: ej, cantidad: cant, motivo: x("motivo") }
            }
            Accion::Novedad(agente) => Peticion::Novedad { agente, detalle: x("motivo") },
            Accion::Nuevo(agente, tipo) => {
                let respaldo = match adjunto("respaldo") {
                    Ok(a) => a,
                    Err(e) => {
                        f.error = Some(e);
                        return;
                    }
                };
                let ejercicio = x("ejercicio").parse::<i64>().ok();
                let fin = x("fin");
                Peticion::Nuevo {
                    agente,
                    tipo: tipo.into(),
                    inicio: x("inicio"),
                    fin,
                    ejercicio,
                    motivo: x("motivo"),
                    detalle: datos.clone(),
                    respaldo,
                }
            }
            Accion::Intervenir(id, accion) => Peticion::Intervenir { id, accion: accion.into(), datos },
            Accion::Escaneo(agente, id) => match adjunto("archivo") {
                Ok(Some(a)) => Peticion::Adjuntar { agente, tramite: Some(id), adjunto: a },
                Ok(None) => {
                    f.error = Some("Elegí el archivo.".into());
                    return;
                }
                Err(e) => {
                    f.error = Some(e);
                    return;
                }
            },
            Accion::AdjuntarLegajo(agente) => match adjunto("archivo") {
                Ok(Some(a)) => Peticion::Adjuntar { agente, tramite: None, adjunto: a },
                Ok(None) => {
                    f.error = Some("Elegí el archivo.".into());
                    return;
                }
                Err(e) => {
                    f.error = Some(e);
                    return;
                }
            },
        };
        f.enviando = true;
        f.error = None;
        match &f.accion {
            Accion::Nuevo(..) => self.pedir(p, |s, id: i64| {
                s.form = None;
                s.avisar("Solicitud presentada.");
                s.ir(Seccion::Tramite(id));
            }),
            Accion::Alta => self.pedir(p, |s, id: i64| {
                s.form = None;
                s.avisar("Alta registrada.");
                s.personal = None;
                s.ir(Seccion::Ficha(Some(id)));
            }),
            Accion::Intervenir(..) => self.pedir(p, |s, aviso: String| {
                s.form = None;
                s.avisar(if aviso.is_empty() {
                    "Intervención registrada en el historial.".to_string()
                } else {
                    aviso
                });
                s.cargar();
            }),
            Accion::MiClave => self.pedir(p, hecho("Contraseña cambiada.")),
            _ => self.pedir(p, hecho("Cambios registrados.")),
        }
    }
}

fn form_intervenir(r: &TramiteResp, accion: &'static str) -> Formulario {
    let t = &r.tramite;
    let lic = matches!(t.tipo.as_str(), "vacaciones" | "art125");
    let (titulo, campos): (&str, Vec<Campo>) = match accion {
        "aprobar" => {
            let mut v = vec![c("lugar", "Lugar de emisión", Tipo::Texto).v("Rawson")];
            if t.tipo == "art125" {
                v.push(c("unidades", "Unidades de prueba a imputar (definición administrativa)", Tipo::Numero));
                v.push(c("ejercicio_art", "Año de imputación administrativa", Tipo::Numero).v(t.ejercicio.to_string()));
            }
            if t.tipo == "vacaciones" {
                v.push(c("antiguedad", "Actividad computada al 31/12 (según RR. HH., opcional)", Tipo::Texto));
            }
            v.push(c("nota", "Observaciones de preparación (opcional)", Tipo::Notas));
            ("Aprobar internamente", v)
        }
        "rechazar" => ("Rechazar internamente", vec![c("motivo", "Detalle", Tipo::Notas)]),
        "firma" => (
            "Registrar documento físico firmado",
            vec![
                c("fecha", "Fecha de la firma en papel", Tipo::Fecha).hoy(),
                c("referencia", "Referencia y firmante del documento", Tipo::Texto),
            ],
        ),
        "resolver" => {
            let mut v = vec![
                c("decision", "Resolución", Tipo::Opciones(vec![("concedida", "Concedida"), ("denegada", "Denegada")])),
                c("autoridad", "Autoridad competente", Tipo::Texto),
            ];
            if !lic {
                v.push(c("referencia", "Disposición o referencia documental", Tipo::Texto));
            }
            v.push(c("fecha", "Fecha de la resolución", Tipo::Fecha).hoy());
            if lic {
                v.push(c("numero_disposicion", "Número de disposición", Tipo::Numero));
                v.push(c("anio_disposicion", "Año de disposición", Tipo::Numero).v(Local::now().year().to_string()));
            }
            ("Registrar resolución formal", v)
        }
        "disposicion" => (
            "Completar disposición",
            vec![
                c("numero_disposicion", "Número de disposición", Tipo::Numero),
                c("anio_disposicion", "Año de disposición", Tipo::Numero).v(Local::now().year().to_string()),
            ],
        ),
        "validar" => {
            let e = |k: &str| t.efectivo.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
            (
                "Validar tiempo efectivamente utilizado",
                vec![
                    c("salida", "Hora efectiva de salida", Tipo::Hora).v(e("salida")),
                    c("regreso", "Hora efectiva de regreso", Tipo::Hora).v(e("regreso")),
                    c("ficho", "¿Fichó?", Tipo::Opciones(vec![("Sí", "Sí"), ("No", "No")])),
                    c("responsable", "Responsable del control de ingreso y egreso", Tipo::Texto).v(e("responsable")),
                ],
            )
        }
        "intervencion" => (
            "Registrar intervención",
            vec![
                c(
                    "clase",
                    "Intervención",
                    Tipo::Opciones(
                        [
                            "Opinión del jefe directo",
                            "Control de licencias",
                            "Informe del responsable",
                            "Notificación",
                            "Archivo",
                            "Otra intervención",
                        ]
                        .iter()
                        .map(|x| (*x, *x))
                        .collect(),
                    ),
                ),
                c("fecha", "Fecha", Tipo::Fecha).hoy(),
                c("responsable", "Persona o autoridad interviniente", Tipo::Texto),
                c("detalle", "Informe o referencia", Tipo::Notas),
            ],
        ),
        "opinion" => (
            "Informe del jefe directo",
            vec![
                c("favorable", "¿Debe concederse la licencia?", Tipo::Opciones(vec![("Sí", "Sí"), ("No", "No")])),
                c("causas", "Causas de la opinión", Tipo::Notas),
                c("fecha", "Fecha del informe del jefe directo", Tipo::Fecha).hoy(),
            ],
        ),
        "control" => {
            let mut v = vec![
                c("fecha", "Fecha del informe de control", Tipo::Fecha).hoy(),
                c("observaciones", "Observaciones del control (opcional)", Tipo::Notas),
            ];
            if t.tipo == "vacaciones" {
                let mut a = c("anios", "Actividad computada al 31/12 · años", Tipo::Numero);
                if let Some(Value::String(x)) = t.impresion.get("antiguedad") {
                    if !x.is_empty() {
                        a = a.ayuda(format!("Constancia de preparación: {x}"));
                    }
                }
                v.push(a);
                v.push(c("meses", "Meses de actividad adicionales", Tipo::Numero).v("0"));
                v.push(c("dias", "Días de actividad adicionales", Tipo::Numero).v("0"));
            } else {
                let i = |k: &str| t.impresion.get(k).map(|v| v.to_string()).unwrap_or_default();
                v.push(c("utilizados", "Días utilizados certificados", Tipo::Numero).ayuda(format!(
                    "Control interno al preparar el formulario: {} unidades utilizadas de {} en {}.",
                    i("usado"),
                    i("cupo"),
                    t.ejercicio
                )));
                v.push(c("mes", "Días restantes en el mes certificados", Tipo::Numero));
                v.push(c("anual", "Días restantes en el año calendario certificados", Tipo::Numero));
            }
            ("Control de licencias", v)
        }
        "notificacion" => (
            "Notificación efectiva",
            vec![
                c("fecha", "Fecha de notificación efectiva", Tipo::Fecha).hoy(),
                c("observaciones", "Observaciones (opcional)", Tipo::Notas),
            ],
        ),
        "declaracion" => {
            let mut v = Vec::new();
            if t.tipo == "tardanza" {
                v.push(c("destinatario", "Destinatario indicado por el agente", Tipo::Texto));
            } else {
                let m = t.detalle.get("modalidad").and_then(Value::as_str).unwrap_or_default();
                if !matches!(m, "concedida" | "justificada") {
                    v.push(c(
                        "modalidad",
                        "Petición del agente",
                        Tipo::Opciones(vec![("concedida", "Concesión"), ("justificada", "Justificación")]),
                    ));
                }
                if t.motivo.trim().is_empty() {
                    v.push(c("motivo", "Causas declaradas por el agente", Tipo::Notas));
                }
            }
            ("Transcribir declaración del agente", v)
        }
        _ => (
            "Incorporar escaneo firmado",
            vec![c("archivo", "Documento · PDF, JPEG o PNG (hasta 5 MiB)", Tipo::Archivo)],
        ),
    };
    Formulario {
        titulo: titulo.into(),
        subtitulo: format!("Solicitud {:04} · {} · {}", t.id, etiqueta(&t.tipo), r.legajo.nombre_completo()),
        accion: if accion == "escaneo" { Accion::Escaneo(t.agente, t.id) } else { Accion::Intervenir(t.id, accion) },
        campos,
        error: None,
        enviando: false,
    }
}

// ---------------------------------------------------------------- Piezas visuales

fn titulo(ui: &mut Ui, t: &str, sub: &str) {
    ui.vertical(|ui| {
        ui.label(RichText::new(t).font(font_bold(24.0)).color(TEXT));
        if !sub.is_empty() {
            ui.label(RichText::new(sub).font(font(14.0)).color(TEXT_DIM));
        }
    });
}

fn subtitulo(ui: &mut Ui, t: &str) {
    ui.label(RichText::new(t).font(font_bold(15.0)).color(TEXT));
    ui.add_space(6.0);
}

fn etiqueta_campo(ui: &mut Ui, t: &str) {
    ui.label(RichText::new(t).font(font(13.0)).color(TEXT_DIM));
}

fn cargando(ui: &mut Ui) {
    ui.add_space(20.0);
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(RichText::new("Cargando…").font(font(14.0)).color(TEXT_DIM));
    });
}

fn vacio(ui: &mut Ui, t: &str) {
    ui.label(RichText::new(t).font(font(13.5)).color(TEXT_WEAK));
    ui.add_space(6.0);
}

fn num(n: Option<i64>) -> String {
    n.map(|n| n.to_string()).unwrap_or_else(|| "—".into())
}

fn rango(t: &Tramite) -> String {
    if t.inicio == t.fin {
        fecha(&t.inicio)
    } else {
        format!("{} al {}", fecha(&t.inicio), fecha(&t.fin))
    }
}

fn tarjeta<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Fila clicable de una lista. La fila se registra antes que su contenido:
/// así un botón adentro de la fila recibe su propio clic.
fn fila(ui: &mut Ui, add: impl FnOnce(&mut Ui)) -> egui::Response {
    let resp = ui
        .scope_builder(egui::UiBuilder::new().sense(Sense::click()), |ui| {
            let hover = ui.response().hovered();
            Frame::new()
                .fill(SURFACE)
                .stroke(Stroke::new(1.0_f32, if hover { LINE_CONTROL } else { BORDER }))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(16, 11))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.set_min_height(36.0);
                        add(ui)
                    });
                });
        })
        .response;
    ui.add_space(6.0);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn pastilla(ui: &mut Ui, t: &str, color: Color32) {
    Frame::new()
        .fill(color.gamma_multiply(0.14))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::symmetric(9, 3))
        .show(ui, |ui| ui.label(RichText::new(t).font(font_bold(12.0)).color(color)));
}

fn color_estado(e: &str) -> Color32 {
    match e {
        "aprobado" | "concedida" | "validado" => ONLINE,
        "rechazado" | "denegada" => DANGER,
        "revision" => AMBER,
        _ => TEXT_DIM,
    }
}

/// Las etapas de un trámite (se dibujan de derecha a izquierda).
fn estados(ui: &mut Ui, t: &Tramite) {
    if t.tipo == "salida" && t.interno == "aprobado" {
        let n = match t.control.as_str() {
            "validado" => "Salida validada",
            "revision" => "Exceso en revisión",
            _ => "Control pendiente",
        };
        pastilla(ui, n, color_estado(&t.control));
    }
    if t.interno == "aprobado" {
        let n = match t.formal.as_str() {
            "concedida" => "Concedida",
            "denegada" => "Denegada",
            _ => "Resolución pendiente",
        };
        pastilla(ui, n, color_estado(&t.formal));
    }
    let n = match t.interno.as_str() {
        "aprobado" => "Aprobada",
        "rechazado" => "Rechazada",
        _ => "Pendiente",
    };
    pastilla(ui, n, if t.interno == "pendiente" { AMBER } else { color_estado(&t.interno) });
}

fn indicadores(ui: &mut Ui, v: &[(String, String, String)]) {
    ui.columns(v.len().max(1), |cols| {
        for (col, (t, valor, det)) in cols.iter_mut().zip(v) {
            tarjeta(col, |ui| {
                ui.label(RichText::new(t).font(font(13.0)).color(TEXT_DIM));
                ui.label(RichText::new(valor).font(font_bold(26.0)).color(TEXT));
                ui.label(RichText::new(det).font(font(12.5)).color(TEXT_WEAK));
            });
        }
    });
}

fn barra_saldo(ui: &mut Ui, t: &str, s: &Saldo, unidad: &str) {
    tarjeta(ui, |ui| {
        ui.label(RichText::new(t).font(font(13.0)).color(TEXT_DIM));
        let texto = match s.restante {
            Some(r) if unidad == "min" => format!("{} h {:02} min", r / 60, r % 60),
            Some(r) => format!("{r} {unidad}"),
            None => "Sin cupo cargado".into(),
        };
        ui.label(RichText::new(texto).font(font_bold(22.0)).color(TEXT));
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
        ui.painter().rect_filled(r, CornerRadius::same(3), SURFACE_HI);
        if let Some(c) = s.cupo.filter(|c| *c > 0) {
            let f = (s.usado as f32 / c as f32).clamp(0.0, 1.0);
            let mut u = r;
            u.set_width(r.width() * f);
            ui.painter().rect_filled(u, CornerRadius::same(3), if f > 0.85 { AMBER } else { ACCENT });
        }
        ui.add_space(4.0);
        let det = match s.cupo {
            Some(c) if unidad == "min" => format!("Usó {} de {} min este mes", s.usado, c),
            Some(c) => format!("Usó {} de {}", s.usado, c),
            None => format!("Usó {}", s.usado),
        };
        ui.label(RichText::new(det).font(font(12.5)).color(TEXT_WEAK));
    });
}

fn saldos(ui: &mut Ui, s: &super::api::Saldos) {
    ui.columns(3, |cols| {
        barra_saldo(&mut cols[0], &format!("Vacaciones {}", s.ejercicio), &s.vacaciones, "días");
        barra_saldo(&mut cols[1], &format!("Artículo 125 · {}", s.ejercicio), &s.art125, "disponibles");
        barra_saldo(&mut cols[2], "Salidas particulares del mes", &s.salida, "min");
    });
}

fn lista_eventos(ui: &mut Ui, v: &[Evento], persona: bool) {
    if v.is_empty() {
        return vacio(ui, "Sin movimientos.");
    }
    tarjeta(ui, |ui| {
        for (n, e) in v.iter().enumerate() {
            if n > 0 {
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new(instante(&e.instante)).font(font_mono(12.0)).color(TEXT_WEAK));
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    let mut t = e.accion.clone();
                    if persona {
                        t = format!("{t} · {}", e.persona);
                    }
                    ui.label(RichText::new(t).font(font_bold(13.5)).color(TEXT));
                    let det = if e.detalle.is_empty() {
                        format!("por {}", e.autor)
                    } else {
                        format!("{} · por {}", e.detalle, e.autor)
                    };
                    ui.add(egui::Label::new(RichText::new(det).font(font(12.5)).color(TEXT_DIM)).wrap());
                });
            });
        }
    });
}

fn archivo(ui: &mut Ui, a: &super::dominio::Archivo) -> bool {
    let mut clic = false;
    ui.horizontal(|ui| {
        let clase = match a.clase.as_str() {
            "firmado" => "Firmado",
            "respaldo" => "Respaldo",
            _ => "Legajo",
        };
        pastilla(ui, clase, TEXT_DIM);
        ui.label(RichText::new(&a.nombre).font(font(13.5)).color(TEXT));
        ui.label(RichText::new(crate::view::format_size(a.bytes as u64)).font(font(12.0)).color(TEXT_WEAK));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            clic = ui.link(RichText::new("Descargar").font(font(13.0)).color(ACCENT)).clicked();
        });
    });
    clic
}

fn avatar(ui: &mut Ui, nombre: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 18.0, avatar_color(nombre));
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        crate::view::initials(nombre),
        font_bold(13.0),
        Color32::WHITE,
    );
}

fn chip(ui: &mut Ui, t: &str, sel: bool) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(t).font(font(13.0)).color(if sel { ON_ACCENT } else { TEXT_DIM }))
            .fill(if sel { ACCENT } else { SURFACE })
            .stroke(if sel { Stroke::NONE } else { Stroke::new(1.0_f32, BORDER) })
            .corner_radius(CornerRadius::same(15))
            .min_size(vec2(0.0, 30.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn nav_item(ui: &mut Ui, icono: Icon, t: &str, sel: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
    let p = ui.painter();
    if sel {
        p.rect_filled(r, CornerRadius::same(10), SURFACE_HI);
    } else if resp.hovered() {
        p.rect_filled(r, CornerRadius::same(10), SURFACE);
    }
    icons::paint(p, pos2(r.left() + 22.0, r.center().y), 18.0, icono, if sel { ACCENT } else { TEXT_DIM });
    p.text(
        pos2(r.left() + 42.0, r.center().y),
        Align2::LEFT_CENTER,
        t,
        if sel { font_bold(14.0) } else { font(14.0) },
        if sel { TEXT } else { TEXT_DIM },
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn boton_volver(ui: &mut Ui) -> bool {
    let r = ui.add(egui::Button::new(RichText::new("‹  Volver").font(font(13.5)).color(TEXT_DIM)).frame(false));
    ui.add_space(6.0);
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Banda de aviso. Devuelve true si se cerró.
fn banda(ui: &mut Ui, t: &str, color: Color32, cerrable: bool) -> bool {
    let mut cerrar = false;
    Frame::new()
        .fill(color.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.5)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(RichText::new(t).font(font(13.5)).color(TEXT)).wrap());
                if cerrable {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        cerrar = ui.add(egui::Button::new(RichText::new("✕").color(TEXT_DIM)).frame(false)).clicked();
                    });
                }
            });
        });
    cerrar
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fechas_en_los_dos_formatos() {
        assert_eq!(a_iso("10/12/2026"), "2026-12-10");
        assert_eq!(a_iso("2026-12-10"), "2026-12-10");
        assert_eq!(a_iso("31/02/2026"), "31/02/2026");
        assert_eq!(fecha("2026-12-10"), "10/12/2026");
    }
}
