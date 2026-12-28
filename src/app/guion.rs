//! Modo guion, para grabar videos de presentación. Solo existe al compilar con
//! `--features video`: la versión que usa la oficina no lo trae.
//!
//! Con `CHATOPC_GUION=<archivo>` la app ignora el mouse y el teclado reales y
//! sigue los pasos del archivo. El reloj de egui avanza 1/30 s por cuadro, así
//! las animaciones salen fluidas aunque guardar cada cuadro lleve más tiempo.
//! Cada cuadro se guarda en `CHATOPC_GUION_SALIDA` (los repetidos, una sola
//! vez), junto con `cuadros.tsv`: posición del puntero, clics y marcas para el
//! montaje final.
//!
//! Pasos, uno por línea (`#` = comentario):
//! - `ventana 1120 630`: tamaño de la ventana, en puntos (se graba a 2,8125 píxeles por punto).
//! - `limpiar`: borra los avisos del chat ("Ana se ha conectado").
//! - `espera 1.5`: segundos sin hacer nada.
//! - `mover 400 300 0.8`: lleva el puntero a (x, y) en puntos, en tantos segundos.
//! - `clic`
//! - `rueda -240`: desplaza la rueda del mouse.
//! - `escribir Hola @Ana`: tipea el texto (`\n` = Shift+Enter).
//! - `tecla Enter` (`Tab`, `Escape`, `ArrowDown`…, con `ctrl+` o `shift+` delante).
//! - `soltar C:\ruta\archivo.pdf`: suelta un archivo sobre la ventana.
//! - `llega general|grupo|dm <autor> [urgente] <texto>`: mensaje de un compañero.
//! - `escribiendo general|grupo|dm <autor>`: "Ana está escribiendo…".
//! - `vota <autor> <opción>`: voto en mi última encuesta.
//! - `reacciona <autor> <emoji>`: reacción a mi último mensaje.
//! - `novedades`: abre la ventana "OPC se actualizó".
//! - `marca <nombre>`: anota el cuadro, para sincronizar el montaje.
//! - `fin`

use super::*;
use eframe::egui::Pos2;
use std::fs::File;
use std::hash::{Hash, Hasher};
use std::io::Write as _;
use std::path::Path;
use std::sync::mpsc::{self, Sender, SyncSender};

const FPS: f64 = 30.0;
/// Píxeles por punto de la grabación.
const PPP: f32 = 2.8125;
/// Velocidad de tipeo, en letras por segundo.
const TYPE_SPEED: f64 = 24.0;

enum Paso {
    Ventana(f32, f32),
    Limpiar,
    Espera(f64),
    Mover(Pos2, f64),
    Clic,
    Rueda(f32),
    Escribir(Vec<char>),
    Tecla(Key, Modifiers),
    Soltar(PathBuf),
    Llega { conv: String, author: u64, urgent: bool, text: String },
    Escribiendo { conv: String, author: u64 },
    Vota(u64, usize),
    Reacciona(u64, String),
    Novedades,
    Marca(String),
    Fin,
}

fn parse(line: &str) -> Option<Paso> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
    let nums: Vec<f64> = rest.split_whitespace().filter_map(|n| n.parse().ok()).collect();
    let paso = match cmd {
        "ventana" => Paso::Ventana(nums[0] as f32, nums[1] as f32),
        "limpiar" => Paso::Limpiar,
        "espera" => Paso::Espera(*nums.first()?),
        "mover" => Paso::Mover(pos2(nums[0] as f32, nums[1] as f32), nums.get(2).copied().unwrap_or(0.6)),
        "clic" => Paso::Clic,
        "rueda" => Paso::Rueda(*nums.first()? as f32),
        "escribir" => Paso::Escribir(rest.replace("\\n", "\n").chars().collect()),
        "tecla" => {
            let mut mods = Modifiers::NONE;
            let mut name = rest.trim();
            while let Some((m, k)) = name.split_once('+') {
                match m {
                    "ctrl" => mods = mods | Modifiers::CTRL,
                    "shift" => mods = mods | Modifiers::SHIFT,
                    _ => {}
                }
                name = k;
            }
            Paso::Tecla(Key::from_name(name)?, mods)
        }
        "soltar" => Paso::Soltar(PathBuf::from(rest.trim())),
        "llega" => {
            let mut it = rest.splitn(3, ' ');
            let conv = it.next()?.to_string();
            let author = it.next()?.parse().ok()?;
            let text = it.next()?.to_string();
            let (urgent, text) = match text.strip_prefix("urgente ") {
                Some(t) => (true, t.to_string()),
                None => (false, text),
            };
            Paso::Llega { conv, author, urgent, text }
        }
        "escribiendo" => {
            let (conv, author) = rest.split_once(' ')?;
            Paso::Escribiendo { conv: conv.into(), author: author.trim().parse().ok()? }
        }
        "vota" => Paso::Vota(nums[0] as u64, nums[1] as usize),
        "reacciona" => {
            let (who, emoji) = rest.split_once(' ')?;
            Paso::Reacciona(who.parse().ok()?, emoji.trim().into())
        }
        "novedades" => Paso::Novedades,
        "marca" => Paso::Marca(rest.trim().into()),
        "fin" => Paso::Fin,
        _ => return None,
    };
    Some(paso)
}

/// Lo que se manda al hilo que guarda los cuadros.
enum Salida {
    Cuadro(u64, Arc<egui::ColorImage>),
    Linea(String),
    Cerrar(Sender<()>),
}

pub(super) struct Guion {
    pasos: Vec<Paso>,
    idx: usize,
    /// Cuadro en que empezó el paso actual.
    desde: u64,
    cuadro: u64,
    puntero: Pos2,
    origen: Pos2,
    boton: bool,
    tecleado: usize,
    salida: SyncSender<Salida>,
    terminado: bool,
}

impl Guion {
    pub(super) fn desde_entorno() -> Option<Guion> {
        let archivo = std::env::var("CHATOPC_GUION").ok()?;
        let dir = PathBuf::from(std::env::var("CHATOPC_GUION_SALIDA").ok()?);
        let texto = std::fs::read_to_string(&archivo).ok()?;
        let pasos = texto.lines().filter_map(parse).collect();
        let _ = std::fs::create_dir_all(&dir);
        // Cola corta: cada cuadro pesa ~22 MB, así que la app espera al hilo que guarda
        // en vez de juntarlos en memoria (el reloj del guion es simulado, no se nota).
        let (tx, rx) = mpsc::sync_channel::<Salida>(6);
        std::thread::spawn(move || guardar(&dir, rx));
        Some(Guion {
            pasos,
            idx: 0,
            desde: 0,
            cuadro: 0,
            puntero: pos2(600.0, 400.0),
            origen: pos2(600.0, 400.0),
            boton: false,
            tecleado: 0,
            salida: tx,
            terminado: false,
        })
    }

    fn t(&self) -> f64 {
        (self.cuadro - self.desde) as f64 / FPS
    }

    fn siguiente(&mut self) {
        self.idx += 1;
        self.desde = self.cuadro;
        self.tecleado = 0;
        self.origen = self.puntero;
    }
}

/// Curva suave de ida y vuelta, como mueve el mouse una persona.
fn suave(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    if x < 0.5 {
        4.0 * x * x * x
    } else {
        1.0 - (-2.0 * x + 2.0).powi(3) / 2.0
    }
}

fn guardar(dir: &Path, rx: mpsc::Receiver<Salida>) {
    let Ok(mut tsv) = File::create(dir.join("cuadros.tsv")) else { return };
    let mut anterior: Option<(u64, String)> = None;
    for s in rx {
        match s {
            Salida::Cuadro(n, img) => {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                img.pixels.hash(&mut h);
                img.size.hash(&mut h);
                let firma = format!("{:x}", h.finish());
                let nombre = match &anterior {
                    Some((_, f)) if *f == firma => None,
                    _ => Some(format!("c{n:05}.png")),
                };
                if let Some(nombre) = &nombre {
                    let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                    let _ = image::save_buffer(
                        dir.join(nombre),
                        &rgba,
                        img.size[0] as u32,
                        img.size[1] as u32,
                        image::ExtendedColorType::Rgba8,
                    );
                    anterior = Some((n, firma));
                }
                let archivo = anterior.as_ref().map(|(m, _)| format!("c{m:05}.png")).unwrap_or_default();
                let _ = writeln!(tsv, "imagen\t{n}\t{archivo}\t{}x{}", img.size[0], img.size[1]);
            }
            Salida::Linea(l) => {
                let _ = writeln!(tsv, "{l}");
            }
            Salida::Cerrar(listo) => {
                let _ = tsv.flush();
                let _ = listo.send(());
                return;
            }
        }
    }
}

impl OfiChat {
    fn conv_de(&self, nombre: &str, autor: u64) -> Conv {
        match nombre {
            "dm" => Conv::dm(self.me, autor),
            // El grupo abierto, o si no el primero.
            "grupo" if self.current.is_group() => self.current.clone(),
            "grupo" => self.store().groups.keys().next().map(|id| Conv::Group(*id)).unwrap_or_else(Conv::general),
            canal => Conv::Channel(canal.into()),
        }
    }

    /// Cambia la entrada real por la del guion. Se llama antes de cada cuadro.
    pub(super) fn guion_entrada(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let Some(mut g) = self.guion.take() else { return };
        // Los cuadros que pidió el cuadro anterior.
        for e in &raw.events {
            if let egui::Event::Screenshot { image, user_data, .. } = e {
                if let Some(n) = user_data.data.as_ref().and_then(|d| d.downcast_ref::<u64>()) {
                    let _ = g.salida.send(Salida::Cuadro(*n, image.clone()));
                }
            }
        }
        raw.events.clear();
        raw.hovered_files.clear();
        raw.dropped_files.clear();
        raw.time = Some(g.cuadro as f64 / FPS);
        raw.predicted_dt = (1.0 / FPS) as f32;
        raw.focused = true;
        raw.modifiers = Modifiers::NONE;

        let mut eventos = Vec::new();
        let mut clic = false;
        while let Some(paso) = g.pasos.get(g.idx) {
            match paso {
                Paso::Ventana(w, h) => {
                    // Se dibuja a 2,8125 píxeles por punto: 1120 puntos ocupan 3150 píxeles,
                    // lo más ancho que Windows deja abrir una ventana. Así los acercamientos
                    // del montaje quedan nítidos. El tamaño se pide unos cuadros después,
                    // cuando el zoom ya rige, porque egui lo convierte con él.
                    let Some(native) = ctx.native_pixels_per_point() else { break };
                    let n = g.tecleado;
                    g.tecleado += 1;
                    if n == 0 {
                        ctx.set_zoom_factor(PPP / native);
                    }
                    if n == 4 {
                        ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(*w, *h)));
                        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(0.0, 0.0)));
                    }
                    if n >= 8 {
                        g.siguiente();
                        continue;
                    }
                    break;
                }
                Paso::Limpiar => {
                    self.notices.clear();
                    g.siguiente();
                }
                Paso::Espera(s) => {
                    if g.t() + 1e-9 < *s {
                        break;
                    }
                    g.siguiente();
                }
                Paso::Mover(a, dur) => {
                    let k = suave(g.t() / dur.max(0.01)) as f32;
                    g.puntero = g.origen + (*a - g.origen) * k;
                    eventos.push(egui::Event::PointerMoved(g.puntero));
                    if g.t() >= *dur {
                        g.siguiente();
                    }
                    break;
                }
                Paso::Clic => {
                    // Apretar en un cuadro y soltar dos después, como un clic real.
                    // Cuadros dentro de este paso (`tecleado` hace de contador).
                    let n = g.tecleado;
                    g.tecleado += 1;
                    if n == 0 || n == 2 {
                        g.boton = n == 0;
                        clic |= n == 0;
                        eventos.push(egui::Event::PointerButton {
                            pos: g.puntero,
                            button: egui::PointerButton::Primary,
                            pressed: g.boton,
                            modifiers: Modifiers::NONE,
                        });
                    }
                    if n >= 4 {
                        g.siguiente();
                        continue;
                    }
                    break;
                }
                Paso::Rueda(dy) => {
                    eventos.push(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: vec2(0.0, *dy),
                        modifiers: Modifiers::NONE,
                    });
                    g.siguiente();
                    break;
                }
                Paso::Escribir(texto) => {
                    let hasta = ((g.t() * TYPE_SPEED) as usize + 1).min(texto.len());
                    for c in texto[g.tecleado..hasta].to_vec() {
                        if c == '\n' {
                            for pressed in [true, false] {
                                eventos.push(egui::Event::Key {
                                    key: Key::Enter,
                                    physical_key: None,
                                    pressed,
                                    repeat: false,
                                    modifiers: Modifiers::SHIFT,
                                });
                            }
                            raw.modifiers = Modifiers::SHIFT;
                        } else {
                            eventos.push(egui::Event::Text(c.to_string()));
                        }
                    }
                    g.tecleado = hasta;
                    if hasta >= texto.len() {
                        g.siguiente();
                    }
                    break;
                }
                Paso::Tecla(key, mods) => {
                    raw.modifiers = *mods;
                    for pressed in [true, false] {
                        eventos.push(egui::Event::Key {
                            key: *key,
                            physical_key: None,
                            pressed,
                            repeat: false,
                            modifiers: *mods,
                        });
                    }
                    g.siguiente();
                    break;
                }
                Paso::Soltar(ruta) => {
                    raw.dropped_files.push(egui::DroppedFile { path: Some(ruta.clone()), ..Default::default() });
                    g.siguiente();
                    break;
                }
                Paso::Llega { conv, author, urgent, text } => {
                    let conv = self.conv_de(conv, *author);
                    let nombre = self.person_name(&self.store(), *author);
                    let mut m = Message::new(conv, *author, &nombre, Body::Texto { text: text.clone() });
                    m.urgent = *urgent;
                    self.store().merge(m);
                    self.typing.values_mut().for_each(|t| {
                        t.remove(author);
                    });
                    g.siguiente();
                }
                Paso::Escribiendo { conv, author } => {
                    let conv = self.conv_de(conv, *author);
                    self.typing.entry(conv).or_default().insert(*author, Instant::now());
                    g.siguiente();
                }
                Paso::Vota(autor, opcion) => {
                    self.ultimo_mio(|m| matches!(m.body, Body::Encuesta { .. }), |m| m.set_vote(*autor, Some(*opcion)));
                    g.siguiente();
                }
                Paso::Reacciona(autor, emoji) => {
                    self.ultimo_mio(|_| true, |m| m.toggle_reaction(*autor, emoji));
                    g.siguiente();
                }
                Paso::Novedades => {
                    // En el video se muestran las novedades de la 0.8.0 (la marca nueva), no los arreglos.
                    self.news = crate::novedades::since("0.7.0", "0.8.0");
                    g.siguiente();
                }
                Paso::Marca(nombre) => {
                    let _ = g.salida.send(Salida::Linea(format!("marca\t{}\t{nombre}", g.cuadro)));
                    g.siguiente();
                }
                Paso::Fin => {
                    if !g.terminado {
                        g.terminado = true;
                        // El último cuadro pedido llega en el próximo: esperar uno más.
                        break;
                    }
                    let (tx, rx) = mpsc::channel();
                    let _ = g.salida.send(Salida::Cerrar(tx));
                    let _ = rx.recv_timeout(Duration::from_secs(60));
                    std::process::exit(0);
                }
            }
        }
        raw.events.push(egui::Event::PointerMoved(g.puntero));
        raw.events.extend(eventos);
        let _ = g.salida.send(Salida::Linea(format!(
            "puntero\t{}\t{:.1}\t{:.1}\t{}",
            g.cuadro,
            g.puntero.x,
            g.puntero.y,
            u8::from(clic)
        )));
        ctx.request_repaint();
        self.guion = Some(g);
    }

    /// Al final de cada cuadro: pedir la captura y anotar qué puntero mostraría Windows.
    pub(super) fn guion_captura(&mut self, ctx: &egui::Context) {
        let Some(cuadro) = self.guion.as_ref().map(|g| g.cuadro) else { return };
        let mut lineas = vec![format!("icono\t{cuadro}\t{:?}", ctx.output(|o| o.cursor_icon))];
        if std::env::var("CHATOPC_GUION_DEPURAR").is_ok() {
            let estado = ctx.input(|i| {
                format!(
                    "{:?} abajo={} clic={}",
                    i.pointer.latest_pos(),
                    i.pointer.primary_down(),
                    i.pointer.primary_clicked()
                )
            });
            let foco = ctx.memory(|m| m.focused());
            lineas.push(format!(
                "depurar\t{cuadro}\t{estado} foco={foco:?} texto={} modal={} pantalla={:?} ppp={}",
                self.input.chars().count(),
                self.modal_open(),
                ctx.screen_rect().size(),
                ctx.pixels_per_point()
            ));
        }
        let Some(g) = &mut self.guion else { return };
        for l in lineas {
            let _ = g.salida.send(Salida::Linea(l));
        }
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::UserData::new(cuadro)));
        g.cuadro += 1;
    }

    /// Aplica un cambio a mi último mensaje que cumpla la condición (como si
    /// llegara la copia de un compañero con su voto o su reacción).
    fn ultimo_mio(&mut self, cumple: impl Fn(&Message) -> bool, cambio: impl FnOnce(&mut Message)) {
        let mut st = self.store();
        let me = self.me;
        let Some(mut m) = st.messages(&self.current).iter().rev().find(|m| m.author == me && cumple(m)).cloned() else {
            return;
        };
        cambio(&mut m);
        st.merge(m);
    }
}
