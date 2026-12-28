//! Buscador de GIFs de GIPHY.
//!
//! Elegir un GIF manda un mensaje de texto con su dirección de GIPHY. Cada
//! OPC lo reconoce y lo baja de GIPHY a memoria para mostrarlo animado:
//! GIPHY no permite guardar copias de sus GIFs ni reenviarlos por otro sistema,
//! así que nunca se escriben en disco ni viajan por la red de la oficina.
//! Para verlos hace falta internet; sin internet (o en versiones viejas de la
//! app) el mensaje se ve como un enlace.
//!
//! La clave de la API se incrusta al compilar desde `giphy-clave.txt` (ver
//! `build.rs`); para pruebas puede darse en la variable CHATOPC_GIPHY_CLAVE.

use regex::Regex;
use std::sync::mpsc::{self, Receiver};
use std::sync::OnceLock;
use std::time::Duration;

/// Resultados por búsqueda (la clave gratuita admite hasta 50).
const PAGE: u32 = 24;
/// Tope de tamaño de un GIF bajado a memoria.
const MAX_BYTES: usize = 12 * 1024 * 1024;

pub fn api_key() -> Option<String> {
    std::env::var("CHATOPC_GIPHY_CLAVE")
        .ok()
        .or_else(|| option_env!("CHATOPC_GIPHY_KEY").map(str::to_string))
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
}

fn client() -> Option<&'static reqwest::blocking::Client> {
    static CLIENT: OnceLock<Option<reqwest::blocking::Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::blocking::Client::builder()
                .user_agent(concat!("ChatOPC/", env!("CARGO_PKG_VERSION")))
                .timeout(Duration::from_secs(20))
                .build()
                .ok()
        })
        .as_ref()
}

/// Si el mensaje es solo un GIF de GIPHY, su dirección.
pub fn giphy_url(text: &str) -> Option<&str> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^https://(?:media\d*|i)\.giphy\.com/[^\s]+\.gif(?:\?[^\s]*)?$").unwrap());
    let t = text.trim();
    re.is_match(t).then_some(t)
}

/// Baja un GIF de GIPHY a memoria.
pub fn download(url: &str) -> Option<Vec<u8>> {
    giphy_url(url)?;
    let resp = client()?.get(url).send().ok()?.error_for_status().ok()?;
    if resp.content_length().is_some_and(|n| n as usize > MAX_BYTES) {
        return None;
    }
    let bytes = resp.bytes().ok()?;
    (bytes.len() <= MAX_BYTES).then(|| bytes.to_vec())
}

#[derive(Clone)]
pub struct GifItem {
    /// Versión chica y animada para la grilla.
    pub preview: String,
    /// Versión que se manda (hasta ~2 MB).
    pub send: String,
    pub title: String,
}

/// Estado del selector de GIFs abierto.
pub struct GifPicker {
    pub query: String,
    /// Lo que se buscó por última vez ("" = tendencias).
    pub shown_query: String,
    pub results: Vec<GifItem>,
    pub error: Option<String>,
    pending: Option<Receiver<Result<Vec<GifItem>, String>>>,
}

impl GifPicker {
    /// Abre el selector mostrando las tendencias.
    pub fn open(ctx: &eframe::egui::Context) -> Self {
        let mut p = GifPicker {
            query: String::new(),
            shown_query: String::new(),
            results: Vec::new(),
            error: None,
            pending: None,
        };
        p.search(ctx);
        p
    }

    pub fn loading(&self) -> bool {
        self.pending.is_some()
    }

    /// Busca lo escrito (o las tendencias si está vacío). Cada búsqueda usa una
    /// de las 100 consultas por hora de la clave gratuita: solo se busca al
    /// apretar Enter, no con cada letra.
    pub fn search(&mut self, ctx: &eframe::egui::Context) {
        let query: String = self.query.trim().chars().take(50).collect();
        self.shown_query = query.clone();
        self.error = None;
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(fetch(&query));
            ctx.request_repaint();
        });
    }

    /// Recoge el resultado de la búsqueda en curso, si llegó. Devuelve las
    /// vistas previas anteriores, para liberarlas de la memoria.
    pub fn poll(&mut self) -> Vec<String> {
        let Some(rx) = &self.pending else { return Vec::new() };
        let Ok(result) = rx.try_recv() else { return Vec::new() };
        self.pending = None;
        let old: Vec<String> = self.results.iter().map(|g| g.preview.clone()).collect();
        match result {
            Ok(items) => self.results = items,
            Err(e) => {
                self.results.clear();
                self.error = Some(e);
            }
        }
        old
    }
}

fn fetch(query: &str) -> Result<Vec<GifItem>, String> {
    let key = api_key().ok_or("El buscador de GIFs no está configurado en esta versión (falta la clave de GIPHY).")?;
    let client = client().ok_or("No se pudo preparar la conexión a internet.")?;
    let limit = PAGE.to_string();
    let req = if query.is_empty() {
        client.get("https://api.giphy.com/v1/gifs/trending").query(&[
            ("api_key", key.as_str()),
            ("limit", &limit),
            ("rating", "g"),
        ])
    } else {
        client.get("https://api.giphy.com/v1/gifs/search").query(&[
            ("api_key", key.as_str()),
            ("q", query),
            ("limit", &limit),
            ("rating", "g"),
            ("lang", "es"),
        ])
    };
    let resp = req.send().map_err(|_| "No hay conexión con GIPHY. ¿Esta PC tiene internet?".to_string())?;
    match resp.status().as_u16() {
        200 => {}
        429 => return Err("Se alcanzó el límite de búsquedas de GIPHY de esta hora. Probá de nuevo en un rato.".into()),
        401 | 403 => return Err("GIPHY rechazó la clave del buscador. Avisale a quien publica las versiones.".into()),
        code => return Err(format!("GIPHY respondió con un error ({code}). Probá de nuevo en un rato.")),
    }
    let json: serde_json::Value = resp
        .bytes()
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or("GIPHY mandó una respuesta que no se entiende.")?;
    Ok(parse_items(&json))
}

fn parse_items(json: &serde_json::Value) -> Vec<GifItem> {
    let url = |item: &serde_json::Value, rendition: &str| {
        item["images"][rendition]["url"].as_str().filter(|u| giphy_url(u).is_some()).map(str::to_string)
    };
    json["data"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(GifItem {
                        preview: url(item, "fixed_width_small").or_else(|| url(item, "fixed_width"))?,
                        send: url(item, "downsized").or_else(|| url(item, "fixed_height"))?,
                        title: item["title"].as_str().unwrap_or("").to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconoce_solo_gifs_de_giphy() {
        let ok = "https://media2.giphy.com/media/v1.Y2lk/abc123/giphy.gif?cid=1&rid=giphy.gif&ct=g";
        assert_eq!(giphy_url(ok), Some(ok));
        assert_eq!(giphy_url("  https://i.giphy.com/abc.gif \n"), Some("https://i.giphy.com/abc.gif"));
        assert_eq!(giphy_url("mirá https://media.giphy.com/media/x/giphy.gif"), None);
        assert_eq!(giphy_url("https://media.giphy.com.evil.com/x.gif"), None);
        assert_eq!(giphy_url("http://media.giphy.com/media/x/giphy.gif"), None);
        assert_eq!(giphy_url("https://media.giphy.com/media/x/giphy.mp4"), None);
    }

    #[test]
    fn lee_la_respuesta_de_giphy() {
        let json = serde_json::json!({"data": [
            {"title": "Hola", "images": {
                "fixed_width_small": {"url": "https://media1.giphy.com/media/a/100w.gif?cid=x"},
                "downsized": {"url": "https://media1.giphy.com/media/a/giphy-downsized.gif?cid=x"}}},
            {"title": "Sin versiones", "images": {}},
            {"title": "Ajeno", "images": {
                "fixed_width_small": {"url": "https://otro.sitio/a.gif"},
                "downsized": {"url": "https://otro.sitio/b.gif"}}}
        ]});
        let items = parse_items(&json);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Hola");
        assert!(items[0].send.contains("downsized"));
    }

    /// Contra GIPHY de verdad (gasta una búsqueda): `cargo test -- --ignored giphy_real`.
    #[test]
    #[ignore]
    fn giphy_real_busca_baja_y_anima() {
        let items = fetch("gracias").expect("búsqueda");
        assert!(!items.is_empty());
        let bytes = download(&items[0].send).expect("descarga");
        let frames = crate::images::decode_frames_bytes(&bytes).expect("decodifica");
        println!(
            "{} resultados; el primero pesa {} KB y tiene {} cuadros",
            items.len(),
            bytes.len() / 1024,
            frames.len()
        );
        assert!(frames.len() > 1, "un GIF de GIPHY tiene que ser animado");
    }
}
