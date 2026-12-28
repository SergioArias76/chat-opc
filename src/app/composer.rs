//! Caja de escribir: texto, menciones, emojis, GIF y el menú "+".

use super::*;

const EMOJI_COLS: usize = 8;

/// Emojis del selector (los más usados en una oficina).
/// Selector de emojis, por categoría (los más usados en la oficina primero).
const EMOJI_GROUPS: &[(&str, &[&str])] = &[
    (
        "CARAS",
        &[
            "😀", "😄", "😁", "😂", "🤣", "🙂", "😉", "😊", "😍", "🥰", "😘", "😎", "🤓", "🤔", "🤨", "😐", "🙄", "😏",
            "😅", "😬", "😮", "😯", "😲", "🥲", "😢", "😭", "😤", "😡", "🤯", "😱", "🥱", "😴", "🤒", "🤧", "😷", "🥳",
            "🤗", "🤭", "🫡", "😇",
        ],
    ),
    ("GESTOS", &["👍", "👎", "👏", "🙌", "🙏", "🤝", "💪", "👌", "✌️", "🤞", "👋", "🫶", "👀", "🤷", "🙋", "💁"]),
    (
        "OFICINA",
        &[
            "📄", "📑", "📋", "📁", "📂", "🗂️", "📎", "🖇️", "✏️", "🖊️", "📝", "📌", "📍", "📅", "📆", "🗓️", "⏰", "⏳",
            "📞", "☎️", "💻", "🖨️", "📧", "📬", "🔒", "🔑", "⚖️", "🏛️", "☕", "🍕", "🧉", "🥐",
        ],
    ),
    (
        "SÍMBOLOS",
        &[
            "✅", "☑️", "❌", "⚠️", "❗", "❓", "‼️", "💯", "🔴", "🟠", "🟡", "🟢", "🔵", "⭐", "🔥", "✨", "🎉", "🎂",
            "🏆", "❤️", "💙", "💚", "👉", "➡️",
        ],
    ),
];

impl OfiChat {
    pub(super) fn typing_text(&self) -> Option<String> {
        let map = self.typing.get(&self.current)?;
        let st = self.store();
        let names: Vec<String> = map
            .iter()
            .filter(|(_, t)| t.elapsed() < Duration::from_secs(4))
            .map(|(id, _)| self.person_name(&st, *id))
            .collect();
        match names.as_slice() {
            [] => None,
            [a] => Some(format!("{a} está escribiendo…")),
            [a, b] => Some(format!("{a} y {b} están escribiendo…")),
            _ => Some("Varias personas están escribiendo…".into()),
        }
    }

    /// Si el texto termina en "@algo", sugerencias de personas para mencionar.
    pub(super) fn mention_suggestions(&self) -> Option<(usize, Vec<String>)> {
        let at = self.input.rfind('@')?;
        if at > 0 && !self.input[..at].ends_with(char::is_whitespace) {
            return None;
        }
        let frag = self.input[at + 1..].to_lowercase();
        if frag.chars().count() > 20 || frag.contains('\n') {
            return None;
        }
        let me = self.my_name().to_lowercase();
        let matches: Vec<String> = self
            .mention_names
            .iter()
            .filter(|n| n.to_lowercase() != me)
            .filter(|n| {
                let l = n.to_lowercase();
                l.starts_with(&frag) || l.split_whitespace().any(|w| w.starts_with(&frag))
            })
            .take(6)
            .cloned()
            .collect();
        (!matches.is_empty()).then_some((at, matches))
    }

    /// Inserta texto donde está el cursor de la caja de escribir.
    pub(super) fn insert_at_cursor(&mut self, ctx: &egui::Context, text: &str) {
        let id = Id::new(COMPOSER_ID);
        let state = egui::TextEdit::load_state(ctx, id);
        let len = self.input.chars().count();
        let at = state.as_ref().and_then(|s| s.cursor.char_range()).map(|r| r.primary.index.min(len)).unwrap_or(len);
        let byte = self.input.char_indices().nth(at).map(|(b, _)| b).unwrap_or(self.input.len());
        self.input.insert_str(byte, text);
        self.focus_input = true;
        if let Some(mut state) = state {
            let end = egui::text::CCursor::new(at + text.chars().count());
            state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
            state.store(ctx, id);
        }
    }

    pub(super) fn insert_mention(&mut self, ctx: &egui::Context, at: usize, name: &str) {
        self.input.truncate(at);
        self.input.push_str(&format!("@{name} "));
        let text = self.input.clone();
        self.start_edit_input(ctx, text);
    }

    pub(super) fn composer(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        // Línea de "escribiendo…" (altura fija para que nada salte).
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
        if let Some(t) = self.typing_text() {
            ui.painter().text(r.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, t, font(12.0), TEXT_WEAK);
        }

        // Canal de solo lectura
        if !self.core.can_post(&self.current) {
            let admins: Vec<String> = {
                let st = self.store();
                let id = match &self.current {
                    Conv::Channel(id) => id.clone(),
                    Conv::Dm(..) | Conv::Group(_) => String::new(),
                };
                st.channel_meta(&id).admins.iter().map(|a| self.person_name(&st, *a)).collect()
            };
            Frame::new()
                .fill(INPUT)
                .stroke(Stroke::new(1.0_f32, BORDER))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(16, 14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(format!("🔒  En este canal solo pueden publicar: {}", admins.join(", ")))
                            .font(font(13.5))
                            .color(TEXT_DIM),
                    );
                });
            return;
        }

        // Respondiendo / editando
        let mut cancel = false;
        let bar = match &self.compose {
            Compose::Normal if self.urgent_next => Some((
                "⚠  Aviso urgente".to_string(),
                "Le aparece en pantalla a cada uno hasta que lo marque leído · vas a ver quién lo leyó".to_string(),
                DANGER,
            )),
            Compose::Normal => None,
            Compose::Reply(r) => {
                Some((format!("↩  Respondiendo a {}", r.author_name), r.preview.clone(), ACCENT_HOVER))
            }
            Compose::Edit(..) => {
                Some(("✏  Editando tu mensaje".to_string(), "Enter guarda · Esc cancela".to_string(), AMBER))
            }
        };
        if let Some((head, sub, color)) = bar {
            Frame::new()
                .fill(SURFACE)
                .corner_radius(CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 })
                .inner_margin(Margin::symmetric(12, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.set_max_width(ui.available_width() - 40.0);
                            ui.label(RichText::new(head).font(font_bold(12.5)).color(color));
                            ui.add(egui::Label::new(RichText::new(sub).font(font(12.5)).color(TEXT_WEAK)).truncate());
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon_button(ui, "✕", "Cancelar (Esc)", false).clicked() {
                                cancel = true;
                            }
                        });
                    });
                });
        }
        if cancel && self.urgent_next && matches!(self.compose, Compose::Normal) {
            self.urgent_next = false;
            cancel = false;
        }
        if cancel
            || (!matches!(self.compose, Compose::Normal)
                && !self.modal_open()
                && ui.input(|i| i.key_pressed(Key::Escape)))
        {
            self.cancel_compose();
        }

        // Sugerencias de @menciones
        let mut mentioning = false;
        if let Some((at, names)) = self.mention_suggestions() {
            let tab = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab));
            if tab {
                self.insert_mention(&ctx, at, &names[0]);
            } else {
                mentioning = true;
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Mencionar:").font(font(12.0)).color(TEXT_WEAK));
                    for (i, n) in names.iter().enumerate() {
                        let text = if i == 0 { format!("@{n}  ⇥") } else { format!("@{n}") };
                        let b = egui::Button::new(RichText::new(text).font(font(13.0)).color(name_color(n)))
                            .fill(SURFACE_HI)
                            .corner_radius(CornerRadius::same(12));
                        if ui.add(b).clicked() {
                            self.insert_mention(&ctx, at, n);
                        }
                    }
                });
                ui.add_space(4.0);
            }
        }

        let title = {
            let st = self.store();
            self.conv_title(&st, &self.current)
        };
        let hint = match self.current {
            Conv::Channel(_) => format!("Escribí en {title}…"),
            Conv::Dm(..) => format!("Mensaje privado para {title}…"),
            Conv::Group(_) => format!("Escribí en el grupo {title}…"),
        };
        let editing = matches!(self.compose, Compose::Edit(..));

        Frame::new()
            .fill(INPUT)
            .stroke(Stroke::new(
                1.0_f32,
                if editing {
                    AMBER.gamma_multiply(0.6)
                } else if self.urgent_next {
                    DANGER.gamma_multiply(0.7)
                } else {
                    BORDER
                },
            ))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin { left: 6, right: 6, top: 6, bottom: 6 })
            .show(ui, |ui| {
                // `horizontal` crece solo lo que necesita su contenido: con `with_layout`
                // centrado la fila ocupaba todo el alto del panel y nunca volvía a achicarse.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    // "+" a la izquierda con lo que se usa de vez en cuando; emoji y GIF
                    // a mano junto a Enviar (como Teams, Slack o WhatsApp).
                    let plus = icon_button(ui, "+", "Adjuntar, encuesta, programar o aviso urgente", self.urgent_next);
                    let plus_id = Id::new("menu-mas");
                    if plus.clicked() {
                        ui.memory_mut(|m| m.toggle_popup(plus_id));
                    }
                    let mut choice = None;
                    egui::popup_above_or_below_widget(
                        ui,
                        plus_id,
                        &plus,
                        egui::AboveOrBelow::Above,
                        egui::PopupCloseBehavior::CloseOnClick,
                        |ui| {
                            ui.set_width(250.0);
                            ui.spacing_mut().item_spacing.y = 2.0;
                            if menu_item(ui, Icon::Clip, "Adjuntar archivos", TEXT_DIM).clicked() {
                                choice = Some(0);
                            }
                            if menu_item(ui, Icon::Poll, "Crear una encuesta", TEXT_DIM).clicked() {
                                choice = Some(1);
                            }
                            if menu_item(ui, Icon::Clock, "Programar un mensaje", TEXT_DIM).clicked() {
                                choice = Some(2);
                            }
                            if !matches!(self.current, Conv::Dm(..)) {
                                ui.separator();
                                let text = if self.urgent_next {
                                    "Ya no es aviso urgente"
                                } else {
                                    "Enviar como aviso urgente"
                                };
                                if menu_item(ui, Icon::Alert, text, DANGER).clicked() {
                                    choice = Some(3);
                                }
                            }
                        },
                    );
                    match choice {
                        Some(0) => {
                            if let Some(files) =
                                rfd::FileDialog::new().set_title("Elegí los archivos a enviar").pick_files()
                            {
                                self.core.send_files(&self.current, files);
                            }
                        }
                        Some(1) => {
                            self.poll =
                                Some(PollDraft { question: String::new(), options: vec![String::new(), String::new()] })
                        }
                        Some(2) => {
                            let text = self.input.trim().to_string();
                            self.reminder =
                                Some(self.reminder_for(ReminderKind::Mensaje, self.current.clone(), None, text));
                        }
                        Some(3) => {
                            self.urgent_next = !self.urgent_next;
                            self.focus_input = true;
                        }
                        _ => {}
                    }
                    ui.add_space(6.0);

                    let id = Id::new(COMPOSER_ID);
                    let had_focus = ui.memory(|m| m.has_focus(id));
                    let enter =
                        had_focus && ui.input_mut(|i| !i.modifiers.shift && i.consume_key(Modifiers::NONE, Key::Enter));
                    let text_w = ui.available_width() - 46.0 - 2.0 * 36.0 - 4.0;
                    // Espacio propio de hasta COMPOSER_MAX_H: la caja crece con el texto y,
                    // como el área se ajusta a su contenido, vuelve a achicarse al vaciarla.
                    let resp = ui
                        .allocate_ui_with_layout(vec2(text_w, COMPOSER_MAX_H), Layout::top_down(Align::Min), |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("composer-scroll")
                                .max_height(COMPOSER_MAX_H)
                                .min_scrolled_height(0.0)
                                .max_width(text_w)
                                // Sin stick_to_bottom: el TextEdit ya desplaza el área para
                                // seguir al cursor, y "pegarse al final" pisaba ese
                                // desplazamiento al subir con las flechas.
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::TextEdit::multiline(&mut self.input)
                                            .id(id)
                                            .frame(false)
                                            .desired_rows(1)
                                            // Con sugerencias a la vista, Tab completa la mención:
                                            // la caja se queda con el foco. Si no, egui lo pasa al
                                            // botón siguiente y lo que se escribe después se pierde.
                                            .lock_focus(mentioning)
                                            .font(font(14.5))
                                            .hint_text(RichText::new(hint).color(TEXT_WEAK))
                                            .margin(Margin::symmetric(0, 8))
                                            .desired_width(text_w),
                                    )
                                })
                                .inner
                        })
                        .inner;
                    if resp.changed() && !self.input.trim().is_empty() {
                        self.send_typing();
                    }
                    if self.focus_input && !self.modal_open() {
                        resp.request_focus();
                        self.focus_input = false;
                    }

                    let emoji = icon_button(ui, "🙂", "Emojis", false);
                    let emoji_id = Id::new("selector-emojis");
                    if emoji.clicked() {
                        ui.memory_mut(|m| m.toggle_popup(emoji_id));
                    }
                    let mut picked = None;
                    egui::popup_above_or_below_widget(
                        ui,
                        emoji_id,
                        &emoji,
                        egui::AboveOrBelow::Above,
                        egui::PopupCloseBehavior::CloseOnClickOutside,
                        |ui| {
                            ui.set_width(EMOJI_COLS as f32 * 38.0 + 10.0);
                            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                                for (title, list) in EMOJI_GROUPS {
                                    ui.add_space(4.0);
                                    ui.label(RichText::new(*title).font(font_bold(11.0)).color(TEXT_WEAK));
                                    ui.add_space(2.0);
                                    egui::Grid::new(("emojis", *title)).spacing(vec2(2.0, 2.0)).show(ui, |ui| {
                                        for (i, e) in list.iter().enumerate() {
                                            let (r, resp) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
                                            if resp.hovered() {
                                                ui.painter().rect_filled(r, CornerRadius::same(8), SURFACE_HI);
                                            }
                                            let side = if resp.hovered() { 30.0 } else { 26.0 };
                                            if !crate::emoji::paint(
                                                ui.painter(),
                                                egui::Rect::from_center_size(r.center(), Vec2::splat(side)),
                                                e,
                                            ) {
                                                ui.painter().text(
                                                    r.center(),
                                                    Align2::CENTER_CENTER,
                                                    *e,
                                                    font(20.0),
                                                    TEXT,
                                                );
                                            }
                                            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                                picked = Some(*e);
                                            }
                                            if (i + 1) % EMOJI_COLS == 0 {
                                                ui.end_row();
                                            }
                                        }
                                    });
                                }
                            });
                        },
                    );
                    if let Some(e) = picked {
                        self.insert_at_cursor(ui.ctx(), e);
                        ui.memory_mut(|m| m.close_popup());
                    }
                    if icon_button(ui, "GIF", "Buscar un GIF en GIPHY", false).clicked() {
                        self.gif = Some(GifPicker::open(ui.ctx()));
                    }
                    ui.add_space(4.0);
                    let (r, btn) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::click());
                    let active = !self.input.trim().is_empty();
                    let base = if editing { AMBER } else { ACCENT };
                    let fill = match (active, btn.hovered()) {
                        (true, true) => base.gamma_multiply(1.15),
                        (true, false) => base,
                        _ => SURFACE_HI,
                    };
                    let p = ui.painter();
                    p.rect_filled(r, CornerRadius::same(10), fill);
                    let c = r.center();
                    let fg = if active { ON_ACCENT } else { TEXT_WEAK };
                    let icon = if editing { Icon::Check } else { Icon::Send };
                    icons::paint(p, c + vec2(-1.0, 1.0), 19.0, icon, fg);
                    let tip = if editing { "Guardar (Enter)" } else { "Enviar (Enter)" };
                    let btn = btn.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip);
                    if btn.clicked() || enter {
                        self.send_text();
                        self.focus_input = true;
                    }
                });
            });
    }
}
