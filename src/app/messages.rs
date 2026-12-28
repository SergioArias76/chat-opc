//! Lista de mensajes: globos, archivos, encuestas y la barra de acciones.

use super::*;

/// El mensaje que se está dibujando y cómo se ve su globo.
#[derive(Clone, Copy)]
pub(super) struct Bubble<'a> {
    pub st: &'a Store,
    pub m: &'a Message,
    /// Lo escribí yo: globo celeste a la derecha.
    pub mine: bool,
    /// Color del texto dentro del globo.
    pub ink: Color32,
}

impl Bubble<'_> {
    /// Color de lo secundario (detalles, tamaños) dentro del globo.
    fn weak(&self) -> Color32 {
        if self.mine {
            ACCENT_HOVER
        } else {
            TEXT_WEAK
        }
    }
}

impl OfiChat {
    pub(super) fn messages(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let store = self.core.store.clone();
        let st = store.lock().unwrap();
        let msgs = st.messages(&self.current);

        // Si hay que saltar a un mensaje antiguo, mostrar lo suficiente.
        if let Some((id, since, _)) = self.jump {
            if since.elapsed() > Duration::from_millis(2500) {
                self.jump = None;
            } else if let Some(pos) = msgs.iter().position(|m| m.id == id) {
                self.show_count = self.show_count.max(msgs.len() - pos + 10);
            }
        }
        let marker = self.unread_marker.as_ref().filter(|(c, ..)| *c == self.current).map(|(_, ts, done)| (*ts, *done));
        if let Some((ts, _)) = marker {
            if let Some(pos) = msgs.iter().position(|m| m.ts > ts) {
                self.show_count = self.show_count.max(msgs.len() - pos + 5);
            }
        }
        let start = msgs.len().saturating_sub(self.show_count);
        let notices: Vec<(i64, String)> = self.notices.get(&self.current).cloned().unwrap_or_default();
        let title = self.conv_title(&st, &self.current);
        let mut actions = Vec::new();
        let mut scrolled_to_marker = false;

        egui::ScrollArea::vertical()
            .id_salt(self.current.key())
            .auto_shrink([false, false])
            .stick_to_bottom(self.jump.is_none())
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.add_space(10.0);
                if start > 0 {
                    ui.vertical_centered(|ui| {
                        if quiet_button(ui, &format!("Ver mensajes anteriores ({start})")).clicked() {
                            self.show_count += PAGE;
                        }
                    });
                }
                if msgs.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(60.0);
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(72.0), Sense::hover());
                        match &self.current {
                            Conv::Channel(_) => {
                                ui.painter().rect_filled(r, CornerRadius::same(20), SURFACE_HI);
                                icons::paint(ui.painter(), r.center(), 36.0, Icon::Hash, TEXT_DIM);
                                ui.add_space(10.0);
                                ui.label(
                                    RichText::new(format!("Este es el comienzo de {title}")).font(font_bold(20.0)),
                                );
                                ui.label(
                                    RichText::new("Todo lo que se escriba acá lo ve toda la oficina.").color(TEXT_WEAK),
                                );
                            }
                            Conv::Dm(..) => {
                                paint_avatar(
                                    ui.painter(),
                                    r.center(),
                                    36.0,
                                    self.current.other(self.me).unwrap_or(0),
                                    &title,
                                    false,
                                );
                                ui.add_space(10.0);
                                ui.label(RichText::new(&title).font(font_bold(20.0)));
                                ui.label(RichText::new("Esta es su conversación privada. ¡Saludá!").color(TEXT_WEAK));
                            }
                            Conv::Group(_) => {
                                ui.painter().rect_filled(r, CornerRadius::same(36), VIOLET.gamma_multiply(0.35));
                                icons::paint(ui.painter(), r.center(), 36.0, Icon::Users, TEXT);
                                ui.add_space(10.0);
                                ui.label(
                                    RichText::new(format!("Este es el comienzo del grupo {title}"))
                                        .font(font_bold(20.0)),
                                );
                                ui.label(
                                    RichText::new("Solo lo ven sus integrantes. Con ⚙ arriba podés sumar gente.")
                                        .color(TEXT_WEAK),
                                );
                            }
                        }
                        ui.add_space(20.0);
                    });
                }

                // Mezcla mensajes y avisos por orden de hora.
                let mut ni = notices.iter().filter(|(ts, _)| msgs.get(start).is_none_or(|m| *ts >= m.ts)).peekable();
                let mut prev: Option<&Message> = None;
                let mut last_day = None;
                let mut line_drawn = false;
                for m in &msgs[start..] {
                    while let Some((_, text)) = ni.next_if(|(ts, _)| *ts <= m.ts) {
                        draw_notice(ui, text);
                    }
                    let day = day_key(m.ts);
                    let new_day = last_day != Some(day);
                    if new_day {
                        draw_day_separator(ui, &day_label(m.ts));
                        last_day = Some(day);
                    }
                    let mut first = new_day || prev.is_none_or(|p| p.author != m.author || m.ts - p.ts > 5 * 60 * 1000);
                    if let Some((ts, done)) = marker {
                        if !line_drawn && m.ts > ts && m.author != self.me {
                            let r = draw_unread_line(ui);
                            if !done {
                                ui.scroll_to_rect(r, Some(Align::TOP));
                                scrolled_to_marker = true;
                            }
                            line_drawn = true;
                            first = true;
                        }
                    }
                    self.draw_message(ctx, ui, &st, m, first, &mut actions);
                    prev = Some(m);
                }
                for (_, text) in ni {
                    draw_notice(ui, text);
                }
                ui.add_space(14.0);
            });

        // Zona para soltar archivos
        if ui.ctx().input(|i| !i.raw.hovered_files.is_empty()) {
            let rect = ui.max_rect().expand(20.0);
            let p = ui.ctx().layer_painter(egui::LayerId::new(Order::Foreground, Id::new("drop-zone")));
            p.rect_filled(rect, CornerRadius::ZERO, BG.gamma_multiply(0.92));
            let inner = rect.shrink(30.0);
            p.rect_stroke(inner, CornerRadius::same(16), Stroke::new(2.0_f32, ACCENT), egui::StrokeKind::Inside);
            p.text(
                inner.center() - vec2(0.0, 14.0),
                Align2::CENTER_CENTER,
                "Soltá los archivos para enviarlos",
                font_bold(22.0),
                TEXT,
            );
            p.text(inner.center() + vec2(0.0, 18.0), Align2::CENTER_CENTER, format!("a {title}"), font(15.0), TEXT_DIM);
        }

        drop(st);
        if scrolled_to_marker {
            if let Some(m) = &mut self.unread_marker {
                m.2 = true;
            }
        }
        for a in actions {
            self.apply(ctx, a);
        }
    }

    pub(super) fn draw_message(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        st: &Store,
        m: &Message,
        first: bool,
        actions: &mut Vec<Action>,
    ) {
        let mine = m.author == self.me;
        let full = ui.available_width();
        let max_w = (full - GUTTER - 30.0).min(full * 0.72).clamp(220.0, 560.0);
        let mention = !mine && m.mentions(&st.cfg.name);
        let deleted = m.deleted.v;
        let mut avatar_top = None;

        if first {
            ui.add_space(10.0);
            let (row, _) = ui.allocate_exact_size(vec2(full, 18.0), Sense::hover());
            let p = ui.painter();
            if mine {
                p.text(row.right_center(), Align2::RIGHT_CENTER, time_label(m.ts), font_mono(11.5), TEXT_WEAK);
            } else {
                let name = p.layout_no_wrap(m.author_name.clone(), font_bold(13.5), name_color(&m.author_name));
                let name_w = name.size().x;
                p.galley(pos2(row.left() + GUTTER, row.center().y - name.size().y / 2.0), name, TEXT);
                p.text(
                    pos2(row.left() + GUTTER + name_w + 8.0, row.center().y),
                    Align2::LEFT_CENTER,
                    time_label(m.ts),
                    font_mono(11.5),
                    TEXT_WEAK,
                );
                avatar_top = Some(row.top());
            }
        }

        let highlighted = matches!(self.jump, Some((id, _, _)) if id == m.id);
        // Solo emojis (1 a 3): grandes y sin globo, como en WhatsApp.
        let jumbo = !deleted && !m.urgent && m.text().is_some_and(|t| crate::emoji::jumbo_count(t).is_some());
        let (fill, text_color) = if deleted || jumbo {
            (Color32::TRANSPARENT, if deleted { TEXT_WEAK } else { TEXT })
        } else if mine {
            (OWN, TEXT)
        } else if mention {
            (MENTION_BG, TEXT)
        } else {
            (SURFACE, TEXT)
        };
        let bubble_ctx = Bubble { st, m, mine, ink: text_color };
        let mut cr = CornerRadius::same(14);
        // Esquina chica (radio-chico) del lado del autor, junto a su nombre:
        // la punta del globo, como en el símbolo de OPC.
        if first {
            if mine {
                cr.ne = 6;
            } else {
                cr.nw = 6;
            }
        }
        let ticks = mine && !deleted && matches!(m.conv, Conv::Dm(..));
        let mut margin = Margin::symmetric(13, 8);
        if ticks {
            margin.bottom = 20;
        }
        let stroke = if highlighted {
            Stroke::new(2.0_f32, AMBER)
        } else if m.urgent && !deleted {
            Stroke::new(2.0_f32, DANGER)
        } else if deleted {
            Stroke::new(1.0_f32, BORDER)
        } else if mention {
            Stroke::new(1.0_f32, AMBER.gamma_multiply(0.5))
        } else {
            Stroke::NONE
        };
        let layout = if mine { Layout::right_to_left(Align::TOP) } else { Layout::left_to_right(Align::TOP) };

        let bubble = ui
            .with_layout(layout, |ui| {
                if !mine {
                    ui.add_space(GUTTER);
                }
                Frame::new()
                    .fill(fill)
                    .stroke(stroke)
                    .corner_radius(cr)
                    .inner_margin(margin)
                    .show(ui, |ui| {
                        // Propio: se reserva contra la derecha solo el ancho que ocupó el
                        // contenido la vez anterior (si creció, se corrige en el cuadro siguiente).
                        let w =
                            if mine { self.bubble_w.get(&m.id).copied().unwrap_or(max_w).min(max_w) } else { max_w };
                        let used = ui
                            .allocate_ui_with_layout(vec2(w, 0.0), Layout::top_down(Align::Min), |ui| {
                                ui.set_max_width(max_w);
                                if deleted {
                                    ui.label(
                                        RichText::new("🚫  Mensaje eliminado")
                                            .font(font(13.5))
                                            .italics()
                                            .color(TEXT_WEAK),
                                    );
                                } else {
                                    self.bubble_content(ctx, ui, &bubble_ctx, max_w, actions);
                                }
                                ui.min_rect().width()
                            })
                            .inner;
                        if mine && (used - w).abs() > 0.5 {
                            self.bubble_w.insert(m.id, used.ceil());
                            ui.ctx().request_repaint();
                        }
                    })
                    .response
                    .rect
            })
            .inner;

        let p = ui.painter();
        if let Some(top) = avatar_top {
            paint_avatar(
                p,
                pos2(bubble.left() - GUTTER + AVATAR_R, top + AVATAR_R + 2.0),
                AVATAR_R,
                m.author,
                &m.author_name,
                false,
            );
        }
        if ticks {
            let seen = m.ts <= st.peer_read(&m.conv);
            let (mark, color, tip) = match m.local.delivery {
                Delivery::Pendiente => {
                    ("🕓", Color32::from_white_alpha(200), "Pendiente: se entregará cuando se conecte")
                }
                _ if seen => ("✓✓", Color32::from_rgb(190, 235, 255), "Visto"),
                _ => ("✓", ACCENT_HOVER, "Entregado"),
            };
            let pos = bubble.right_bottom() + vec2(-11.0, -5.0);
            let r = p.text(pos, Align2::RIGHT_BOTTOM, mark, font(11.5), color);
            ui.interact(r, Id::new(("tick", m.id)), Sense::hover()).on_hover_text(tip);
        }
        if highlighted {
            if let Some((id, since, false)) = self.jump {
                ui.scroll_to_rect(bubble, Some(Align::Center));
                self.jump = Some((id, since, true));
            }
        }
        if deleted {
            return;
        }

        // Aviso urgente: quién lo leyó (y, si soy destinatario, confirmar)
        if m.urgent {
            let read = m.acked_by();
            let expected: Vec<u64> = match st.audience(&m.conv) {
                Some(ids) => ids,
                None => st.cfg.names.keys().copied().filter(|id| *id != self.me).collect(),
            };
            let expected: Vec<u64> = expected.into_iter().filter(|id| *id != m.author).collect();
            let missing: Vec<String> =
                expected.iter().filter(|id| !read.contains(id)).map(|id| self.person_name(st, *id)).collect();
            let read_names: Vec<String> = read.iter().map(|id| self.person_name(st, *id)).collect();
            ui.with_layout(layout, |ui| {
                if !mine {
                    ui.add_space(GUTTER);
                }
                ui.spacing_mut().item_spacing.x = 6.0;
                if !mine && !read.contains(&self.me) {
                    let b =
                        egui::Button::new(RichText::new("Marcar como leído").font(font_bold(12.5)).color(ON_DANGER))
                            .fill(DANGER)
                            .corner_radius(CornerRadius::same(10));
                    if ui.add(b).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        actions.push(Action::Ack(m.conv.clone(), m.id));
                    }
                }
                let text = if expected.is_empty() {
                    format!("Leído por {}", read.len())
                } else {
                    format!("Leído por {} de {}", read.len().min(expected.len()), expected.len())
                };
                let mut tip = String::new();
                if !read_names.is_empty() {
                    tip.push_str(&format!("Lo leyeron: {}", read_names.join(", ")));
                }
                if !missing.is_empty() {
                    if !tip.is_empty() {
                        tip.push('\n');
                    }
                    tip.push_str(&format!("Falta: {}", missing.join(", ")));
                }
                if tip.is_empty() {
                    tip = "Todavía nadie lo confirmó".into();
                }
                let chip = egui::Button::new(RichText::new(text).font(font(12.0)).color(TEXT_DIM))
                    .fill(SURFACE)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .corner_radius(CornerRadius::same(10));
                ui.add(chip).on_hover_text(tip);
            });
        }

        // Reacciones existentes
        let summary = m.reaction_summary();
        if !summary.is_empty() {
            ui.with_layout(layout, |ui| {
                if !mine {
                    ui.add_space(GUTTER);
                }
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.spacing_mut().button_padding = vec2(7.0, 2.0);
                for (emoji, users) in summary {
                    let reacted = users.contains(&self.me);
                    let names: Vec<String> = users.iter().map(|u| self.person_name(st, *u)).collect();
                    let chip = reaction_chip(ui, &emoji, users.len(), reacted);
                    if chip.on_hover_text(names.join(", ")).clicked() {
                        actions.push(Action::React(m.conv.clone(), m.id, emoji));
                    }
                }
            });
        }

        // Barra de acciones al pasar el ratón
        let pointer = ui.ctx().pointer_hover_pos();
        let over_bubble = pointer.is_some_and(|p| bubble.expand(4.0).contains(p) && ui.clip_rect().contains(p));
        let over_bar =
            matches!(self.hover, Some((id, r)) if id == m.id && pointer.is_some_and(|p| r.expand(6.0).contains(p)));
        if (over_bubble || over_bar) && !self.modal_open() {
            // El permiso sale de `st` (ya tomado): pedírselo a `core` acá trabaría la app.
            let can_post = match &m.conv {
                Conv::Channel(id) => st.channel_meta(id).can_post(self.me),
                Conv::Dm(..) => true,
                Conv::Group(id) => st.group(*id).is_some_and(|g| g.has(self.me)),
            };
            let bar = self.action_bar(ui.ctx(), &bubble_ctx, bubble, can_post, actions);
            self.hover_next = Some((m.id, bar));
        }
    }

    /// Lo de adentro del globo: texto, archivo, encuesta, GIF, respuesta y etiquetas.
    pub(super) fn bubble_content(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        b: &Bubble,
        max_w: f32,
        actions: &mut Vec<Action>,
    ) {
        let &Bubble { st, m, mine, ink: text_color } = b;
        let weak = b.weak();
        if m.urgent {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let c = if mine { TEXT } else { DANGER };
                let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                icons::paint(ui.painter(), r.center(), 14.0, Icon::Alert, c);
                ui.label(RichText::new("AVISO URGENTE").font(font_bold(11.5)).color(c));
            });
        }
        if m.pinned.v {
            ui.horizontal(|ui| {
                let c = if mine { ACCENT_HOVER } else { AMBER };
                let (r, _) = ui.allocate_exact_size(vec2(13.0, 14.0), Sense::hover());
                icons::paint(ui.painter(), r.center(), 13.0, Icon::Pin, c);
                ui.label(RichText::new("Fijado").font(font_bold(11.5)).color(c));
            });
        }
        if let Some(r) = &m.reply {
            let bg = if mine { Color32::from_black_alpha(60) } else { SURFACE_HI };
            let resp = Frame::new()
                .fill(bg)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin { left: 10, right: 8, top: 4, bottom: 5 })
                .show(ui, |ui| {
                    ui.set_max_width(max_w - 20.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let c = if mine { ACCENT_HOVER } else { name_color(&r.author_name) };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let (ir, _) = ui.allocate_exact_size(vec2(13.0, 14.0), Sense::hover());
                        icons::paint(ui.painter(), ir.center(), 13.0, Icon::Reply, c);
                        ui.label(RichText::new(&r.author_name).font(font_bold(12.0)).color(c));
                    });
                    ui.add(
                        egui::Label::new(RichText::new(r.preview.replace('\n', " ")).font(font(12.5)).color(weak))
                            .truncate(),
                    );
                })
                .response;
            let bar = Rect::from_min_size(resp.rect.min, vec2(3.0, resp.rect.height()));
            ui.painter().rect_filled(
                bar,
                CornerRadius { nw: 8, sw: 8, ne: 0, se: 0 },
                if mine { ACCENT_HOVER } else { name_color(&r.author_name) },
            );
            let resp = resp
                .interact(Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Ir al mensaje original");
            if resp.clicked() {
                actions.push(Action::Jump(m.conv.clone(), r.id));
            }
            ui.add_space(2.0);
        }
        match &m.body {
            Body::Texto { .. } if self.show_giphy(ui, ctx, m.text().and_then(crate::gifs::giphy_url), max_w) => {
                if m.is_edited() {
                    ui.label(RichText::new("(editado)").font(font(11.0)).color(weak));
                }
            }
            Body::Texto { .. } => {
                let blocks = self.rich(m);
                let text = m.text().unwrap_or_default();
                if let Some(n) = crate::emoji::jumbo_count(text) {
                    // Solo emojis: grandes, como en WhatsApp (más chicos si son varios).
                    let size = if n == 1 { 40.0 } else { 30.0 };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for g in crate::emoji::split(text) {
                            if let crate::emoji::Piece::Emoji(g) = g {
                                crate::emoji::widget(ui, g, size);
                            }
                        }
                    });
                } else if richtext::is_plain(&blocks) && !crate::emoji::contains(text) {
                    ui.add(
                        egui::Label::new(RichText::new(text).font(font(14.5)).color(text_color))
                            .wrap()
                            .selectable(true),
                    );
                } else {
                    let mut action = None;
                    richtext::show(ui, &blocks, &Look { size: 14.5, color: text_color, mine }, &mut action);
                    if let Some(a) = action {
                        actions.push(Action::Rich(a));
                    }
                }
                if m.is_edited() {
                    ui.label(RichText::new("(editado)").font(font(11.0)).color(weak));
                }
            }
            Body::Archivo { name, size, .. } if core::is_image_name(name) => {
                let local = m.local.path.as_ref().map(PathBuf::from).filter(|p| p.exists());
                let box_size = vec2((max_w - 10.0).min(340.0), 200.0);
                let mut shown = false;
                if let Some(path) = &local {
                    let thumb = match self.thumbs.get(ctx, path) {
                        Thumb::Ready(anim) => Some(Some(anim.current(ctx))),
                        Thumb::Loading => Some(None),
                        Thumb::Failed => None,
                    };
                    match thumb {
                        Some(Some((tex, next_frame))) => {
                            let size = images::fit(tex.size_vec2(), vec2(box_size.x, 260.0));
                            let resp = ui
                                .add(
                                    egui::Image::new(&tex)
                                        .fit_to_exact_size(size)
                                        .corner_radius(CornerRadius::same(8))
                                        .sense(Sense::click()),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text("Abrir la imagen · clic derecho: más opciones");
                            // Un GIF se anima solo mientras se ve en pantalla.
                            if next_frame != Duration::MAX && ui.is_rect_visible(resp.rect) {
                                ctx.request_repaint_after(next_frame);
                            }
                            if resp.clicked() {
                                actions.push(Action::Open(path.clone()));
                            }
                            resp.context_menu(|ui| {
                                if ui.button("Abrir").clicked() {
                                    actions.push(Action::Open(path.clone()));
                                    ui.close_menu();
                                }
                                if ui.button("Mostrar en carpeta").clicked() {
                                    actions.push(Action::ShowInFolder(path.clone()));
                                    ui.close_menu();
                                }
                                if ui.button("Guardar una copia…").clicked() {
                                    actions.push(Action::SaveCopy(path.clone(), name.clone()));
                                    ui.close_menu();
                                }
                            });
                            shown = true;
                        }
                        Some(None) => {
                            let (r, _) = ui.allocate_exact_size(box_size, Sense::hover());
                            ui.painter().rect_filled(
                                r,
                                CornerRadius::same(8),
                                if mine { Color32::from_white_alpha(28) } else { SURFACE_HI },
                            );
                            ui.put(Rect::from_center_size(r.center(), Vec2::splat(24.0)), egui::Spinner::new());
                            shown = true;
                        }
                        None => {}
                    }
                } else if !mine {
                    actions.push(Action::AutoDownload(m.conv.clone(), m.id));
                    let (r, _) = ui.allocate_exact_size(box_size, Sense::hover());
                    ui.painter().rect_filled(r, CornerRadius::same(8), SURFACE_HI);
                    match self.core.net.download_progress(m.id) {
                        Some(progress) => {
                            ui.put(
                                Rect::from_center_size(r.center(), vec2(r.width() * 0.6, 10.0)),
                                egui::ProgressBar::new(progress).desired_height(8.0).fill(ACCENT),
                            );
                        }
                        None => {
                            ui.painter().text(
                                r.center() - vec2(0.0, 8.0),
                                Align2::CENTER_CENTER,
                                "🖼",
                                font(28.0),
                                TEXT_WEAK,
                            );
                            ui.painter().text(
                                r.center() + vec2(0.0, 22.0),
                                Align2::CENTER_CENTER,
                                "Se verá cuando alguien que la tenga esté conectado",
                                font(12.0),
                                TEXT_WEAK,
                            );
                        }
                    }
                    shown = true;
                }
                if shown {
                    ui.label(RichText::new(format!("{name} · {}", format_size(*size))).font(font(11.5)).color(weak));
                } else {
                    self.file_card(ui, b, name, *size, actions);
                }
            }
            Body::Archivo { name, size, .. } => self.file_card(ui, b, name, *size, actions),
            Body::Encuesta { question, options } => {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    let (ir, _) = ui.allocate_exact_size(vec2(13.0, 13.0), Sense::hover());
                    icons::paint(ui.painter(), ir.center(), 13.0, Icon::Poll, weak);
                    ui.label(RichText::new("ENCUESTA").font(font_bold(11.0)).color(weak));
                });
                ui.add(egui::Label::new(RichText::new(question).font(font_bold(15.0)).color(text_color)).wrap());
                ui.add_space(4.0);
                let voters: Vec<Vec<u64>> = (0..options.len()).map(|i| m.voters(i)).collect();
                let total: usize = voters.iter().map(Vec::len).sum();
                let my_vote = m.vote_of(self.me);
                let w = ui.available_width().clamp(240.0, 380.0);
                for (i, opt) in options.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 34.0), Sense::click());
                    let p = ui.painter();
                    // En la burbuja propia, blanco translúcido en espacio gamma: from_white_alpha
                    // mezcla en lineal y la barra quedaba casi blanca, sin que se leyera la opción.
                    let base = if mine { Color32::from_rgba_premultiplied(20, 20, 20, 20) } else { SURFACE_HI };
                    p.rect_filled(r, CornerRadius::same(8), base);
                    let frac = if total > 0 { voters[i].len() as f32 / total as f32 } else { 0.0 };
                    if frac > 0.0 {
                        let bar = Rect::from_min_size(r.min, vec2(r.width() * frac, r.height()));
                        let bar_fill = if mine {
                            Color32::from_rgba_premultiplied(48, 48, 48, 48)
                        } else {
                            ACCENT.gamma_multiply(0.45)
                        };
                        p.rect_filled(bar, CornerRadius::same(8), bar_fill);
                    }
                    let chosen = my_vote == Some(i);
                    if chosen {
                        let c = if mine { ACCENT_HOVER } else { ACCENT };
                        p.rect_stroke(r, CornerRadius::same(8), Stroke::new(1.5_f32, c), egui::StrokeKind::Inside);
                    } else if resp.hovered() {
                        p.rect_stroke(r, CornerRadius::same(8), Stroke::new(1.0_f32, weak), egui::StrokeKind::Inside);
                    }
                    let label = if chosen { format!("✓  {opt}") } else { opt.clone() };
                    p.with_clip_rect(r.shrink2(vec2(40.0, 0.0)).translate(vec2(-28.0, 0.0))).text(
                        r.left_center() + vec2(12.0, 0.0),
                        Align2::LEFT_CENTER,
                        label,
                        font(13.5),
                        text_color,
                    );
                    p.text(
                        r.right_center() - vec2(12.0, 0.0),
                        Align2::RIGHT_CENTER,
                        voters[i].len().to_string(),
                        font_bold(13.0),
                        text_color,
                    );
                    let names: Vec<String> = voters[i].iter().map(|u| self.person_name(st, *u)).collect();
                    let tip = if names.is_empty() { "Sin votos todavía".to_string() } else { names.join(", ") };
                    let resp = resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand);
                    if resp.clicked() {
                        let new = if chosen { None } else { Some(i) };
                        actions.push(Action::Vote(m.conv.clone(), m.id, new));
                    }
                    ui.add_space(2.0);
                }
                let votes = if total == 1 { "1 voto".to_string() } else { format!("{total} votos") };
                ui.label(RichText::new(format!("{votes} · tocá una opción para votar")).font(font(11.5)).color(weak));
            }
        }
    }

    /// Tarjeta de un archivo: ícono por tipo, nombre, tamaño y abrir/descargar.
    pub(super) fn file_card(&self, ui: &mut egui::Ui, b: &Bubble, name: &str, size: u64, actions: &mut Vec<Action>) {
        let &Bubble { st, m, mine, ink: text_color } = b;
        let weak = b.weak();
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(42.0, 42.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(8), file_kind_color(name));
            ui.painter().text(r.center(), Align2::CENTER_CENTER, file_kind(name), font_bold(11.0), Color32::WHITE);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.set_max_width(ui.available_width().min(320.0));
                ui.add(egui::Label::new(RichText::new(name).font(font_bold(14.0)).color(text_color)).truncate());
                ui.label(RichText::new(format_size(size)).font(font_mono(12.0)).color(weak));
            });
        });
        ui.add_space(6.0);
        let local = m.local.path.as_ref().map(PathBuf::from).filter(|p| p.exists());
        ui.horizontal(|ui| {
            ui.spacing_mut().button_padding = vec2(10.0, 4.0);
            let btn = |ui: &mut egui::Ui, text: &str| {
                let fill = if mine { Color32::from_white_alpha(40) } else { SURFACE_HI };
                ui.add(
                    egui::Button::new(RichText::new(text).font(font(13.0)).color(text_color))
                        .fill(fill)
                        .corner_radius(CornerRadius::same(7)),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
            };
            if let Some(path) = local {
                if btn(ui, "Abrir").clicked() {
                    actions.push(Action::Open(path.clone()));
                }
                if btn(ui, "Mostrar en carpeta").clicked() {
                    actions.push(Action::ShowInFolder(path));
                }
            } else if mine {
                ui.label(RichText::new("El archivo original ya no está en tu PC").font(font(12.0)).color(weak));
            } else if let Some(progress) = self.core.net.download_progress(m.id) {
                ui.add(
                    egui::ProgressBar::new(progress)
                        .desired_width(180.0)
                        .desired_height(8.0)
                        .fill(ACCENT)
                        .show_percentage(),
                );
            } else if self.core.net.anyone_for(st.audience(&m.conv).as_deref()) {
                if btn(ui, "⬇  Descargar").clicked() {
                    actions.push(Action::Download(m.conv.clone(), m.id));
                }
            } else {
                ui.label(
                    RichText::new("Disponible cuando alguien que lo tenga esté conectado").font(font(12.0)).color(weak),
                );
            }
        });
    }

    /// Barra flotante con reacciones, responder, recordar, fijar, editar y borrar.
    pub(super) fn action_bar(
        &self,
        ctx: &egui::Context,
        b: &Bubble,
        bubble: Rect,
        can_post: bool,
        actions: &mut Vec<Action>,
    ) -> Rect {
        let &Bubble { m, mine, .. } = b;
        let (pivot, pos) = if mine {
            (Align2::RIGHT_BOTTOM, bubble.right_top() + vec2(0.0, 2.0))
        } else {
            (Align2::LEFT_BOTTOM, bubble.left_top() + vec2(0.0, 2.0))
        };
        egui::Area::new(Id::new(("action-bar", m.id)))
            .order(Order::Foreground)
            .pivot(pivot)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(SURFACE_HI)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(3))
                    .shadow(egui::Shadow { offset: [0, 4], blur: 12, spread: 0, color: Color32::from_black_alpha(90) })
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 1.0;
                            ui.spacing_mut().button_padding = vec2(5.0, 2.0);
                            for e in REACTIONS {
                                let reacted = m.has_reacted(self.me, e);
                                let (r, b) = ui.allocate_exact_size(vec2(32.0, 30.0), Sense::click());
                                let fill = if reacted {
                                    ACCENT.gamma_multiply(0.3)
                                } else if b.hovered() {
                                    FLOAT
                                } else {
                                    Color32::TRANSPARENT
                                };
                                ui.painter().rect_filled(r, CornerRadius::same(7), fill);
                                // Al pasar el mouse el emoji crece un poco, como en Teams.
                                let side = if b.hovered() { 24.0 } else { 21.0 };
                                if !crate::emoji::paint(
                                    ui.painter(),
                                    egui::Rect::from_center_size(r.center(), Vec2::splat(side)),
                                    e,
                                ) {
                                    ui.painter().text(r.center(), Align2::CENTER_CENTER, e, font(17.0), TEXT);
                                }
                                if b.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    actions.push(Action::React(m.conv.clone(), m.id, e.to_string()));
                                }
                            }
                            let sep = ui.available_rect_before_wrap();
                            ui.painter().vline(
                                sep.left() + 3.0,
                                sep.y_range().shrink(5.0),
                                Stroke::new(1.0_f32, BORDER),
                            );
                            ui.add_space(7.0);
                            let tool = |ui: &mut egui::Ui, icon: &str, tip: &str, on: bool| {
                                let (r, resp) = ui.allocate_exact_size(vec2(30.0, 28.0), Sense::click());
                                let fill = if on {
                                    AMBER.gamma_multiply(0.3)
                                } else if resp.hovered() {
                                    SURFACE_HI
                                } else {
                                    Color32::TRANSPARENT
                                };
                                ui.painter().rect_filled(r, CornerRadius::same(7), fill);
                                let color = if on {
                                    AMBER
                                } else if resp.hovered() {
                                    TEXT
                                } else {
                                    TEXT_DIM
                                };
                                match Icon::from_glyph(icon) {
                                    Some(i) => icons::paint(ui.painter(), r.center(), 17.0, i, color),
                                    None => {
                                        ui.painter().text(r.center(), Align2::CENTER_CENTER, icon, font(15.0), color);
                                    }
                                }
                                resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
                            };
                            if can_post && tool(ui, "↩", "Responder", false) {
                                actions.push(Action::Reply(m.conv.clone(), m.id));
                            }
                            if tool(ui, "⏰", "Recordarme este mensaje", false) {
                                actions.push(Action::Remind(m.conv.clone(), m.id));
                            }
                            let tip = if m.pinned.v { "Desfijar" } else { "Fijar arriba para todos" };
                            if tool(ui, "📌", tip, m.pinned.v) {
                                actions.push(Action::Pin(m.conv.clone(), m.id, !m.pinned.v));
                            }
                            if mine && matches!(m.body, Body::Texto { .. }) && tool(ui, "✏", "Editar", false) {
                                actions.push(Action::Edit(m.conv.clone(), m.id));
                            }
                            if mine && tool(ui, "🗑", "Borrar para todos", false) {
                                actions.push(Action::Delete(m.conv.clone(), m.id));
                            }
                        });
                    });
            })
            .response
            .rect
    }
}
