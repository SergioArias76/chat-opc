//! Miniaturas de las imágenes del chat. Se decodifican en segundo plano (una
//! foto grande puede tardar) y se suben a la GPU una sola vez. Los GIF
//! animados guardan todos sus cuadros y se reproducen en el chat.

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions, Vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

/// Lado máximo de la miniatura en píxeles (suficiente para pantallas al 200 %).
const THUMB_PX: u32 = 720;
/// Los cuadros de un GIF se achican más: son muchos.
const GIF_PX: u32 = 480;
/// Tope de cuadros y de memoria por GIF; si se pasa, se reproduce hasta ahí.
const GIF_MAX_FRAMES: usize = 500;
const GIF_MAX_BYTES: usize = 200 * 1024 * 1024;

/// Cuadros decodificados, cada uno con cuánto dura en pantalla.
type Frames = Vec<(ColorImage, Duration)>;

pub enum Thumb {
    Loading,
    Ready(Anim),
    Failed,
}

/// Una imagen fija (un cuadro) o un GIF animado (varios).
pub struct Anim {
    frames: Vec<(TextureHandle, Duration)>,
    total: Duration,
}

impl Anim {
    pub fn is_animated(&self) -> bool {
        self.frames.len() > 1
    }

    /// El cuadro que toca mostrar ahora y cuánto falta para el siguiente.
    pub fn current(&self, ctx: &egui::Context) -> (TextureHandle, Duration) {
        if !self.is_animated() {
            return (self.frames[0].0.clone(), Duration::MAX);
        }
        let now = Duration::from_secs_f64(ctx.input(|i| i.time));
        let mut t = Duration::from_nanos((now.as_nanos() % self.total.as_nanos().max(1)) as u64);
        for (tex, delay) in &self.frames {
            if t < *delay {
                return (tex.clone(), *delay - t);
            }
            t -= *delay;
        }
        (self.frames[0].0.clone(), self.frames[0].1)
    }
}

/// De dónde sale una imagen: un archivo del chat o un GIF de GIPHY (que se
/// baja a memoria y nunca se guarda en disco, como piden sus condiciones).
#[derive(Clone, PartialEq, Eq, Hash)]
enum Source {
    File(PathBuf),
    Web(String),
}

pub struct Thumbs {
    map: HashMap<Source, Thumb>,
    tx: Sender<(Source, Option<Frames>)>,
    rx: Receiver<(Source, Option<Frames>)>,
}

impl Default for Thumbs {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self { map: HashMap::new(), tx, rx }
    }
}

pub fn decode(path: &Path) -> Option<ColorImage> {
    let img = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    Some(to_color_image(img, THUMB_PX))
}

fn to_color_image(img: image::DynamicImage, max_px: u32) -> ColorImage {
    let img = if img.width() > max_px || img.height() > max_px { img.thumbnail(max_px, max_px) } else { img };
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    ColorImage::from_rgba_unmultiplied(size, rgba.as_raw())
}

/// Todos los cuadros si es un GIF animado; si no, la imagen como un solo cuadro.
fn decode_frames(path: &Path) -> Option<Frames> {
    let reader = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    if reader.format() == Some(image::ImageFormat::Gif) {
        if let Some(frames) = decode_gif(path) {
            return Some(frames);
        }
    }
    Some(vec![(decode(path)?, Duration::MAX)])
}

/// Igual que `decode_frames`, para una imagen que está en memoria.
pub fn decode_frames_bytes(bytes: &[u8]) -> Option<Frames> {
    if image::guess_format(bytes).ok()? == image::ImageFormat::Gif {
        if let Some(frames) = decode_gif_from(std::io::Cursor::new(bytes)) {
            return Some(frames);
        }
    }
    let img = image::load_from_memory(bytes).ok()?;
    Some(vec![(to_color_image(img, THUMB_PX), Duration::MAX)])
}

fn decode_gif(path: &Path) -> Option<Frames> {
    decode_gif_from(std::io::BufReader::new(std::fs::File::open(path).ok()?))
}

fn decode_gif_from<R: std::io::BufRead + std::io::Seek>(reader: R) -> Option<Frames> {
    use image::AnimationDecoder;
    let decoder = image::codecs::gif::GifDecoder::new(reader).ok()?;
    let mut frames = Vec::new();
    let mut bytes = 0;
    for frame in decoder.into_frames().take(GIF_MAX_FRAMES) {
        let Ok(frame) = frame else { break };
        // Como los navegadores: un retardo menor a 20 ms se muestra a 100 ms.
        let (num, den) = frame.delay().numer_denom_ms();
        let ms = num.checked_div(den).unwrap_or(100);
        let delay = Duration::from_millis(if ms < 20 { 100 } else { ms as u64 });
        let img = to_color_image(image::DynamicImage::ImageRgba8(frame.into_buffer()), GIF_PX);
        bytes += img.pixels.len() * 4;
        frames.push((img, delay));
        if bytes > GIF_MAX_BYTES {
            break;
        }
    }
    match frames.len() {
        0 => None,
        1 => Some(vec![(frames.pop()?.0, Duration::MAX)]),
        _ => Some(frames),
    }
}

/// Tamaño en pantalla: entra en `max` sin agrandarse.
/// Lado de las fotos de perfil, en píxeles.
pub const AVATAR_PX: u32 = 96;

/// Convierte una imagen en una foto de perfil: recorte cuadrado al centro,
/// 96×96, PNG. `max_side` limita el tamaño de la imagen de origen (una imagen
/// enorme o maliciosa no se llega a decodificar).
pub fn normalize_avatar(bytes: &[u8], max_side: u32) -> Option<Vec<u8>> {
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let (w, h) = reader.into_dimensions().ok()?;
    if w == 0 || h == 0 || w > max_side || h > max_side {
        return None;
    }
    let img = image::load_from_memory(bytes).ok()?;
    let square = img.resize_to_fill(AVATAR_PX, AVATAR_PX, image::imageops::FilterType::Lanczos3).to_rgba8();
    let mut out = Vec::new();
    image::DynamicImage::ImageRgba8(square)
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .ok()?;
    Some(out)
}

/// PNG de una foto de perfil → textura.
pub fn avatar_texture(ctx: &egui::Context, id: u64, png: &[u8]) -> Option<TextureHandle> {
    let img = image::load_from_memory(png).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture(format!("avatar-{id}"), color, TextureOptions::LINEAR))
}

pub fn fit(tex: Vec2, max: Vec2) -> Vec2 {
    let scale = (max.x / tex.x).min(max.y / tex.y).min(1.0);
    tex * scale
}

impl Thumbs {
    /// Imagen de un archivo del chat.
    pub fn get(&mut self, ctx: &egui::Context, path: &Path) -> &Thumb {
        self.get_source(ctx, Source::File(path.to_path_buf()))
    }

    /// GIF de GIPHY por su dirección (se baja en segundo plano, solo a memoria).
    pub fn get_web(&mut self, ctx: &egui::Context, url: &str) -> &Thumb {
        self.get_source(ctx, Source::Web(url.to_string()))
    }

    /// Libera de la memoria un GIF de GIPHY que ya no se muestra.
    pub fn forget_web(&mut self, url: &str) {
        self.map.remove(&Source::Web(url.to_string()));
    }

    fn get_source(&mut self, ctx: &egui::Context, source: Source) -> &Thumb {
        while let Ok((src, img)) = self.rx.try_recv() {
            if !self.map.contains_key(&src) {
                continue; // se olvidó mientras cargaba
            }
            let thumb = match img {
                Some(frames) => {
                    let name = match &src {
                        Source::File(p) => p.to_string_lossy().into_owned(),
                        Source::Web(u) => u.clone(),
                    };
                    let frames: Vec<(TextureHandle, Duration)> = frames
                        .into_iter()
                        .enumerate()
                        .map(|(i, (img, delay))| {
                            (ctx.load_texture(format!("{name}#{i}"), img, TextureOptions::LINEAR), delay)
                        })
                        .collect();
                    let total = if frames.len() > 1 { frames.iter().map(|f| f.1).sum() } else { Duration::MAX };
                    Thumb::Ready(Anim { frames, total })
                }
                None => Thumb::Failed,
            };
            self.map.insert(src, thumb);
        }
        if !self.map.contains_key(&source) {
            self.map.insert(source.clone(), Thumb::Loading);
            let (tx, ctx, src) = (self.tx.clone(), ctx.clone(), source.clone());
            std::thread::spawn(move || {
                let img = match &src {
                    Source::File(p) => decode_frames(p),
                    Source::Web(u) => crate::gifs::download(u).and_then(|b| decode_frames_bytes(&b)),
                };
                let _ = tx.send((src, img));
                ctx.request_repaint();
            });
        }
        &self.map[&source]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame, Rgba, RgbaImage};

    #[test]
    fn foto_de_perfil_cuadrada_y_chica() {
        let img = image::RgbImage::from_fn(300, 120, |x, _| image::Rgb([(x % 256) as u8, 80, 160]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let out = normalize_avatar(&png, 12_000).unwrap();
        let back = image::load_from_memory(&out).unwrap();
        assert_eq!((back.width(), back.height()), (AVATAR_PX, AVATAR_PX));
        // Más grande que el límite, o que no es una imagen: se rechaza.
        assert!(normalize_avatar(&png, 200).is_none());
        assert!(normalize_avatar(b"no soy una imagen", 12_000).is_none());
    }

    #[test]
    fn gif_animado_trae_todos_sus_cuadros() {
        let dir = std::env::temp_dir().join(format!("chatopc-gif-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("anim.gif");
        {
            let mut enc = GifEncoder::new(std::fs::File::create(&path).unwrap());
            enc.set_repeat(Repeat::Infinite).unwrap();
            for (i, ms) in [(0u8, 50u32), (1, 50), (2, 10)] {
                let img = RgbaImage::from_pixel(40, 30, Rgba([i * 100, 0, 0, 255]));
                enc.encode_frame(Frame::from_parts(img, 0, 0, Delay::from_numer_denom_ms(ms, 1))).unwrap();
            }
        }
        let frames = decode_frames(&path).unwrap();
        assert_eq!(frames.len(), 3);
        assert_eq!(frames[0].0.size, [40, 30]);
        assert_eq!(frames[0].1, Duration::from_millis(50));
        assert_eq!(frames[2].1, Duration::from_millis(100), "menos de 20 ms se muestra a 100 ms");

        // Una imagen fija queda como un solo cuadro.
        let png = dir.join("fija.png");
        RgbaImage::from_pixel(10, 10, Rgba([0, 0, 255, 255])).save(&png).unwrap();
        let fija = decode_frames(&png).unwrap();
        assert_eq!(fija.len(), 1);
        assert_eq!(fija[0].1, Duration::MAX);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
