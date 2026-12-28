//! Texto de los mensajes: links, rutas de red, números de expediente o de
//! licitación, menciones, *negrita*, `código` y bloques ``` de código.
//!
//! El análisis es puro (se prueba sin interfaz); el dibujo usa egui.

use crate::theme::*;
use eframe::egui::{self, Color32, CornerRadius, Frame, Margin, RichText, Sense};
use regex::Regex;
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq)]
pub enum Span {
    Text(String),
    Bold(String),
    Code(String),
    /// (texto mostrado, dirección que se abre)
    Link(String, String),
    /// Carpeta o archivo de la red (\\servidor\carpeta).
    Path(String),
    /// Número de expediente, licitación, contratación…
    Ref(String),
    Mention(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    /// Una línea del mensaje (vacía = renglón en blanco).
    Line(Vec<Span>),
    Code(String),
}

fn pattern() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(concat!(
            r"(?P<url>(?:https?://|www\.)[^\s<>]+)",
            r"|(?P<unc>\\\\[A-Za-z0-9._$-]+\\[^\s<>|]*)",
            // Expedientes del sistema GDE: EX-2026-01234567- -GDEMZA-DGCYC#MHEP
            r"|(?P<gde>\bEX-\d{4}-\d{5,10}(?:-(?:\s?-)?[A-Z]{2,12}(?:-[A-Z0-9#]{2,24})?)?)",
            // Expte. 1234/2026, Licitación Pública N° 45/2026, CD 12/26, OC 300-2026…
            r"|(?P<ref>(?i:\b(?:expte|expediente|exp|licitaci[oó]n\s+p[uú]blica|licitaci[oó]n\s+privada|licitaci[oó]n",
            r"|contrataci[oó]n\s+directa|concurso\s+de\s+precios|orden\s+de\s+compra|lpu|lpr|lp|cd|oc)\.?\s*",
            r"(?:n(?:[°º]|ro\.?|o\.?)?\s*)?\d{1,7}\s*[/-]\s*\d{2,4}))",
            r"|`(?P<code>[^`\n]{1,300})`",
            r"|\*(?P<bold>[^*\s](?:[^*\n]{0,300}[^*\s])?)\*",
        ))
        .expect("expresión válida")
    })
}

/// Quita la puntuación que suele quedar pegada al final de un link.
fn trim_url(url: &str) -> &str {
    let mut end = url.len();
    loop {
        let s = &url[..end];
        let Some(c) = s.chars().last() else { break };
        let unbalanced = c == ')' && s.matches('(').count() < s.matches(')').count();
        if matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '"' | '\'' | '»') || unbalanced {
            end -= c.len_utf8();
        } else {
            break;
        }
    }
    &url[..end]
}

fn inline(line: &str, names: &[String]) -> Vec<Span> {
    let mut out = Vec::new();
    let mut last = 0;
    for caps in pattern().captures_iter(line) {
        let whole = caps.get(0).expect("siempre hay coincidencia");
        let mut end = whole.end();
        let span = if let Some(u) = caps.name("url") {
            let shown = trim_url(u.as_str());
            end = u.start() + shown.len();
            let target = if shown.starts_with("www.") { format!("https://{shown}") } else { shown.to_string() };
            Span::Link(shown.to_string(), target)
        } else if let Some(p) = caps.name("unc") {
            let shown = trim_url(p.as_str());
            end = p.start() + shown.len();
            Span::Path(shown.to_string())
        } else if let Some(r) = caps.name("gde").or_else(|| caps.name("ref")) {
            Span::Ref(r.as_str().trim().to_string())
        } else if let Some(c) = caps.name("code") {
            Span::Code(c.as_str().to_string())
        } else if let Some(b) = caps.name("bold") {
            Span::Bold(b.as_str().to_string())
        } else {
            continue;
        };
        if whole.start() > last {
            out.extend(mentions(&line[last..whole.start()], names));
        }
        out.push(span);
        last = end;
    }
    if last < line.len() {
        out.extend(mentions(&line[last..], names));
    }
    out
}

/// Separa las @menciones de personas conocidas (los nombres pueden tener espacios).
fn mentions(text: &str, names: &[String]) -> Vec<Span> {
    let mut out = Vec::new();
    let mut plain_start = 0;
    let mut i = 0;
    let bytes = text.as_bytes();
    while i < text.len() {
        if bytes[i] == b'@' && (i == 0 || text[..i].ends_with(char::is_whitespace)) {
            let rest = &text[i + 1..];
            let hit = names
                .iter()
                .filter(|n| !n.is_empty())
                .filter_map(|n| {
                    let len = rest.char_indices().nth(n.chars().count()).map(|(b, _)| b).unwrap_or(rest.len());
                    let cand = &rest[..len];
                    let boundary = rest[len..].chars().next().is_none_or(|c| !c.is_alphanumeric());
                    (cand.to_lowercase() == n.to_lowercase() && boundary).then_some(len)
                })
                .max();
            if let Some(len) = hit {
                if i > plain_start {
                    out.push(Span::Text(text[plain_start..i].to_string()));
                }
                out.push(Span::Mention(text[i..i + 1 + len].to_string()));
                i += 1 + len;
                plain_start = i;
                continue;
            }
        }
        i += text[i..].chars().next().map_or(1, char::len_utf8);
    }
    if plain_start < text.len() {
        out.push(Span::Text(text[plain_start..].to_string()));
    }
    out
}

pub fn parse(text: &str, names: &[String]) -> Vec<Block> {
    let mut blocks = Vec::new();
    for (i, part) in text.split("```").enumerate() {
        let is_code = i % 2 == 1 && text.matches("```").count() > i;
        if is_code {
            let code = part.strip_prefix('\n').unwrap_or(part).trim_end_matches('\n');
            blocks.push(Block::Code(code.to_string()));
        } else {
            let part = if i > 0 { part.strip_prefix('\n').unwrap_or(part) } else { part };
            // El salto justo antes de un bloque de código no es un renglón más.
            let part = if text.matches("```").count() > i { part.strip_suffix('\n').unwrap_or(part) } else { part };
            if part.is_empty() && i > 0 {
                continue;
            }
            for line in part.split('\n') {
                blocks.push(Block::Line(inline(line, names)));
            }
        }
    }
    // Sin renglones vacíos sobrantes al principio o al final.
    while matches!(blocks.last(), Some(Block::Line(l)) if l.is_empty()) {
        blocks.pop();
    }
    blocks
}

/// ¿Tiene algo más que texto plano? (si no, se dibuja con un solo Label).
pub fn is_plain(blocks: &[Block]) -> bool {
    blocks.iter().all(|b| matches!(b, Block::Line(spans) if spans.iter().all(|s| matches!(s, Span::Text(_)))))
}

pub enum RichAction {
    /// Se copió algo (para avisar en pantalla).
    Copied(String),
    Search(String),
}

pub struct Look {
    pub size: f32,
    pub color: Color32,
    pub mine: bool,
}

/// Texto con los emojis a color, en línea con las palabras.
fn text_with_emoji(ui: &mut egui::Ui, t: &str, f: egui::FontId, look: &Look) {
    for piece in crate::emoji::split(t) {
        match piece {
            crate::emoji::Piece::Text(s) => {
                ui.add(egui::Label::new(RichText::new(s).font(f.clone()).color(look.color)));
            }
            crate::emoji::Piece::Emoji(g) => {
                crate::emoji::widget(ui, g, look.size);
            }
        }
    }
}

/// Dibuja el mensaje. Los clics en links y rutas se resuelven acá mismo.
pub fn show(ui: &mut egui::Ui, blocks: &[Block], look: &Look, action: &mut Option<RichAction>) {
    let link_color = ACCENT_HOVER;
    // Números de expediente y licitaciones: pastilla oscura con el dato en celeste claro.
    let ref_bg = if look.mine { Color32::from_black_alpha(70) } else { SURFACE_HI };
    let code_bg = if look.mine { Color32::from_black_alpha(50) } else { Color32::from_black_alpha(70) };
    let mono = egui::FontId::monospace(look.size - 1.0);
    ui.spacing_mut().item_spacing.y = 2.0;
    for block in blocks {
        match block {
            Block::Line(spans) if spans.is_empty() => {
                ui.add_space(look.size * 0.6);
            }
            Block::Line(spans) => {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for span in spans {
                        match span {
                            Span::Text(t) => text_with_emoji(ui, t, font(look.size), look),
                            Span::Bold(t) => text_with_emoji(ui, t, font_bold(look.size), look),
                            Span::Mention(t) => {
                                let c = if look.mine { ACCENT_HOVER } else { AMBER };
                                ui.add(egui::Label::new(RichText::new(t).font(font_bold(look.size)).color(c)));
                            }
                            Span::Code(t) => {
                                ui.add(egui::Label::new(
                                    RichText::new(t).font(mono.clone()).color(look.color).background_color(code_bg),
                                ));
                            }
                            Span::Link(shown, target) => {
                                let r = ui
                                    .add(
                                        egui::Label::new(
                                            RichText::new(shown).font(font(look.size)).color(link_color).underline(),
                                        )
                                        .sense(Sense::click()),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(target);
                                if r.clicked() {
                                    ui.ctx().open_url(egui::OpenUrl::new_tab(target));
                                }
                                r.context_menu(|ui| {
                                    if ui.button("Copiar dirección").clicked() {
                                        crate::platform::copy_text(target);
                                        *action = Some(RichAction::Copied(target.clone()));
                                        ui.close_menu();
                                    }
                                });
                            }
                            Span::Path(p) => {
                                let r = ui
                                    .add(
                                        egui::Label::new(
                                            RichText::new(p).font(font(look.size)).color(link_color).underline(),
                                        )
                                        .sense(Sense::click()),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text("Abrir en el Explorador");
                                if r.clicked() {
                                    crate::platform::open_file(std::path::Path::new(p));
                                }
                                r.context_menu(|ui| {
                                    if ui.button("Copiar ruta").clicked() {
                                        crate::platform::copy_text(p);
                                        *action = Some(RichAction::Copied(p.clone()));
                                        ui.close_menu();
                                    }
                                });
                            }
                            Span::Ref(t) => {
                                let r = ui
                                    .add(
                                        egui::Label::new(
                                            RichText::new(format!(" {t} "))
                                                .font(font_mono(look.size - 1.5))
                                                .color(ACCENT_HOVER)
                                                .background_color(ref_bg),
                                        )
                                        .sense(Sense::click()),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text("Clic: copiar · Clic derecho: buscar en el chat");
                                if r.clicked() {
                                    crate::platform::copy_text(t);
                                    *action = Some(RichAction::Copied(t.clone()));
                                }
                                r.context_menu(|ui| {
                                    if ui.button("Copiar").clicked() {
                                        crate::platform::copy_text(t);
                                        *action = Some(RichAction::Copied(t.clone()));
                                        ui.close_menu();
                                    }
                                    if ui.button("Buscar en el chat").clicked() {
                                        *action = Some(RichAction::Search(t.clone()));
                                        ui.close_menu();
                                    }
                                });
                            }
                        }
                    }
                });
            }
            Block::Code(code) => {
                Frame::new().fill(code_bg).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(8)).show(
                    ui,
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.add(egui::Label::new(RichText::new(code).font(mono.clone()).color(look.color)).wrap());
                        });
                        let copy = ui
                            .add(
                                egui::Button::new(RichText::new("Copiar").font(font(11.5)).color(look.color))
                                    .small()
                                    .fill(Color32::TRANSPARENT),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if copy.clicked() {
                            crate::platform::copy_text(code);
                            *action = Some(RichAction::Copied("el bloque de código".into()));
                        }
                    },
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spans(text: &str) -> Vec<Span> {
        match parse(text, &["Sergio Arias".to_string(), "Ana".to_string()]).remove(0) {
            Block::Line(s) => s,
            Block::Code(_) => panic!("se esperaba una línea"),
        }
    }

    #[test]
    fn reconoce_links_sin_la_puntuacion_final() {
        assert_eq!(
            spans("Mirá https://compras.gob.ar/pliego?id=4. Gracias"),
            vec![
                Span::Text("Mirá ".into()),
                Span::Link("https://compras.gob.ar/pliego?id=4".into(), "https://compras.gob.ar/pliego?id=4".into()),
                Span::Text(". Gracias".into()),
            ]
        );
        assert_eq!(
            spans("(ver www.ejemplo.com)")[1],
            Span::Link("www.ejemplo.com".into(), "https://www.ejemplo.com".into())
        );
    }

    #[test]
    fn reconoce_expedientes_y_licitaciones() {
        let s =
            spans("Expte. 1234/2026 y la Licitación Pública N° 45/2026, también EX-2026-01234567- -GDEMZA-DGCYC#MHEP");
        let refs: Vec<&Span> = s.iter().filter(|x| matches!(x, Span::Ref(_))).collect();
        assert_eq!(
            refs,
            vec![
                &Span::Ref("Expte. 1234/2026".into()),
                &Span::Ref("Licitación Pública N° 45/2026".into()),
                &Span::Ref("EX-2026-01234567- -GDEMZA-DGCYC#MHEP".into()),
            ]
        );
        assert!(spans("CD 12/26").contains(&Span::Ref("CD 12/26".into())));
        // Una fecha suelta no es un expediente.
        assert!(spans("nos vemos el 12/26").iter().all(|x| !matches!(x, Span::Ref(_))));
        let s = spans("ver EX-2026-01234567-GDEMZA.");
        assert!(s.contains(&Span::Ref("EX-2026-01234567-GDEMZA".into())), "{s:?}");
    }

    #[test]
    fn negrita_codigo_menciones_y_rutas() {
        let s = spans("@sergio arias el *viernes* corre `cargo build` en \\\\servidor\\compras\\2026");
        assert_eq!(s[0], Span::Mention("@sergio arias".into()));
        assert!(s.contains(&Span::Bold("viernes".into())));
        assert!(s.contains(&Span::Code("cargo build".into())));
        assert!(s.contains(&Span::Path("\\\\servidor\\compras\\2026".into())));
        // Un @ suelto o de un correo no es mención.
        assert!(spans("escribí a compras@ana.gob").iter().all(|x| !matches!(x, Span::Mention(_))));
    }

    #[test]
    fn bloques_de_codigo_y_texto_plano() {
        let b = parse("Probá esto:\n```\nSELECT *\nFROM ofertas\n```\nListo", &[]);
        assert_eq!(b.len(), 3);
        assert_eq!(b[1], Block::Code("SELECT *\nFROM ofertas".into()));
        assert!(is_plain(&parse("hola\ncómo va", &[])));
        assert!(!is_plain(&parse("hola *che*", &[])));
    }
}
