//! Ventanas para crear cosas: grupos, canales, encuestas, GIF y recordatorios.

use super::*;

fn at_local(date: NaiveDate, h: u32, m: u32) -> i64 {
    date.and_hms_opt(h, m, 0)
        .and_then(|naive| Local.from_local_datetime(&naive).earliest())
        .map(|t| t.timestamp_millis())
        .unwrap_or_else(store::now_ms)
}

fn next_weekday(from: NaiveDate, wd: Weekday) -> NaiveDate {
    let mut d = from + Days::days(1);
    while d.weekday() != wd {
        d += Days::days(1);
    }
    d
}

impl OfiChat {
    pub(super) fn dialog_group(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.group_edit.take() else { return };
        let people = self.known_people();
        let online: Vec<u64> = self.core.net.peers().iter().map(|p| p.id).collect();
        let original = d.id.and_then(|id| self.store().group(id).cloned());
        let mut keep = true;
        let mut save = false;
        let mut leave = false;
        let resp = modal(ctx, Id::new("grupo")).show(ctx, |ui| {
            ui.set_width(440.0);
            if d.confirm_leave {
                ui.label(RichText::new(format!("¿Salir de «{}»?", d.name)).font(font_bold(18.0)));
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Dejás de recibir sus mensajes y el grupo desaparece de tu lista. Para volver, alguien del grupo te tiene que sumar.")
                        .font(font(13.5))
                        .color(TEXT_DIM),
                );
                ui.add_space(14.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if danger_button(ui, "  Salir del grupo  ").clicked() {
                        leave = true;
                    }
                    if quiet_button(ui, "Cancelar").clicked() {
                        d.confirm_leave = false;
                    }
                });
                return;
            }
            let title = if d.id.is_some() { "Grupo" } else { "Nuevo grupo" };
            ui.label(RichText::new(title).font(font_bold(18.0)));
            ui.label(RichText::new("Un grupo es privado: solo sus integrantes ven los mensajes y los archivos.").font(font(13.0)).color(TEXT_WEAK));
            ui.add_space(10.0);
            ui.label(RichText::new("Nombre").font(font_bold(12.5)).color(TEXT_DIM));
            let r = ui.add(
                egui::TextEdit::singleline(&mut d.name)
                    .hint_text("ej. Comisión evaluadora 45/2026")
                    .char_limit(40)
                    .desired_width(f32::INFINITY)
                    .margin(Margin::symmetric(10, 8)),
            );
            if d.id.is_none() && d.name.is_empty() && !r.has_focus() && d.members.is_empty() {
                r.request_focus();
            }
            ui.add_space(8.0);
            ui.label(RichText::new(format!("Integrantes ({} + vos)", d.members.len())).font(font_bold(12.5)).color(TEXT_DIM));
            ui.add(egui::TextEdit::singleline(&mut d.filter).hint_text("Buscar persona…").desired_width(f32::INFINITY).margin(Margin::symmetric(10, 6)));
            ui.add_space(4.0);
            let filter = d.filter.trim().to_lowercase();
            egui::ScrollArea::vertical().max_height(240.0).auto_shrink([false, true]).show(ui, |ui| {
                if people.is_empty() {
                    ui.label(RichText::new("Todavía no conocés a nadie: tus compañeros aparecen cuando se conectan.").font(font(12.5)).color(TEXT_WEAK));
                }
                for (id, name) in &people {
                    if !filter.is_empty() && !name.to_lowercase().contains(&filter) {
                        continue;
                    }
                    // En un grupo existente no se puede sacar a nadie (cada uno sale solo).
                    let fixed = original.as_ref().is_some_and(|g| g.has(*id));
                    let mut on = d.members.contains(id);
                    let detail = if fixed {
                        Some("ya está en el grupo")
                    } else if online.contains(id) {
                        None
                    } else {
                        Some("desconectado")
                    };
                    if ui.add_enabled(!fixed, Check { id: *id, on: &mut on, text: name, detail }).changed() {
                        if on {
                            d.members.insert(*id);
                        } else {
                            d.members.remove(id);
                        }
                    }
                }
            });
            if let Some(g) = &original {
                ui.add_space(2.0);
                ui.label(RichText::new(format!("Para sacar a alguien, esa persona tiene que salir sola. Creado por {}.", self.person_name(&self.store(), g.by))).font(font(11.5)).color(TEXT_WEAK));
            }
            let valid = store::clean_group_name(&d.name).is_some() && !d.members.is_empty();
            let changed = original.as_ref().is_none_or(|g| g.name != d.name.trim() || d.members.iter().any(|m| !g.has(*m)));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if d.id.is_some() && danger_button(ui, "Salir del grupo…").clicked() {
                    d.confirm_leave = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if d.id.is_some() { "  Guardar  " } else { "  Crear grupo  " };
                    if accent_button(ui, label, valid && changed).clicked() {
                        save = true;
                    }
                    if quiet_button(ui, "Cancelar").clicked() {
                        keep = false;
                    }
                });
            });
        });
        if resp.should_close() {
            keep = false;
        }
        if leave {
            if let Some(id) = d.id {
                let me = self.me;
                self.core.change_group(id, |g| g.members.retain(|m| *m != me));
                if self.current == Conv::Group(id) {
                    self.select(Conv::general());
                }
            }
            keep = false;
        }
        if save {
            let members: Vec<u64> = d.members.iter().copied().collect();
            match d.id {
                None => {
                    if let Some(conv) = self.core.create_group(&d.name, &members) {
                        self.select(conv);
                    }
                }
                Some(id) => {
                    let name = d.name.clone();
                    self.core.change_group(id, |g| {
                        g.name = name;
                        for m in members {
                            if !g.members.contains(&m) {
                                g.members.push(m);
                            }
                        }
                    });
                }
            }
            keep = false;
        }
        if keep {
            self.group_edit = Some(d);
        }
    }

    pub(super) fn dialog_new_channel(&mut self, ctx: &egui::Context) {
        let Some(mut name) = self.new_channel.take() else { return };
        let mut keep = true;
        let mut create = false;
        let resp = modal(ctx, Id::new("nuevo-canal")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(RichText::new("Nuevo canal").font(font_bold(18.0)));
            ui.label(
                RichText::new("Los canales son públicos: toda la oficina puede verlos y escribir.")
                    .font(font(13.0))
                    .color(TEXT_WEAK),
            );
            ui.add_space(10.0);
            let r = ui.add(
                egui::TextEdit::singleline(&mut name)
                    .hint_text("ej. licitaciones, compras-directas…")
                    .desired_width(f32::INFINITY)
                    .margin(Margin::symmetric(10, 8)),
            );
            if !r.has_focus() && name.is_empty() {
                r.request_focus();
            }
            let id = sanitize_channel(&name);
            ui.add_space(4.0);
            match &id {
                Some(id) => ui.label(RichText::new(format!("Se creará #{id}")).font(font(12.5)).color(TEXT_DIM)),
                None => ui.label(RichText::new(" ").font(font(12.5))),
            };
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && id.is_some() {
                create = true;
            }
            ui.add_space(10.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if accent_button(ui, "  Crear canal  ", id.is_some()).clicked() {
                    create = true;
                }
                if quiet_button(ui, "Cancelar").clicked() {
                    keep = false;
                }
            });
        });
        if resp.should_close() {
            keep = false;
        }
        if create {
            self.create_channel(&name);
            keep = false;
        }
        if keep {
            self.new_channel = Some(name);
        }
    }

    pub(super) fn dialog_poll(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.poll.take() else { return };
        let mut keep = true;
        let mut create = false;
        let resp = modal(ctx, Id::new("nueva-encuesta")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(RichText::new("Nueva encuesta").font(font_bold(18.0)));
            ui.label(
                RichText::new("Todos pueden votar y ver los resultados en vivo.").font(font(13.0)).color(TEXT_WEAK),
            );
            ui.add_space(10.0);
            ui.label(RichText::new("Pregunta").font(font_bold(12.5)).color(TEXT_DIM));
            let q = ui.add(
                egui::TextEdit::singleline(&mut draft.question)
                    .hint_text("ej. ¿Qué pedimos para el almuerzo?")
                    .desired_width(f32::INFINITY)
                    .margin(Margin::symmetric(10, 8)),
            );
            if draft.question.is_empty() && !q.has_focus() && draft.options.iter().all(String::is_empty) {
                q.request_focus();
            }
            ui.add_space(8.0);
            ui.label(RichText::new("Opciones").font(font_bold(12.5)).color(TEXT_DIM));
            let mut remove = None;
            let can_remove = draft.options.len() > 2;
            for (i, opt) in draft.options.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    let w = ui.available_width() - if can_remove { 40.0 } else { 0.0 };
                    ui.add(
                        egui::TextEdit::singleline(opt)
                            .hint_text(format!("Opción {}", i + 1))
                            .desired_width(w)
                            .margin(Margin::symmetric(10, 7)),
                    );
                    if can_remove && icon_button(ui, "✕", "Quitar opción", false).clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                draft.options.remove(i);
            }
            if draft.options.len() < 8 && quiet_button(ui, "+  Agregar opción").clicked() {
                draft.options.push(String::new());
            }
            let valid =
                !draft.question.trim().is_empty() && draft.options.iter().filter(|o| !o.trim().is_empty()).count() >= 2;
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if accent_button(ui, "  Publicar encuesta  ", valid).clicked() {
                    create = true;
                }
                if quiet_button(ui, "Cancelar").clicked() {
                    keep = false;
                }
            });
        });
        if resp.should_close() {
            keep = false;
        }
        if create {
            let options: Vec<String> = draft
                .options
                .iter()
                .map(|o| o.trim().chars().take(100).collect())
                .filter(|o: &String| !o.is_empty())
                .collect();
            let question: String = draft.question.trim().chars().take(300).collect();
            let msg =
                Message::new(self.current.clone(), self.me, &self.my_name(), Body::Encuesta { question, options });
            self.core.publish(msg);
            keep = false;
        }
        if keep {
            self.poll = Some(draft);
        }
    }

    /// Dibuja un GIF de GIPHY dentro del mensaje. `false` si no es un GIF o no
    /// se pudo bajar (por ejemplo, sin internet): entonces se ve como enlace.
    pub(super) fn show_giphy(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, url: Option<&str>, max_w: f32) -> bool {
        let Some(url) = url else { return false };
        let box_size = vec2((max_w - 10.0).min(300.0), 200.0);
        match self.thumbs.get_web(ctx, url) {
            Thumb::Ready(anim) => {
                let (tex, next) = anim.current(ctx);
                let size = images::fit(tex.size_vec2(), vec2(box_size.x, 240.0));
                let resp = ui
                    .add(
                        egui::Image::new(&tex)
                            .fit_to_exact_size(size)
                            .corner_radius(CornerRadius::same(8))
                            .sense(Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("GIF de GIPHY · clic para abrirlo en el navegador");
                if next != Duration::MAX && ui.is_rect_visible(resp.rect) {
                    ctx.request_repaint_after(next);
                }
                if resp.clicked() {
                    ctx.open_url(egui::OpenUrl::new_tab(url));
                }
                ui.label(RichText::new("vía GIPHY").font(font(10.5)).color(TEXT_WEAK));
                true
            }
            Thumb::Loading => {
                let (r, _) = ui.allocate_exact_size(box_size, Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::same(8), SURFACE_HI);
                ui.put(Rect::from_center_size(r.center(), Vec2::splat(24.0)), egui::Spinner::new());
                true
            }
            Thumb::Failed => false,
        }
    }

    pub(super) fn dialog_gif(&mut self, ctx: &egui::Context) {
        let Some(mut picker) = self.gif.take() else { return };
        for old in picker.poll() {
            self.thumbs.forget_web(&old);
        }
        let mut keep = true;
        let mut chosen = None;
        let resp = modal(ctx, Id::new("buscar-gif")).show(ctx, |ui| {
            ui.set_width(470.0);
            ui.label(RichText::new("GIFs").font(font_bold(18.0)));
            ui.add_space(6.0);
            let q = ui.add(
                egui::TextEdit::singleline(&mut picker.query)
                    .hint_text("Buscar un GIF y apretar Enter (ej. gracias, aplausos, viernes)")
                    .desired_width(f32::INFINITY)
                    .margin(Margin::symmetric(10, 8)),
            );
            if q.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !picker.loading() {
                picker.search(ctx);
                q.request_focus();
            } else if !q.has_focus() && picker.query.is_empty() && picker.results.is_empty() {
                q.request_focus();
            }
            ui.add_space(6.0);
            let heading = if picker.shown_query.is_empty() {
                "Tendencias".to_string()
            } else {
                format!("Resultados para «{}»", picker.shown_query)
            };
            ui.label(RichText::new(heading).font(font_bold(12.5)).color(TEXT_DIM));
            ui.add_space(4.0);

            let area_h = 360.0;
            if picker.loading() {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), area_h), Sense::hover());
                ui.put(Rect::from_center_size(r.center(), Vec2::splat(28.0)), egui::Spinner::new());
            } else if let Some(err) = &picker.error {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), area_h), Sense::hover());
                ui.put(
                    Rect::from_center_size(r.center(), vec2(r.width() - 40.0, 80.0)),
                    egui::Label::new(RichText::new(err).font(font(13.5)).color(TEXT_WEAK)).wrap(),
                );
            } else if picker.results.is_empty() {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), area_h), Sense::hover());
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    "No se encontraron GIFs. Probá con otra palabra.",
                    font(13.5),
                    TEXT_WEAK,
                );
            } else {
                egui::ScrollArea::vertical()
                    .max_height(area_h)
                    .min_scrolled_height(area_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                            let cell = vec2(110.0, 86.0);
                            for item in &picker.results {
                                let (rect, resp) = ui.allocate_exact_size(cell, Sense::click());
                                if !ui.is_rect_visible(rect) {
                                    continue;
                                }
                                ui.painter().rect_filled(rect, CornerRadius::same(6), SURFACE_HI);
                                match self.thumbs.get_web(ctx, &item.preview) {
                                    Thumb::Ready(anim) => {
                                        let (tex, next) = anim.current(ctx);
                                        let size = images::fit(tex.size_vec2(), cell);
                                        egui::Image::new(&tex)
                                            .corner_radius(CornerRadius::same(6))
                                            .paint_at(ui, Rect::from_center_size(rect.center(), size));
                                        if next != Duration::MAX {
                                            ctx.request_repaint_after(next);
                                        }
                                    }
                                    Thumb::Loading => {
                                        ui.put(
                                            Rect::from_center_size(rect.center(), Vec2::splat(18.0)),
                                            egui::Spinner::new(),
                                        );
                                    }
                                    Thumb::Failed => {
                                        ui.painter().text(
                                            rect.center(),
                                            Align2::CENTER_CENTER,
                                            "🖼",
                                            font(22.0),
                                            TEXT_WEAK,
                                        );
                                    }
                                }
                                if resp.hovered() {
                                    ui.painter().rect_stroke(
                                        rect,
                                        CornerRadius::same(6),
                                        Stroke::new(2.0_f32, ACCENT),
                                        egui::StrokeKind::Inside,
                                    );
                                }
                                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                let resp =
                                    if item.title.trim().is_empty() { resp } else { resp.on_hover_text(&item.title) };
                                if resp.clicked() {
                                    chosen = Some(item.send.clone());
                                }
                            }
                        });
                    });
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                // GIPHY pide mostrar su atribución donde se usa su API.
                ui.label(RichText::new("Powered By GIPHY").font(font_bold(11.5)).color(TEXT_WEAK));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if quiet_button(ui, "Cerrar").clicked() {
                        keep = false;
                    }
                });
            });
        });
        if resp.should_close() {
            keep = false;
        }
        if let Some(url) = chosen {
            self.send_gif(url);
            keep = false;
        }
        if keep {
            self.gif = Some(picker);
        } else {
            for item in &picker.results {
                self.thumbs.forget_web(&item.preview);
            }
        }
    }

    pub(super) fn dialog_reminder(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.reminder.take() else { return };
        let mut keep = true;
        let mut save: Option<i64> = None;
        let title = {
            let st = self.store();
            self.conv_title(&st, &d.conv)
        };
        let now = Local::now();
        let resp = modal(ctx, Id::new("recordatorio")).show(ctx, |ui| {
            ui.set_width(420.0);
            match d.kind {
                ReminderKind::Recordatorio => {
                    ui.label(RichText::new("⏰  Recordarme este mensaje").font(font_bold(18.0)));
                    ui.add_space(6.0);
                    Frame::new()
                        .fill(SURFACE)
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(egui::Label::new(RichText::new(&d.text).font(font(13.0)).color(TEXT_DIM)).wrap());
                        });
                }
                ReminderKind::Mensaje => {
                    ui.label(RichText::new("🕓  Programar un mensaje").font(font_bold(18.0)));
                    ui.label(
                        RichText::new(format!("Se enviará en {title} a la hora elegida, como si lo escribieras vos."))
                            .font(font(12.5))
                            .color(TEXT_WEAK),
                    );
                    ui.add_space(8.0);
                    ui.add(
                        egui::TextEdit::multiline(&mut d.text)
                            .hint_text(
                                "ej. Recordatorio: mañana a las 10 es la apertura de sobres de la Licitación 45/2026",
                            )
                            .desired_rows(3)
                            .desired_width(f32::INFINITY)
                            .margin(Margin::symmetric(10, 8)),
                    );
                }
            }
            ui.add_space(10.0);
            if !d.custom {
                ui.label(RichText::new("¿Cuándo?").font(font_bold(12.5)).color(TEXT_DIM));
                let today = now.date_naive();
                let mut quick: Vec<(String, i64)> = vec![
                    ("En 30 minutos".into(), (now + Days::minutes(30)).timestamp_millis()),
                    ("En 1 hora".into(), (now + Days::hours(1)).timestamp_millis()),
                    ("En 3 horas".into(), (now + Days::hours(3)).timestamp_millis()),
                ];
                if now.hour() < 16 {
                    quick.push(("Hoy a las 17:00".into(), at_local(today, 17, 0)));
                }
                quick.push(("Mañana a las 9:00".into(), at_local(today + Days::days(1), 9, 0)));
                quick.push(("El lunes a las 9:00".into(), at_local(next_weekday(today, Weekday::Mon), 9, 0)));
                ui.horizontal_wrapped(|ui| {
                    for (label, due) in quick {
                        if quiet_button(ui, &label).clicked() {
                            save = Some(due);
                        }
                    }
                    if quiet_button(ui, "Otra fecha y hora…").clicked() {
                        d.custom = true;
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        calendar(ui, &mut d.date, &mut d.view, now.date_naive());
                    });
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Hora").font(font_bold(12.5)).color(TEXT_DIM));
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::DragValue::new(&mut d.hour)
                                    .range(0..=23)
                                    .custom_formatter(|v, _| format!("{v:02}")),
                            );
                            ui.label(":");
                            ui.add(
                                egui::DragValue::new(&mut d.minute)
                                    .range(0..=59)
                                    .speed(0.5)
                                    .custom_formatter(|v, _| format!("{v:02}")),
                            );
                        });
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(due_label(at_local(d.date, d.hour, d.minute)))
                                .font(font(12.5))
                                .color(TEXT_WEAK),
                        );
                    });
                });
            }
            let due = at_local(d.date, d.hour, d.minute);
            let future = due > store::now_ms();
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if d.custom {
                    let ok = future && !d.text.trim().is_empty();
                    let label = if d.kind == ReminderKind::Mensaje { "  Programar  " } else { "  Guardar  " };
                    if accent_button(ui, label, ok).clicked() {
                        save = Some(due);
                    }
                }
                if quiet_button(ui, "Cancelar").clicked() {
                    keep = false;
                }
                if d.custom && !future {
                    ui.label(RichText::new("Elegí una hora que no haya pasado").font(font(12.0)).color(DANGER));
                }
            });
        });
        if resp.should_close() {
            keep = false;
        }
        if let Some(due) = save {
            if !d.text.trim().is_empty() {
                d.text = d.text.trim().chars().take(MAX_TEXT_CHARS).collect();
                if d.kind == ReminderKind::Mensaje && self.input.trim() == d.text.trim() {
                    self.input.clear();
                }
                self.save_reminder(&d, due);
                keep = false;
            }
        }
        if keep {
            self.reminder = Some(d);
        }
    }
}
