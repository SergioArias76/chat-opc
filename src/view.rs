//! Piezas visuales reutilizables (dibujadas a mano para un acabado más fino).

use crate::theme::*;
use chrono::{Datelike, Local, TimeZone};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, Painter, Pos2, Rect, RichText, Sense, Stroke, Vec2,
};

pub fn initials(name: &str) -> String {
    let mut letters = name.split_whitespace().filter_map(|w| w.chars().next());
    match (letters.next(), letters.next()) {
        (Some(a), Some(b)) => format!("{a}{b}"),
        (Some(a), None) => a.to_string(),
        _ => "?".into(),
    }
    .to_uppercase()
}

thread_local! {
    /// Fotos de perfil cargadas (las pone la app al cambiar alguna).
    static AVATARS: std::cell::RefCell<std::collections::HashMap<u64, egui::TextureHandle>> = Default::default();
}

pub fn set_avatar_textures(map: std::collections::HashMap<u64, egui::TextureHandle>) {
    AVATARS.with(|a| *a.borrow_mut() = map);
}

pub fn has_avatar(id: u64) -> bool {
    AVATARS.with(|a| a.borrow().contains_key(&id))
}

/// Avatar de una persona: su foto si tiene, si no un círculo con sus iniciales.
pub fn paint_avatar(p: &Painter, center: Pos2, radius: f32, id: u64, name: &str, dim: bool) {
    if let Some(tex) = AVATARS.with(|a| a.borrow().get(&id).cloned()) {
        let rect = Rect::from_center_size(center, Vec2::splat(radius * 2.0));
        let tint = if dim { Color32::from_white_alpha(120) } else { Color32::WHITE };
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        p.add(
            egui::epaint::RectShape::filled(rect, CornerRadius::same(radius.min(127.0) as u8), tint)
                .with_texture(tex.id(), uv),
        );
        return;
    }
    let fill = if dim { avatar_color(name).gamma_multiply(0.45) } else { avatar_color(name) };
    p.circle_filled(center, radius, fill);
    let text = if dim { Color32::from_white_alpha(150) } else { Color32::WHITE };
    p.text(center, Align2::CENTER_CENTER, initials(name), font_bold(radius * 0.8), text);
}

/// Punto de estado en la esquina inferior derecha del avatar.
pub fn paint_status_dot(p: &Painter, avatar_center: Pos2, avatar_radius: f32, ring: Color32, color: Color32) {
    let c = avatar_center + Vec2::splat(avatar_radius * 0.72);
    let r = (avatar_radius * 0.3).max(3.5);
    p.circle_filled(c, r + 2.0, ring);
    p.circle_filled(c, r, color);
}

pub fn paint_badge(p: &Painter, right_center: Pos2, text: &str, fill: Color32) {
    let ink = on_fill(fill);
    let galley = p.layout_no_wrap(text.to_string(), font_bold(11.5), ink);
    let w = (galley.size().x + 12.0).max(20.0);
    let rect = Rect::from_center_size(pos2(right_center.x - w / 2.0, right_center.y), vec2(w, 20.0));
    p.rect_filled(rect, CornerRadius::same(10), fill);
    p.galley(rect.center() - galley.size() / 2.0, galley, ink);
}

pub fn count_text(n: usize) -> String {
    if n > 99 {
        "99+".into()
    } else {
        n.to_string()
    }
}

pub fn section_label(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).font(font_bold(11.0)).color(TEXT_WEAK));
}

pub enum RowIcon<'a> {
    Hash,
    /// Grupo privado.
    Group,
    /// Id, nombre y color de estado (None = desconectado).
    Person(u64, &'a str, Option<Color32>),
}

/// Fila clicable de la barra lateral (canal o persona).
#[allow(clippy::too_many_arguments)]
pub fn sidebar_row(
    ui: &mut egui::Ui,
    selected: bool,
    unread: usize,
    mention: bool,
    muted: bool,
    icon: RowIcon,
    label: &str,
    preview: Option<&(String, String)>,
) -> egui::Response {
    let h = if preview.is_some() { 52.0 } else { 40.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    let p = ui.painter();
    let fill = if selected {
        SURFACE_HI
    } else if resp.hovered() {
        SURFACE
    } else {
        SIDEBAR
    };
    p.rect_filled(rect, CornerRadius::same(8), fill);

    let icon_c = pos2(rect.left() + 22.0, rect.center().y);
    let big = preview.is_some();
    let mut dim = false;
    match icon {
        RowIcon::Hash => {
            let side = if big { 34.0 } else { 28.0 };
            p.rect_filled(Rect::from_center_size(icon_c, Vec2::splat(side)), CornerRadius::same(9), BORDER);
            crate::icons::paint(p, icon_c, 17.0, crate::icons::Icon::Hash, TEXT_DIM);
        }
        RowIcon::Group => {
            let side = if big { 34.0 } else { 28.0 };
            p.rect_filled(
                Rect::from_center_size(icon_c, Vec2::splat(side)),
                CornerRadius::same((side / 2.0) as u8),
                VIOLET.gamma_multiply(0.35),
            );
            crate::icons::paint(p, icon_c, 17.0, crate::icons::Icon::Users, TEXT);
        }
        RowIcon::Person(id, name, status) => {
            dim = status.is_none();
            let radius = if big { 17.0 } else { 14.0 };
            paint_avatar(p, icon_c, radius, id, name, dim);
            if let Some(color) = status {
                paint_status_dot(p, icon_c, radius, fill, color);
            }
        }
    }

    let text_left = rect.left() + if big { 50.0 } else { 46.0 };
    let unread_strong = unread > 0 && !muted;
    let (fnt, color) = if unread > 0 && !muted {
        (font_bold(14.5), TEXT)
    } else if selected {
        (font(14.5), TEXT)
    } else if dim {
        (font(14.5), TEXT_WEAK)
    } else {
        (font(14.5), TEXT_DIM)
    };
    // Con vista previa: nombre y hora arriba; última línea y globo abajo
    // (como WhatsApp o Teams). Sin ella: una sola línea centrada.
    let badge_space = if unread > 0 || muted { 42.0 } else { 8.0 };
    let badge_y = match preview {
        Some((text, time)) => {
            let top = rect.top() + 17.0;
            let bottom = rect.top() + 36.0;
            let time_g =
                p.layout_no_wrap(time.clone(), font_mono(11.0), if unread_strong { ACCENT } else { TEXT_WEAK });
            let time_w = time_g.size().x;
            p.galley(pos2(rect.right() - 10.0 - time_w, top - time_g.size().y / 2.0), time_g, TEXT_WEAK);
            let name_rect =
                Rect::from_min_max(pos2(text_left, rect.top()), pos2(rect.right() - time_w - 18.0, rect.bottom()));
            p.with_clip_rect(name_rect).text(pos2(text_left, top), Align2::LEFT_CENTER, label, fnt, color);
            let line = text.lines().next().unwrap_or_default();
            let prev_rect =
                Rect::from_min_max(pos2(text_left, rect.top()), pos2(rect.right() - badge_space - 4.0, rect.bottom()));
            let pc = if unread_strong { TEXT_DIM } else { TEXT_WEAK };
            let g = p.layout_no_wrap(line.to_string(), font(12.5), pc);
            let max_w = prev_rect.width();
            if crate::emoji::contains(line) {
                paint_line_with_emoji(p, pos2(text_left, bottom), max_w, line, pc);
            } else if g.size().x <= max_w {
                p.galley(pos2(text_left, bottom - g.size().y / 2.0), g, pc);
            } else {
                // Recorte con "…" en vez de cortar la letra por la mitad.
                let mut job = egui::text::LayoutJob::simple_singleline(line.to_string(), font(12.5), pc);
                job.wrap = egui::text::TextWrapping::truncate_at_width(max_w);
                let g = p.layout_job(job);
                p.galley(pos2(text_left, bottom - g.size().y / 2.0), g, pc);
            }
            bottom
        }
        None => {
            let text_rect =
                Rect::from_min_max(pos2(text_left, rect.top()), pos2(rect.right() - badge_space, rect.bottom()));
            p.with_clip_rect(text_rect).text(text_rect.left_center(), Align2::LEFT_CENTER, label, fnt, color);
            rect.center().y
        }
    };

    if unread > 0 {
        // Silenciada: el número sigue, pero gris (una @mención siempre se destaca).
        let (text, fill) = if mention {
            ("@".to_string(), AMBER)
        } else if muted {
            (count_text(unread), Color32::from_rgb(70, 76, 90))
        } else {
            (count_text(unread), ACCENT)
        };
        paint_badge(p, pos2(rect.right() - 10.0, badge_y), &text, fill);
    } else if muted {
        crate::icons::paint(p, pos2(rect.right() - 20.0, badge_y), 15.0, crate::icons::Icon::BellOff, TEXT_WEAK);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Una línea de vista previa con los emojis a color; si no entra, termina en "…".
fn paint_line_with_emoji(p: &Painter, left_center: Pos2, max_w: f32, line: &str, color: Color32) {
    let f = font(12.5);
    let ellipsis = p.layout_no_wrap("…".into(), f.clone(), color);
    let mut x = left_center.x;
    let end = left_center.x + max_w;
    let mut pieces = crate::emoji::split(line).into_iter().peekable();
    while let Some(piece) = pieces.next() {
        match piece {
            crate::emoji::Piece::Emoji(e) => {
                let side = 16.0;
                if x + side > end {
                    p.galley(pos2(x, left_center.y - ellipsis.size().y / 2.0), ellipsis, color);
                    return;
                }
                let r = Rect::from_min_size(pos2(x, left_center.y - side / 2.0), Vec2::splat(side));
                if !crate::emoji::paint(p, r, e) {
                    p.text(r.center(), Align2::CENTER_CENTER, e, f.clone(), color);
                }
                x += side + 1.0;
            }
            crate::emoji::Piece::Text(t) => {
                let g = p.layout_no_wrap(t.to_string(), f.clone(), color);
                let room = end - x;
                if g.size().x <= room && (pieces.peek().is_none() || g.size().x + 17.0 <= room)
                    || g.size().x <= room - ellipsis.size().x
                {
                    let w = g.size().x;
                    p.galley(pos2(x, left_center.y - g.size().y / 2.0), g, color);
                    x += w;
                } else {
                    let mut job = egui::text::LayoutJob::simple_singleline(t.to_string(), f.clone(), color);
                    job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(0.0));
                    let g = p.layout_job(job);
                    p.galley(pos2(x, left_center.y - g.size().y / 2.0), g, color);
                    return;
                }
            }
        }
    }
}

/// Ventana emergente con el marco de la marca: suelo-3, radio-grande, relleno
/// de espacio-6 y la sombra flotante.
pub fn modal(ctx: &egui::Context, id: egui::Id) -> egui::Modal {
    let style = ctx.style();
    egui::Modal::new(id).frame(
        egui::Frame::popup(&style)
            .inner_margin(egui::Margin::same(24))
            .corner_radius(CornerRadius::same(14))
            .fill(FLOAT),
    )
}

pub fn accent_button(ui: &mut egui::Ui, text: &str, enabled: bool) -> egui::Response {
    let fill = if enabled { ACCENT } else { SURFACE };
    let color = if enabled { ON_ACCENT } else { TEXT_WEAK };
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).font(font_bold(14.0)).color(color))
            .fill(fill)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(10))
            .min_size(vec2(0.0, 36.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Botón para acciones que no se pueden deshacer (eliminar, salir).
pub fn danger_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).font(font_bold(13.5)).color(DANGER))
            .fill(DANGER.gamma_multiply(0.12))
            .stroke(Stroke::new(1.0_f32, DANGER.gamma_multiply(0.6)))
            .corner_radius(CornerRadius::same(10))
            .min_size(vec2(0.0, 34.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Reacción bajo un mensaje: el emoji a color y cuántos reaccionaron.
pub fn reaction_chip(ui: &mut egui::Ui, emoji: &str, count: usize, mine: bool) -> egui::Response {
    let num =
        ui.painter().layout_no_wrap(count.to_string(), font_mono(12.0), if mine { ACCENT_HOVER } else { TEXT_DIM });
    let size = vec2(8.0 + 18.0 + 5.0 + num.size().x + 9.0, 26.0);
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    let (fill, stroke) = if mine {
        (ACCENT.gamma_multiply(0.18), ACCENT)
    } else if resp.hovered() {
        (SURFACE_HI, LINE_CONTROL)
    } else {
        (SURFACE, BORDER)
    };
    p.rect_filled(r, CornerRadius::same(13), fill);
    p.rect_stroke(r, CornerRadius::same(13), Stroke::new(1.0_f32, stroke), egui::StrokeKind::Inside);
    let e = Rect::from_center_size(pos2(r.left() + 8.0 + 9.0, r.center().y), Vec2::splat(18.0));
    if !crate::emoji::paint(p, e, emoji) {
        p.text(e.center(), Align2::CENTER_CENTER, emoji, font(14.0), TEXT);
    }
    p.galley(pos2(e.right() + 5.0, r.center().y - num.size().y / 2.0), num, TEXT_DIM);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn quiet_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).font(font(13.5)).color(TEXT))
            .fill(SURFACE_HI)
            .corner_radius(CornerRadius::same(10))
            .min_size(vec2(0.0, 34.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Interruptor moderno (encendido/apagado) con su texto, para opciones.
pub struct Switch<'a> {
    pub on: &'a mut bool,
    pub text: &'a str,
}

impl egui::Widget for Switch<'_> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let enabled = ui.is_enabled();
        let galley = ui.painter().layout(self.text.to_string(), font(14.0), TEXT, ui.available_width() - 52.0);
        let size = vec2(ui.available_width(), galley.size().y.max(22.0));
        let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
        if resp.clicked() {
            *self.on = !*self.on;
            resp.mark_changed();
        }
        let t = ui.ctx().animate_bool_with_time(resp.id, *self.on, 0.12);
        let track = Rect::from_min_size(pos2(rect.left(), rect.center().y - 10.0), vec2(36.0, 20.0));
        let off = Color32::from_rgb(64, 70, 84);
        let mut fill = lerp_color(off, ACCENT, t);
        if resp.hovered() && enabled {
            fill = fill.gamma_multiply(1.12);
        }
        let alpha = if enabled { 1.0 } else { 0.45 };
        let p = ui.painter();
        p.rect_filled(track, CornerRadius::same(10), fill.gamma_multiply(alpha));
        let knob = pos2(track.left() + 10.0 + t * 16.0, track.center().y);
        p.circle_filled(knob, 7.5, Color32::WHITE.gamma_multiply(alpha));
        let color = if enabled { TEXT } else { TEXT_WEAK };
        p.galley(pos2(track.right() + 12.0, rect.center().y - galley.size().y / 2.0), galley, color);
        if enabled {
            resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        resp
    }
}

/// Casilla cuadrada para elegir varias cosas de una lista (integrantes de un grupo).
pub struct Check<'a> {
    pub id: u64,
    pub on: &'a mut bool,
    pub text: &'a str,
    pub detail: Option<&'a str>,
}

impl egui::Widget for Check<'_> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let enabled = ui.is_enabled();
        let (rect, mut resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
        if resp.clicked() {
            *self.on = !*self.on;
            resp.mark_changed();
        }
        let p = ui.painter();
        if resp.hovered() && enabled {
            p.rect_filled(rect, CornerRadius::same(8), SURFACE_HI);
        }
        let alpha = if enabled { 1.0 } else { 0.5 };
        let b = Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), Vec2::splat(18.0));
        if *self.on {
            p.rect_filled(b, CornerRadius::same(5), ACCENT.gamma_multiply(alpha));
            crate::icons::paint(p, b.center(), 15.0, crate::icons::Icon::Check, ON_ACCENT.gamma_multiply(alpha));
        } else {
            p.rect_stroke(b, CornerRadius::same(5), Stroke::new(1.5_f32, LINE_CONTROL), egui::StrokeKind::Inside);
        }
        let x = rect.left() + 38.0;
        paint_avatar(p, pos2(x + 12.0, rect.center().y), 12.0, self.id, self.text, !enabled);
        let name = p.layout_no_wrap(self.text.to_string(), font(14.0), if enabled { TEXT } else { TEXT_WEAK });
        let name_w = name.size().x;
        p.galley(pos2(x + 32.0, rect.center().y - name.size().y / 2.0), name, TEXT);
        if let Some(d) = self.detail {
            p.text(pos2(x + 32.0 + name_w + 8.0, rect.center().y), Align2::LEFT_CENTER, d, font(12.0), TEXT_WEAK);
        }
        if enabled {
            resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        resp
    }
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// "+" chico de los títulos de sección (crear canal, crear grupo).
pub struct PlusButton;

impl egui::Widget for PlusButton {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(rect, CornerRadius::same(6), SURFACE_HI);
        }
        let color = if resp.hovered() { TEXT } else { TEXT_WEAK };
        crate::icons::paint(ui.painter(), rect.center(), 16.0, crate::icons::Icon::Plus, color);
        resp
    }
}

/// Botón cuadrado con un icono (emoji) para barras de herramientas.
pub fn icon_button(ui: &mut egui::Ui, icon: &str, tip: &str, active: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
    let fill = if active {
        ACCENT.gamma_multiply(0.3)
    } else if resp.hovered() {
        SURFACE_HI
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    let color = if active || resp.hovered() { TEXT } else { TEXT_DIM };
    match crate::icons::Icon::from_glyph(icon) {
        Some(i) => crate::icons::paint(ui.painter(), rect.center(), 20.0, i, color),
        None => {
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, icon, font(17.0), color);
        }
    }
    resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Aviso del sistema centrado en una píldora ("Gaston se ha conectado").
pub fn draw_notice(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    let galley = ui.painter().layout(text.to_string(), font(12.0), TEXT_WEAK, ui.available_width() * 0.8);
    let size = galley.size() + vec2(24.0, 10.0);
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), size.y), Sense::hover());
    let pill = Rect::from_center_size(row.center(), size);
    ui.painter().rect_filled(pill, CornerRadius::same((size.y / 2.0) as u8), SURFACE);
    ui.painter().galley(pill.min + vec2(12.0, 5.0), galley, TEXT_WEAK);
    ui.add_space(6.0);
}

/// Separador de día ("Hoy", "Ayer", "lunes 15 de diciembre").
pub fn draw_day_separator(ui: &mut egui::Ui, text: &str) {
    ui.add_space(14.0);
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    let p = ui.painter();
    let galley = p.layout_no_wrap(text.to_string(), font_bold(12.0), TEXT_WEAK);
    let gw = galley.size().x + 24.0;
    let y = row.center().y;
    p.line_segment([pos2(row.left(), y), pos2(row.center().x - gw / 2.0, y)], Stroke::new(1.0_f32, BORDER));
    p.line_segment([pos2(row.center().x + gw / 2.0, y), pos2(row.right(), y)], Stroke::new(1.0_f32, BORDER));
    p.galley(row.center() - galley.size() / 2.0, galley, TEXT_WEAK);
    ui.add_space(4.0);
}

const DAYS: [&str; 7] = ["lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo"];
const MONTHS: [&str; 12] = [
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "octubre",
    "noviembre",
    "diciembre",
];

fn local(ts: i64) -> chrono::DateTime<Local> {
    Local.timestamp_millis_opt(ts).single().unwrap_or_else(Local::now)
}

pub fn day_key(ts: i64) -> chrono::NaiveDate {
    local(ts).date_naive()
}

pub fn day_label(ts: i64) -> String {
    let d = local(ts).date_naive();
    let today = Local::now().date_naive();
    if d == today {
        return "Hoy".into();
    }
    if Some(d) == today.pred_opt() {
        return "Ayer".into();
    }
    let base =
        format!("{} {} de {}", DAYS[d.weekday().num_days_from_monday() as usize], d.day(), MONTHS[d.month0() as usize]);
    if d.year() == today.year() {
        base
    } else {
        format!("{base} de {}", d.year())
    }
}

/// Hora de la lista de conversaciones: "09:41", "Ayer" o "15/12".
pub fn list_time(ts: i64) -> String {
    let d = local(ts).date_naive();
    let today = Local::now().date_naive();
    if d == today {
        time_label(ts)
    } else if Some(d) == today.pred_opt() {
        "Ayer".into()
    } else {
        local(ts).format("%d/%m").to_string()
    }
}

/// Fila de un menú desplegable: ícono, texto y, a la derecha, un detalle.
pub fn menu_item(ui: &mut egui::Ui, icon: crate::icons::Icon, text: &str, color: Color32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r, CornerRadius::same(8), SURFACE_HI);
    }
    crate::icons::paint(p, pos2(r.left() + 20.0, r.center().y), 18.0, icon, color);
    p.text(pos2(r.left() + 42.0, r.center().y), Align2::LEFT_CENTER, text, font(14.0), TEXT);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn time_label(ts: i64) -> String {
    local(ts).format("%H:%M").to_string()
}

/// "15/12 10:42" (o solo la hora si es de hoy).
pub fn short_datetime(ts: i64) -> String {
    let t = local(ts);
    if t.date_naive() == Local::now().date_naive() {
        t.format("%H:%M").to_string()
    } else {
        t.format("%d/%m %H:%M").to_string()
    }
}

pub fn format_size(bytes: u64) -> String {
    let b = bytes as f64;
    if b < 1024.0 {
        format!("{bytes} B")
    } else if b < 1024.0 * 1024.0 {
        format!("{:.0} KB", b / 1024.0)
    } else if b < 1024.0 * 1024.0 * 1024.0 {
        format!("{:.1} MB", b / 1024.0 / 1024.0)
    } else {
        format!("{:.2} GB", b / 1024.0 / 1024.0 / 1024.0)
    }
}

/// Etiqueta corta del tipo de archivo para el icono ("PDF", "XLSX"…).
pub fn file_kind(name: &str) -> String {
    std::path::Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_uppercase().chars().take(4).collect())
        .unwrap_or_else(|| "ARCH".into())
}

pub fn file_kind_color(name: &str) -> Color32 {
    match file_kind(name).as_str() {
        "PDF" => Color32::from_rgb(229, 72, 77),
        "XLS" | "XLSX" | "CSV" | "ODS" => Color32::from_rgb(34, 160, 90),
        "DOC" | "DOCX" | "ODT" | "RTF" => Color32::from_rgb(52, 120, 230),
        "PPT" | "PPTX" => Color32::from_rgb(222, 110, 50),
        "ZIP" | "RAR" | "7Z" => Color32::from_rgb(150, 110, 220),
        "PNG" | "JPG" | "JPEG" | "GIF" | "BMP" => Color32::from_rgb(20, 160, 170),
        _ => Color32::from_rgb(110, 118, 135),
    }
}

/// Línea roja "Nuevos" que marca desde dónde no leíste.
pub fn draw_unread_line(ui: &mut egui::Ui) -> Rect {
    ui.add_space(8.0);
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
    let p = ui.painter();
    let galley = p.layout_no_wrap("NUEVOS".to_string(), font_bold(10.5), DANGER);
    let y = row.center().y;
    let gx = row.right() - galley.size().x - 6.0;
    p.line_segment([pos2(row.left(), y), pos2(gx - 8.0, y)], Stroke::new(1.0_f32, DANGER.gamma_multiply(0.8)));
    p.galley(pos2(gx, y - galley.size().y / 2.0), galley, DANGER);
    row
}

/// "hoy 17:00", "mañana 09:00", "lun 22/12 09:00".
pub fn due_label(ts: i64) -> String {
    let t = local(ts);
    let today = Local::now().date_naive();
    let d = t.date_naive();
    let hm = t.format("%H:%M");
    if d == today {
        format!("hoy {hm}")
    } else if Some(d) == today.succ_opt() {
        format!("mañana {hm}")
    } else {
        // Por caracteres y no por bytes: "miércoles" y "sábado" llevan tilde.
        let day: String = DAYS[d.weekday().num_days_from_monday() as usize].chars().take(3).collect();
        format!("{day} {} {hm}", t.format("%d/%m"))
    }
}

pub fn month_year(d: chrono::NaiveDate) -> String {
    let m = MONTHS[d.month0() as usize];
    let mut c = m.chars();
    let cap: String = c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default();
    format!("{cap} {}", d.year())
}

/// Calendario de un mes para elegir un día (no deja elegir días pasados).
pub fn calendar(ui: &mut egui::Ui, date: &mut chrono::NaiveDate, view: &mut chrono::NaiveDate, min: chrono::NaiveDate) {
    use chrono::{Duration, NaiveDate};
    let first = NaiveDate::from_ymd_opt(view.year(), view.month(), 1).unwrap_or(*view);
    ui.horizontal(|ui| {
        let can_back = first > NaiveDate::from_ymd_opt(min.year(), min.month(), 1).unwrap_or(min);
        if ui.add_enabled(can_back, egui::Button::new("◀").frame(false)).clicked() {
            *view = first.pred_opt().unwrap_or(first);
        }
        ui.add_sized([150.0, 20.0], egui::Label::new(RichText::new(month_year(first)).font(font_bold(14.0))));
        if ui.add(egui::Button::new("▶").frame(false)).clicked() {
            *view = first + Duration::days(32);
        }
    });
    ui.add_space(4.0);
    egui::Grid::new(("calendario", first)).spacing(vec2(2.0, 2.0)).show(ui, |ui| {
        for d in ["L", "M", "M", "J", "V", "S", "D"] {
            ui.add_sized([34.0, 18.0], egui::Label::new(RichText::new(d).font(font_bold(11.5)).color(TEXT_WEAK)));
        }
        ui.end_row();
        let offset = first.weekday().num_days_from_monday() as i64;
        let mut day = first - Duration::days(offset);
        for _week in 0..6 {
            for _ in 0..7 {
                let in_month = day.month() == first.month();
                let selected = day == *date;
                let enabled = in_month && day >= min;
                let text = RichText::new(day.day().to_string()).font(font(13.0)).color(if selected {
                    ON_ACCENT
                } else if enabled {
                    TEXT
                } else {
                    TEXT_WEAK.gamma_multiply(0.5)
                });
                // Días sin borde: el elegido en celeste, el de hoy con un aro fino.
                let fill = if selected {
                    ACCENT
                } else if enabled {
                    SURFACE_HI
                } else {
                    Color32::TRANSPARENT
                };
                let stroke = if day == Local::now().date_naive() && !selected {
                    Stroke::new(1.0_f32, ACCENT)
                } else {
                    Stroke::NONE
                };
                let b = egui::Button::new(text)
                    .fill(fill)
                    .stroke(stroke)
                    .corner_radius(CornerRadius::same(6))
                    .min_size(vec2(34.0, 28.0));
                if ui.add_enabled(enabled, b).clicked() {
                    *date = day;
                }
                day += Duration::days(1);
            }
            ui.end_row();
            if day.month() != first.month() && day > first {
                break;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_label_abrevia_dias_con_tilde() {
        // Toda la semana que viene: ningún día puede cortar una letra por la mitad.
        for dias in 2..9 {
            let ts = (Local::now() + chrono::Duration::days(dias)).timestamp();
            let s = due_label(ts);
            assert!(s.starts_with(|c: char| c.is_alphabetic()), "{s}");
        }
    }
}
