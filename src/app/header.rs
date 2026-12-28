//! Cabecera de la conversación y los paneles que abre (búsqueda y recordatorios).

use super::*;

impl OfiChat {
    pub(super) fn header(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, peers: &[PeerInfo]) {
        let mut actions = Vec::new();
        let store = self.core.store.clone();
        let st = store.lock().unwrap();
        let title = self.conv_title(&st, &self.current);
        let pinned: Vec<&Message> = st.messages(&self.current).iter().filter(|m| m.pinned.v && !m.deleted.v).collect();
        let reminders = st.cfg.reminders.len();
        let muted_here = st.is_muted(&self.current);
        let mut mute_toggle = false;
        let readonly = match &self.current {
            Conv::Channel(id) => st.channel_meta(id).readonly,
            Conv::Dm(..) | Conv::Group(_) => false,
        };
        let group = match &self.current {
            Conv::Group(id) => st.group(*id).cloned(),
            _ => None,
        };

        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
            let p = ui.painter();
            let subtitle = match self.current.other(self.me) {
                None if group.is_some() => {
                    p.rect_filled(r, CornerRadius::same(19), VIOLET.gamma_multiply(0.35));
                    icons::paint(p, r.center(), 22.0, Icon::Users, TEXT);
                    let g = group.as_ref().expect("grupo");
                    let online =
                        g.members.iter().filter(|m| **m != self.me && peers.iter().any(|p| p.id == **m)).count();
                    format!("Grupo privado · {} integrantes · {online} en línea", g.members.len())
                }
                None => {
                    p.rect_filled(r, CornerRadius::same(10), SURFACE_HI);
                    icons::paint(p, r.center(), 20.0, if readonly { Icon::Lock } else { Icon::Hash }, TEXT_DIM);
                    let who = match peers.len() {
                        0 => "nadie más conectado todavía".to_string(),
                        1 => "1 compañero en línea".to_string(),
                        n => format!("{n} compañeros en línea"),
                    };
                    if readonly {
                        format!("Canal de solo lectura · {who}")
                    } else {
                        format!("Canal · {who}")
                    }
                }
                Some(other) => {
                    let online = peers.iter().find(|p| p.id == other);
                    paint_avatar(p, r.center(), 19.0, other, &title, online.is_none());
                    match online {
                        Some(o) => {
                            paint_status_dot(p, r.center(), 19.0, BG, status_color(o.status));
                            let lock = if o.secure { " · cifrada" } else { "" };
                            if o.note.is_empty() {
                                format!("{} · conversación privada{lock}", o.status.label())
                            } else {
                                format!("{} · {}", o.status.label(), o.note)
                            }
                        }
                        None => "Desconectado · recibirá tus mensajes al conectarse".into(),
                    }
                }
            };
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new(&title).font(font_bold(17.0)));
                ui.label(RichText::new(subtitle).font(font(12.0)).color(TEXT_WEAK));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, "🔍", "Buscar en todas las conversaciones", self.side == Side::Search).clicked() {
                    self.side = if self.side == Side::Search { Side::None } else { Side::Search };
                    self.search_focus = true;
                }
                let tip = match reminders {
                    0 => "Recordatorios y mensajes programados".to_string(),
                    n => format!("Recordatorios y mensajes programados ({n})"),
                };
                let rem = icon_button(ui, "⏰", &tip, self.side == Side::Reminders);
                if reminders > 0 {
                    paint_badge(ui.painter(), rem.rect.right_top() + vec2(4.0, 6.0), &count_text(reminders), VIOLET);
                }
                if rem.clicked() {
                    self.side = if self.side == Side::Reminders { Side::None } else { Side::Reminders };
                }
                let (icon, tip) = if muted_here {
                    ("🔕", "Silenciada: no te avisa salvo que te mencionen · clic para volver a recibir avisos")
                } else {
                    ("🔔", "Silenciar los avisos de esta conversación")
                };
                if icon_button(ui, icon, tip, muted_here).clicked() {
                    mute_toggle = true;
                }
                if !pinned.is_empty() {
                    let tip = format!("{} mensaje(s) fijado(s)", pinned.len());
                    if icon_button(ui, "📌", &tip, self.show_pins).clicked() {
                        self.show_pins = !self.show_pins;
                    }
                }
                if let Conv::Channel(id) = &self.current {
                    if icon_button(ui, "⋯", "Ajustes del canal: quién puede publicar", self.perms.is_some()).clicked()
                    {
                        self.perms = Some(PermsDraft { channel: id.clone(), add: None });
                    }
                }
                if let (Conv::Group(id), Some(g)) = (&self.current, &group) {
                    if icon_button(ui, "⋯", "Ajustes del grupo: nombre e integrantes", self.group_edit.is_some())
                        .clicked()
                    {
                        let members = g.members.iter().copied().filter(|m| *m != self.me).collect();
                        self.group_edit = Some(GroupDraft {
                            id: Some(*id),
                            name: g.name.clone(),
                            members,
                            filter: String::new(),
                            confirm_leave: false,
                        });
                    }
                }
            });
        });

        // Avisos fijados
        if let Some(latest) = pinned.last() {
            ui.add_space(8.0);
            if self.show_pins {
                Frame::new()
                    .fill(AMBER.gamma_multiply(0.10))
                    .stroke(Stroke::new(1.0_f32, AMBER.gamma_multiply(0.4)))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new(format!("FIJADOS EN {}", title.to_uppercase()))
                                .font(font_bold(11.5))
                                .color(AMBER),
                        );
                        for m in pinned.iter().rev() {
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.set_max_width(ui.available_width() - 150.0);
                                    ui.add(egui::Label::new(RichText::new(m.preview()).font(font(13.5))).wrap());
                                    ui.label(
                                        RichText::new(format!("{} · {}", m.author_name, short_datetime(m.ts)))
                                            .font(font(11.5))
                                            .color(TEXT_WEAK),
                                    );
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if quiet_button(ui, "Desfijar").clicked() {
                                        actions.push(Action::Pin(m.conv.clone(), m.id, false));
                                    }
                                    if quiet_button(ui, "Ir").clicked() {
                                        actions.push(Action::Jump(m.conv.clone(), m.id));
                                    }
                                });
                            });
                        }
                    });
            } else {
                let text = latest.preview().replace('\n', " ");
                let extra = if pinned.len() > 1 { format!("   +{} más", pinned.len() - 1) } else { String::new() };
                let resp = Frame::new()
                    .fill(AMBER.gamma_multiply(0.10))
                    .stroke(Stroke::new(1.0_f32, AMBER.gamma_multiply(0.4)))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                            icons::paint(ui.painter(), r.center(), 16.0, Icon::Pin, AMBER);
                            ui.add(egui::Label::new(RichText::new(text).font(font(13.5)).color(TEXT)).truncate());
                            if !extra.is_empty() {
                                ui.label(RichText::new(&extra).font(font(12.0)).color(AMBER));
                            }
                        });
                    })
                    .response
                    .interact(Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Ver los mensajes fijados");
                if resp.clicked() {
                    self.show_pins = true;
                }
            }
        }
        drop(st);
        if mute_toggle {
            actions.push(Action::Mute(self.current.clone(), !muted_here));
        }
        for a in actions {
            self.apply(ctx, a);
        }
    }

    pub(super) fn search_panel(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let mut close = false;
        let mut actions = Vec::new();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Buscar").font(font_bold(16.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, "✕", "Cerrar", false).clicked() {
                    close = true;
                }
            });
        });
        ui.add_space(6.0);
        let resp = ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .hint_text("Palabra, expediente, archivo o persona…")
                .desired_width(f32::INFINITY)
                .margin(Margin::symmetric(10, 8)),
        );
        if self.search_focus {
            resp.request_focus();
            self.search_focus = false;
        }
        let query = self.search.clone();
        ui.add_space(8.0);

        let hits = self.store().search(&query, 200);
        if query.trim().chars().count() < 2 {
            ui.label(
                RichText::new(
                    "Escribí al menos 2 letras. Se busca en todos los canales y privados guardados en tu PC.",
                )
                .font(font(12.5))
                .color(TEXT_WEAK),
            );
        } else if hits.is_empty() {
            ui.label(RichText::new("Sin resultados.").font(font(13.0)).color(TEXT_WEAK));
        } else {
            ui.label(RichText::new(format!("{} resultado(s)", hits.len())).font(font(12.0)).color(TEXT_WEAK));
            ui.add_space(4.0);
            let titles: Vec<String> = {
                let st = self.store();
                hits.iter().map(|h| self.conv_title(&st, &h.conv)).collect()
            };
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (h, conv_title) in hits.iter().zip(titles) {
                    let resp = Frame::new()
                        .fill(SURFACE)
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(conv_title).font(font_bold(12.5)).color(ACCENT_HOVER));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(short_datetime(h.ts)).font(font_mono(11.5)).color(TEXT_WEAK),
                                    );
                                });
                            });
                            ui.label(RichText::new(&h.author).font(font_bold(13.0)).color(name_color(&h.author)));
                            ui.add(egui::Label::new(RichText::new(&h.snippet).font(font(13.0)).color(TEXT_DIM)).wrap());
                        })
                        .response
                        .interact(Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if resp.clicked() {
                        actions.push(Action::Jump(h.conv.clone(), h.id));
                    }
                    ui.add_space(6.0);
                }
            });
        }
        if close {
            self.side = Side::None;
        }
        for a in actions {
            self.apply(ctx, a);
        }
    }

    pub(super) fn reminders_panel(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let mut actions = Vec::new();
        let mut cancel = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Recordatorios").font(font_bold(16.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, "✕", "Cerrar", false).clicked() {
                    self.side = Side::None;
                }
            });
        });
        ui.label(
            RichText::new("Tus recordatorios y los mensajes que la app enviará sola. Funcionan con la app abierta (también en la bandeja); si estaba cerrada, se cumplen al abrirla.")
                .font(font(12.0))
                .color(TEXT_WEAK),
        );
        ui.add_space(8.0);
        if self.core.can_post(&self.current)
            && quiet_button(ui, "🕓  Programar un mensaje en esta conversación").clicked()
        {
            let text = self.input.trim().to_string();
            self.reminder = Some(self.reminder_for(ReminderKind::Mensaje, self.current.clone(), None, text));
        }
        ui.add_space(8.0);
        let (list, titles): (Vec<Reminder>, Vec<String>) = {
            let st = self.store();
            let list = st.cfg.reminders.clone();
            let titles = list.iter().map(|r| self.conv_title(&st, &r.conv)).collect();
            (list, titles)
        };
        if list.is_empty() {
            ui.label(
                RichText::new(
                    "No hay nada pendiente. Para que te recuerde un mensaje, pasá el mouse sobre él y tocá ⏰.",
                )
                .font(font(12.5))
                .color(TEXT_WEAK),
            );
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (r, title) in list.iter().zip(titles) {
                Frame::new().fill(SURFACE).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(10)).show(
                    ui,
                    |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let (kind, color) = match r.kind {
                            ReminderKind::Recordatorio => ("⏰  RECORDATORIO", VIOLET),
                            ReminderKind::Mensaje => ("🕓  MENSAJE PROGRAMADO", ACCENT_HOVER),
                        };
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(kind).font(font_bold(11.0)).color(color));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(due_label(r.due)).font(font_bold(12.0)).color(TEXT));
                            });
                        });
                        ui.label(RichText::new(&title).font(font(12.0)).color(TEXT_WEAK));
                        ui.add(egui::Label::new(RichText::new(&r.text).font(font(13.0)).color(TEXT_DIM)).wrap());
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if quiet_button(ui, "Cancelar").clicked() {
                                cancel = Some(r.id);
                            }
                            if let Some(id) = r.msg_id {
                                if quiet_button(ui, "Ver mensaje").clicked() {
                                    actions.push(Action::Jump(r.conv.clone(), id));
                                }
                            } else if quiet_button(ui, "Ir").clicked() {
                                self.select(r.conv.clone());
                            }
                        });
                    },
                );
                ui.add_space(6.0);
            }
        });
        if let Some(id) = cancel {
            self.store().remove_reminder(id);
        }
        for a in actions {
            self.apply(ctx, a);
        }
    }
}
