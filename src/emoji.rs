//! Emojis a color.
//!
//! egui dibuja las fuentes en un solo color, así que los emojis salían como un
//! contorno. Acá se le pide a Windows que dibuje cada emoji con su fuente de
//! emojis a color (Segoe UI Emoji, el mismo diseño del teclado de emojis de
//! Windows), se guarda como textura y se muestra como imagen. No hace falta
//! incluir ningún archivo: cada PC usa los emojis de su Windows.

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::cell::RefCell;
use std::collections::HashMap;
use unicode_segmentation::UnicodeSegmentation;

/// Lado, en píxeles de pantalla, al que se dibujan (se reducen al mostrarlos).
const RASTER_PX: u32 = 72;

/// Un trozo de texto: palabras comunes o un emoji (que puede tener varios
/// caracteres: tonos de piel, familias, banderas).
#[derive(Debug, PartialEq, Eq)]
pub enum Piece<'a> {
    Text(&'a str),
    Emoji(&'a str),
}

/// Separa el texto en trozos de texto y emojis, sin perder nada.
pub fn split(text: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, g) in text.grapheme_indices(true) {
        if is_emoji(g) {
            if start < i {
                out.push(Piece::Text(&text[start..i]));
            }
            out.push(Piece::Emoji(g));
            start = i + g.len();
        }
    }
    if start < text.len() {
        out.push(Piece::Text(&text[start..]));
    }
    out
}

/// ¿El texto tiene algún emoji?
pub fn contains(text: &str) -> bool {
    text.graphemes(true).any(is_emoji)
}

/// Solo emojis (y espacios), de 1 a 3: se muestran grandes, como en WhatsApp.
pub fn jumbo_count(text: &str) -> Option<usize> {
    let mut n = 0;
    for g in text.graphemes(true) {
        if g.trim().is_empty() {
            continue;
        }
        if !is_emoji(g) {
            return None;
        }
        n += 1;
    }
    (1..=3).contains(&n).then_some(n)
}

/// ¿Este grafema es un emoji que se ve a color? Los símbolos de texto (✓, ©, →)
/// quedan como letras, salvo que vengan con el selector de emoji (U+FE0F).
pub fn is_emoji(g: &str) -> bool {
    let mut chars = g.chars();
    let Some(first) = chars.next() else { return false };
    if g.contains('\u{FE0F}') || g.contains('\u{20E3}') {
        return true;
    }
    let c = first as u32;
    matches!(c,
        0x1F000..=0x1F0FF     // mahjong y naipes
        | 0x1F170..=0x1F251   // letras en recuadro, banderas (indicadores regionales)
        | 0x1F300..=0x1F64F   // símbolos, caras
        | 0x1F680..=0x1F6FF   // transporte
        | 0x1F7E0..=0x1F7FF   // círculos y cuadrados de colores
        | 0x1F900..=0x1FAFF   // suplementarios
    ) || matches!(first,
        '⌚' | '⌛' | '⏩'..='⏬' | '⏰' | '⏳' | '◽' | '◾' | '☔' | '☕' | '♈'..='♓' | '♿' | '⚓' | '⚡'
        | '⚪' | '⚫' | '⚽' | '⚾' | '⛄' | '⛅' | '⛎' | '⛔' | '⛪' | '⛲' | '⛳' | '⛵' | '⛺' | '⛽' | '✅'
        | '✊' | '✋' | '✨' | '❌' | '❎' | '❓' | '❔' | '❕' | '❗' | '➕' | '➖' | '➗' | '➰' | '➿' | '⬛'
        | '⬜' | '⭐' | '⭕')
}

thread_local! {
    static CACHE: RefCell<HashMap<String, Option<TextureHandle>>> = RefCell::new(HashMap::new());
    static RASTER: RefCell<Option<Raster>> = const { RefCell::new(None) };
}

/// La textura del emoji, dibujada una sola vez por sesión. `None` si Windows
/// no lo pudo dibujar: quien llama muestra el texto común.
pub fn texture(ctx: &egui::Context, g: &str) -> Option<TextureHandle> {
    if let Some(hit) = CACHE.with(|c| c.borrow().get(g).cloned()) {
        return hit;
    }
    let img = RASTER.with(|r| {
        let mut r = r.borrow_mut();
        if r.is_none() {
            *r = Raster::new();
        }
        r.as_ref().and_then(|r| r.draw(g, RASTER_PX))
    });
    let tex = img.map(|img| ctx.load_texture(format!("emoji:{g}"), img, TextureOptions::LINEAR));
    CACHE.with(|c| c.borrow_mut().insert(g.to_string(), tex.clone()));
    tex
}

/// Dibuja un emoji de `side`×`side` centrado en `rect`. Devuelve `false` si no
/// hay versión a color (para que se dibuje como texto).
pub fn paint(p: &egui::Painter, rect: egui::Rect, g: &str) -> bool {
    match texture(p.ctx(), g) {
        Some(tex) => {
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            p.image(tex.id(), rect, uv, egui::Color32::WHITE);
            true
        }
        None => false,
    }
}

/// Emoji como widget del tamaño de una línea de texto de `size` puntos.
pub fn widget(ui: &mut egui::Ui, g: &str, size: f32) -> egui::Response {
    let side = (size * 1.3).round();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
    if !paint(ui.painter(), rect, g) {
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, g, crate::theme::font(size), crate::theme::TEXT);
    }
    resp
}

// ---------------------------------------------------------------- Windows

use windows::core::{w, HSTRING};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_FEATURE_LEVEL_DEFAULT, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapCacheOnLoad,
    WICBitmapLockRead, WICRect,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};

struct Raster {
    wic: IWICImagingFactory,
    d2d: ID2D1Factory,
    format: IDWriteTextFormat,
}

impl Raster {
    fn new() -> Option<Self> {
        // SAFETY: llamadas COM en el hilo de la interfaz; si COM ya estaba
        // iniciado en otro modo, CoInitializeEx falla sin cambiar nada.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            // Tamaño de letra: el emoji ocupa casi todo el cuadro sin cortarse.
            let format = dw
                .CreateTextFormat(
                    w!("Segoe UI Emoji"),
                    None,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    RASTER_PX as f32 * 0.74,
                    &HSTRING::from("es-AR"),
                )
                .ok()?;
            format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER).ok()?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER).ok()?;
            Some(Self { wic, d2d, format })
        }
    }

    fn draw(&self, g: &str, side: u32) -> Option<ColorImage> {
        // SAFETY: objetos COM creados arriba, en este mismo hilo; el puntero a
        // los píxeles se lee mientras el bloqueo (`lock`) sigue vivo.
        unsafe {
            let bmp = self.wic.CreateBitmap(side, side, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad).ok()?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let rt = self.d2d.CreateWicBitmapRenderTarget(&bmp, &props).ok()?;
            // Lo que no tenga versión a color sale en el color del texto de la app.
            let t = crate::theme::TEXT;
            let ink =
                D2D1_COLOR_F { r: t.r() as f32 / 255.0, g: t.g() as f32 / 255.0, b: t.b() as f32 / 255.0, a: 1.0 };
            let brush = rt.CreateSolidColorBrush(&ink, None).ok()?;
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            rt.BeginDraw();
            rt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
            let text: Vec<u16> = g.encode_utf16().collect();
            let s = side as f32;
            // La caja es más alta que el cuadro: el centrado vertical de DirectWrite
            // usa la altura de línea, que en esta fuente sobra arriba.
            let rect = D2D_RECT_F { left: 0.0, top: -s * 0.06, right: s, bottom: s * 1.0 };
            rt.DrawText(
                &text,
                &self.format,
                &rect,
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                DWRITE_MEASURING_MODE_NATURAL,
            );
            rt.EndDraw(None, None).ok()?;

            let lock = bmp
                .Lock(&WICRect { X: 0, Y: 0, Width: side as i32, Height: side as i32 }, WICBitmapLockRead.0 as u32)
                .ok()?;
            let stride = lock.GetStride().ok()? as usize;
            let mut len = 0u32;
            let mut ptr = std::ptr::null_mut();
            lock.GetDataPointer(&mut len, &mut ptr).ok()?;
            let data = std::slice::from_raw_parts(ptr, len as usize);
            let mut rgba = Vec::with_capacity((side * side * 4) as usize);
            let mut any = false;
            for y in 0..side as usize {
                for px in data[y * stride..y * stride + side as usize * 4].as_chunks::<4>().0 {
                    any |= px[3] != 0;
                    rgba.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
                }
            }
            any.then(|| ColorImage::from_rgba_premultiplied([side as usize, side as usize], &rgba))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separa_texto_y_emojis() {
        assert_eq!(split("Hola 👍🏽 che"), vec![Piece::Text("Hola "), Piece::Emoji("👍🏽"), Piece::Text(" che")]);
        assert_eq!(split("✓ listo"), vec![Piece::Text("✓ listo")]);
        assert_eq!(split("🇦🇷"), vec![Piece::Emoji("🇦🇷")]);
        assert_eq!(split("👨‍👩‍👧"), vec![Piece::Emoji("👨‍👩‍👧")]);
        assert_eq!(split("❤️ y ❤"), vec![Piece::Emoji("❤️"), Piece::Text(" y ❤")]);
    }

    #[test]
    fn solo_emojis_se_ven_grandes() {
        assert_eq!(jumbo_count("👍"), Some(1));
        assert_eq!(jumbo_count(" 😂😂 "), Some(2));
        assert_eq!(jumbo_count("👍 ok"), None);
        assert_eq!(jumbo_count("🎉🎉🎉🎉"), None);
    }

    /// Hoja para revisar a ojo: `CHATOPC_EMOJI_HOJA=salida.png cargo test hoja -- --ignored`.
    #[test]
    #[ignore]
    fn hoja_de_emojis() {
        let r = Raster::new().expect("DirectWrite");
        let list = ["😀", "😂", "👍", "👍🏽", "❤️", "🎉", "🙏", "👀", "✅", "🇦🇷", "👨‍👩‍👧", "🔥", "📎", "⚠️", "☕", "✓"];
        let side = 72usize;
        let mut sheet =
            image::RgbaImage::from_pixel((side * list.len()) as u32, side as u32, image::Rgba([0x11, 0x14, 0x18, 255]));
        for (i, e) in list.iter().enumerate() {
            let img = r.draw(e, side as u32).expect("dibujado");
            for y in 0..side {
                for x in 0..side {
                    let c = img.pixels[y * side + x];
                    let a = c.a() as u32;
                    let bg = sheet.get_pixel((i * side + x) as u32, y as u32).0;
                    let mix = |f: u8, b: u8| (f as u32 + b as u32 * (255 - a) / 255) as u8;
                    sheet.put_pixel(
                        (i * side + x) as u32,
                        y as u32,
                        image::Rgba([mix(c.r(), bg[0]), mix(c.g(), bg[1]), mix(c.b(), bg[2]), 255]),
                    );
                }
                // guía: marco del cuadro
                sheet.put_pixel((i * side) as u32, y as u32, image::Rgba([60, 60, 60, 255]));
            }
        }
        sheet.save(std::env::var("CHATOPC_EMOJI_HOJA").expect("ruta")).unwrap();
    }

    /// Necesita Windows con Segoe UI Emoji (todas las PCs de la oficina).
    #[test]
    fn windows_dibuja_el_emoji_a_color() {
        let r = Raster::new().expect("DirectWrite");
        let img = r.draw("😀", 48).expect("dibujado");
        let colored = img.pixels.iter().any(|c| c.a() > 200 && c.r().abs_diff(c.b()) > 60);
        assert!(colored, "el emoji salió sin color");
    }
}
