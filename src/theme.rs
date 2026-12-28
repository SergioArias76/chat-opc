//! Paleta, tipografía y estilo global de OPC.

use eframe::egui::{
    self, ecolor::Hsva, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
};
use std::sync::Arc;

// Paleta de la marca OPC (guía "OPC · Marca y diseño"). Las capas van de más
// oscura a más clara: suelo-0 (marco) … suelo-4 (selección).
/// suelo-1: fondo de la conversación.
pub const BG: Color32 = Color32::from_rgb(0x11, 0x14, 0x18);
/// suelo-0: barra lateral y barra de la ventana.
pub const SIDEBAR: Color32 = Color32::from_rgb(0x0B, 0x0D, 0x10);
/// suelo-2: globos ajenos, tarjetas y caja de escribir.
pub const SURFACE: Color32 = Color32::from_rgb(0x18, 0x1C, 0x21);
/// suelo-4: fila elegida y fondo al pasar el mouse.
pub const SURFACE_HI: Color32 = Color32::from_rgb(0x28, 0x2E, 0x37);
/// suelo-3: menús y ventanas que flotan.
pub const FLOAT: Color32 = Color32::from_rgb(0x20, 0x25, 0x2C);
pub const INPUT: Color32 = SURFACE;
/// linea: separadores finos (decorativos).
pub const BORDER: Color32 = Color32::from_rgb(0x2E, 0x35, 0x40);
/// linea-control: borde de un campo o control sin foco (3:1 o más).
pub const LINE_CONTROL: Color32 = Color32::from_rgb(0x6B, 0x75, 0x88);
pub const TEXT: Color32 = Color32::from_rgb(0xEC, 0xEF, 0xF3);
/// texto-2: secundario, sobre cualquier suelo.
pub const TEXT_DIM: Color32 = Color32::from_rgb(0xA3, 0xAC, 0xB9);
/// texto-3: pistas; solo sobre suelo-0, -1 y -2.
pub const TEXT_WEAK: Color32 = Color32::from_rgb(0x7D, 0x87, 0x96);
/// celeste: la marca, la acción principal y el foco.
pub const ACCENT: Color32 = Color32::from_rgb(0x5C, 0xB8, 0xFF);
/// celeste-claro: hover del celeste y datos dentro de un globo propio.
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0x8D, 0xCE, 0xFF);
/// sobre-celeste: texto e íconos sobre celeste (nunca blanco).
pub const ON_ACCENT: Color32 = Color32::from_rgb(0x06, 0x22, 0x3A);
/// celeste-profundo: fondo de tus propios mensajes.
pub const OWN: Color32 = Color32::from_rgb(0x17, 0x48, 0x6E);
pub const DANGER: Color32 = Color32::from_rgb(0xFF, 0x64, 0x64);
/// sobre-urgente: texto sobre un relleno rojo (el blanco no llega a leerse bien).
pub const ON_DANGER: Color32 = Color32::from_rgb(0x0B, 0x0D, 0x10);
pub const ONLINE: Color32 = Color32::from_rgb(0x3D, 0xD6, 0x8C);
pub const AMBER: Color32 = Color32::from_rgb(0xF2, 0xB5, 0x44);
pub const VIOLET: Color32 = Color32::from_rgb(0xA7, 0x8B, 0xFA);
/// Fondo de un mensaje que te menciona.
pub const MENTION_BG: Color32 = Color32::from_rgb(0x3A, 0x2F, 0x14);

/// Texto legible sobre un relleno: tinta oscura sobre colores claros, claro sobre oscuros.
pub fn on_fill(fill: Color32) -> Color32 {
    let l = 0.2126 * fill.r() as f32 + 0.7152 * fill.g() as f32 + 0.0722 * fill.b() as f32;
    if l > 140.0 {
        ON_ACCENT
    } else {
        TEXT
    }
}

pub fn status_color(s: crate::store::Status) -> Color32 {
    use crate::store::Status;
    match s {
        Status::Disponible => ONLINE,
        Status::Ocupado => DANGER,
        Status::Reunion => VIOLET,
        Status::Ausente => AMBER,
    }
}

/// Familia en seminegrita (Geist SemiBold).
pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn font_bold(size: f32) -> FontId {
    FontId::new(size, bold())
}

/// Geist Mono: horas, tamaños, números de expediente y versiones.
pub fn font_mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

fn hue(name: &str) -> f32 {
    let h = name.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    (h % 360) as f32 / 360.0
}

/// Color claro para el nombre de cada persona.
pub fn name_color(name: &str) -> Color32 {
    Hsva::new(hue(name), 0.45, 0.95, 1.0).into()
}

/// Color de fondo del avatar de cada persona.
pub fn avatar_color(name: &str) -> Color32 {
    Hsva::new(hue(name), 0.55, 0.68, 1.0).into()
}

pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);

    let mut style = (*ctx.style()).clone();
    style.text_styles = [
        (TextStyle::Heading, font_bold(18.0)),
        (TextStyle::Body, font(14.5)),
        (TextStyle::Button, font(14.5)),
        (TextStyle::Small, font(11.5)),
        (TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(14.0, 8.0);
    style.spacing.scroll.floating = true;

    let v = &mut style.visuals;
    *v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = FLOAT;
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.window_shadow =
        egui::epaint::Shadow { offset: [0, 12], blur: 32, spread: 0, color: Color32::from_black_alpha(115) };
    v.popup_shadow = v.window_shadow;
    // Fondo de los campos de texto: un escalón más oscuro que las ventanas.
    v.extreme_bg_color = SURFACE;
    v.faint_bg_color = SURFACE;
    v.hyperlink_color = ACCENT;
    v.selection.bg_fill = ACCENT.gamma_multiply(0.55);
    v.selection.stroke = Stroke::new(1.0_f32, TEXT);
    v.text_cursor.stroke = Stroke::new(2.0_f32, ACCENT);
    // Borde suave en campos y botones; al tener el foco, el campo se marca en azul.
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, LINE_CONTROL);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    // `bg_fill` lo usan casillas y barras: tiene que destacar sobre los diálogos (SURFACE).
    v.widgets.inactive.bg_fill = Color32::from_rgb(0x3A, 0x42, 0x4E);
    v.widgets.inactive.weak_bg_fill = SURFACE_HI;
    v.widgets.hovered.bg_fill = Color32::from_rgb(0x4A, 0x53, 0x61);
    v.widgets.hovered.weak_bg_fill = SURFACE_HI;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, TEXT_WEAK);
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    v.widgets.active.bg_fill = SURFACE_HI;
    v.widgets.active.weak_bg_fill = SURFACE_HI;
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = CornerRadius::same(10);
    }

    ctx.set_style(style);
}

/// Geist (incluida en la app, licencia OFL) y, para lo que Geist no tiene
/// (flechas, símbolos, emojis), las fuentes de Windows.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let embedded = |bytes: &'static [u8]| Arc::new(FontData::from_static(bytes));
    fonts.font_data.insert("geist".into(), embedded(include_bytes!("../assets/fuentes/Geist-Regular.ttf")));
    fonts.font_data.insert("geist-sb".into(), embedded(include_bytes!("../assets/fuentes/Geist-SemiBold.ttf")));
    fonts.font_data.insert("geist-mono".into(), embedded(include_bytes!("../assets/fuentes/GeistMono-Medium.ttf")));
    let dir = std::env::var("WINDIR").map(|w| format!("{w}\\Fonts")).unwrap_or_else(|_| "C:\\Windows\\Fonts".into());
    let mut load = |key: &str, file: &str| -> bool {
        match std::fs::read(format!("{dir}\\{file}")) {
            Ok(bytes) => {
                fonts.font_data.insert(key.into(), Arc::new(FontData::from_owned(bytes)));
                true
            }
            Err(_) => false,
        }
    };
    let has_regular = load("segoe", "segoeui.ttf");
    let has_symbols = load("segoe-sym", "seguisym.ttf");
    // Emojis con el dibujo de Windows (en un solo color: egui no pinta emojis a color).
    let has_emoji = load("segoe-emoji", "seguiemj.ttf");

    let defaults = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut regular = vec!["geist".to_string()];
    let mut strong = vec!["geist-sb".to_string()];
    // Respaldo para lo que Geist no dibuja: Segoe UI, emojis de Windows y los de egui.
    for list in [&mut regular, &mut strong] {
        if has_regular {
            list.push("segoe".into());
        }
        if has_emoji {
            list.push("segoe-emoji".into());
        }
        list.extend(defaults.iter().cloned());
        if has_symbols {
            list.push("segoe-sym".into());
        }
    }
    let mut mono = vec!["geist-mono".to_string()];
    mono.extend(regular.iter().skip(1).cloned());
    fonts.families.insert(FontFamily::Monospace, mono);
    fonts.families.insert(FontFamily::Proportional, regular);
    fonts.families.insert(bold(), strong);
    ctx.set_fonts(fonts);
}
