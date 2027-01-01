//! Barra lateral: canales, grupos, personas, aviso de actualización y la tarjeta propia.

use super::*;

impl OfiChat {
    pub(super) fn sidebar(&mut self, ui: &mut egui::Ui, peers: &[PeerInfo]) {
        egui::TopBottomPanel::top("programas")
            .frame(Frame::new())
            .show_separator_line(false)
            .show_inside(ui, |ui| crate::vacaciones::pantalla::selector(ui, &mut self.programa, 0));
        egui::TopBottomPanel::bottom("me")
            .frame(Frame::new().inner_margin(Margin { top: 10, ..Default::default() }))
            .show_separator_line(false)
            .show_inside(ui, |ui| {
                self.update_card(ui);
                self.me_card(ui);
            });

        // Datos de la lista (se suelta el candado antes de dibujar).
        let (channels, people, groups, muted, previews) = {
            let st = self.store();
            let me = self.me;
            let last = |conv: &Conv| -> Option<(String, String)> {
                let m = st.messages(conv).last()?;
                let who = if m.author == me {
                    "Vos: ".to_string()
                } else if matches!(conv, Conv::Dm(..)) {
                    String::new()
                } else {
                    format!("{}: ", m.author_name.split_whitespace().next().unwrap_or("Alguien"))
                };
                Some((format!("{who}{}", m.preview()), list_time(m.ts)))
            };
            let mut previews: HashMap<Conv, (String, String)> = HashMap::new();
            for conv in st
                .channels
                .keys()
                .map(|id| Conv::Channel(id.clone()))
                .chain(st.my_groups().into_iter().map(|(id, _)| Conv::Group(id)))
            {
                if let Some(p) = last(&conv) {
                    previews.insert(conv, p);
                }
            }
            for id in peers.iter().map(|p| p.id).chain(st.dm_peers()) {
                let conv = Conv::dm(me, id);
                if let Some(p) = last(&conv) {
                    previews.insert(conv, p);
                }
            }
            let mut ids: Vec<&String> = st.channels.keys().collect();
            ids.sort_by_key(|id| (id.as_str() != "general", id.as_str() != "avisos", id.to_string()));
            let channels: Vec<(Conv, String, usize, bool)> = ids
                .into_iter()
                .map(|id| {
                    let conv = Conv::Channel(id.clone());
                    let (n, mention) = st.unread(&conv);
                    (conv, id.clone(), n, mention)
                })
                .collect();
            let mut people: Vec<(u64, String, Option<Status>, usize)> = peers
                .iter()
                .map(|p| (p.id, p.name.clone(), Some(p.status), st.unread(&Conv::dm(self.me, p.id)).0))
                .collect();
            for id in st.dm_peers() {
                if !peers.iter().any(|p| p.id == id) {
                    let name = st.name_of(id).unwrap_or("Alguien").to_string();
                    people.push((id, name, None, st.unread(&Conv::dm(self.me, id)).0));
                }
            }
            people.sort_by_key(|(_, name, status, _)| (status.is_none(), name.to_lowercase()));
            let groups: Vec<(Conv, String, usize, bool)> = st
                .my_groups()
                .into_iter()
                .map(|(id, g)| {
                    let conv = Conv::Group(id);
                    let (n, mention) = st.unread(&conv);
                    (conv, g.name, n, mention)
                })
                .collect();
            (channels, people, groups, st.cfg.muted.clone(), previews)
        };
        // Sin mensajes todavía: un texto tenue, para que todas las filas midan lo mismo.
        let preview_or = |conv: &Conv, empty: &str| {
            previews.get(conv).cloned().unwrap_or_else(|| (empty.to_string(), String::new()))
        };

        egui::CentralPanel::default().frame(Frame::new()).show_inside(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    section_label(ui, "CANALES");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let plus = ui
                            .add(PlusButton)
                            .on_hover_text("Crear un canal")
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if plus.clicked() {
                            self.new_channel = Some(String::new());
                        }
                    });
                });
                for (conv, id, unread, mention) in channels {
                    let m = muted.contains(&conv.key());
                    let pv = preview_or(&conv, "Sin mensajes todavía");
                    let resp = sidebar_row(ui, self.current == conv, unread, mention, m, RowIcon::Hash, &id, Some(&pv));
                    self.mute_menu(&resp, &conv, m);
                    if resp.clicked() {
                        self.select(conv);
                    }
                }

                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    section_label(ui, "GRUPOS");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let plus = ui
                            .add(PlusButton)
                            .on_hover_text("Crear un grupo privado")
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if plus.clicked() {
                            self.group_edit = Some(GroupDraft {
                                id: None,
                                name: String::new(),
                                members: BTreeSet::new(),
                                filter: String::new(),
                                confirm_leave: false,
                            });
                        }
                    });
                });
                if groups.is_empty() {
                    ui.label(
                        RichText::new("Conversaciones privadas con varias personas. Creá uno con +.")
                            .font(font(12.5))
                            .color(TEXT_WEAK),
                    );
                }
                for (conv, name, unread, mention) in groups {
                    let m = muted.contains(&conv.key());
                    let pv = preview_or(&conv, "Grupo privado");
                    let resp =
                        sidebar_row(ui, self.current == conv, unread, mention, m, RowIcon::Group, &name, Some(&pv));
                    self.mute_menu(&resp, &conv, m);
                    if resp.clicked() {
                        self.select(conv);
                    }
                }

                ui.add_space(14.0);
                let online = people.iter().filter(|p| p.2.is_some()).count();
                section_label(ui, &format!("PERSONAS — {online} EN LÍNEA"));
                ui.add_space(2.0);
                if people.is_empty() {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Buscando compañeros en la red…").font(font(13.0)).italics().color(TEXT_WEAK),
                    );
                }
                for (id, name, status, unread) in people {
                    let conv = Conv::dm(self.me, id);
                    let icon = RowIcon::Person(id, &name, status.map(status_color));
                    let m = muted.contains(&conv.key());
                    let note = peers.iter().find(|p| p.id == id).map(|p| p.note.clone()).unwrap_or_default();
                    let empty = match status {
                        Some(s) if !note.is_empty() => format!("{} · {note}", s.label()),
                        Some(s) => s.label().to_string(),
                        None => "Desconectado".to_string(),
                    };
                    let pv = preview_or(&conv, &empty);
                    let resp = sidebar_row(ui, self.current == conv, unread, false, m, icon, &name, Some(&pv));
                    let resp = match status {
                        Some(s) if !note.is_empty() => resp.on_hover_text(format!("{} · {note}", s.label())),
                        Some(s) => resp.on_hover_text(s.label()),
                        None => resp.on_hover_text("Desconectado · le llegarán tus mensajes al conectarse"),
                    };
                    self.mute_menu(&resp, &conv, m);
                    if resp.clicked() {
                        self.select(conv);
                    }
                }
            });
        });
    }

    /// Clic derecho en una conversación de la lista: silenciar o volver a avisar.
    pub(super) fn mute_menu(&mut self, resp: &egui::Response, conv: &Conv, muted: bool) {
        resp.context_menu(|ui| {
            let label = if muted { "Volver a recibir avisos" } else { "Silenciar avisos" };
            if ui.button(label).clicked() {
                self.store().set_muted(conv, !muted);
                ui.close_menu();
            }
        });
    }

    pub(super) fn update_card(&mut self, ui: &mut egui::Ui) {
        let status = self.core.net.update_status();
        let offer = self.core.net.best_update();
        if matches!(status, UpdateStatus::Idle) && offer.is_none() {
            return;
        }
        let failed = matches!(status, UpdateStatus::Failed(_));
        let tint = if failed { DANGER } else { ACCENT };
        Frame::new()
            .fill(tint.gamma_multiply(0.14))
            .stroke(Stroke::new(1.0_f32, tint.gamma_multiply(0.6)))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 4.0;
                match status {
                    UpdateStatus::Idle => {
                        let (id, from, version) = offer.expect("comprobado arriba");
                        ui.label(RichText::new(format!("Nueva versión {version}")).font(font_bold(14.5)));
                        ui.label(
                            RichText::new(format!("Disponible desde el PC de {from}")).font(font(12.0)).color(TEXT_DIM),
                        );
                        ui.add_space(4.0);
                        ui.spacing_mut().button_padding.x = 0.0;
                        let w = ui.available_width();
                        let resp = ui.add_sized(
                            [w, 34.0],
                            egui::Button::new(RichText::new("Actualizar ahora").font(font_bold(14.0)).color(ON_ACCENT))
                                .fill(ACCENT)
                                .corner_radius(CornerRadius::same(10)),
                        );
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            let store = self.core.store.clone();
                            self.core.net.start_update(id, move || store.lock().unwrap().save());
                        }
                    }
                    UpdateStatus::Downloading { from, progress } => {
                        ui.label(RichText::new("Descargando actualización…").font(font_bold(14.5)));
                        ui.label(
                            RichText::new(format!("Desde {from} · {:.0}%", progress * 100.0))
                                .font(font(12.0))
                                .color(TEXT_DIM),
                        );
                        ui.add_space(4.0);
                        ui.add(egui::ProgressBar::new(progress).desired_height(6.0).fill(ACCENT));
                    }
                    UpdateStatus::Installing => {
                        ui.label(RichText::new("Instalando y reiniciando…").font(font_bold(14.5)));
                        ui.label(
                            RichText::new("La app se abrirá de nuevo en un momento").font(font(12.0)).color(TEXT_DIM),
                        );
                    }
                    UpdateStatus::Failed(e) => {
                        ui.label(RichText::new("No se pudo actualizar").font(font_bold(14.5)).color(DANGER));
                        ui.label(RichText::new(e).font(font(12.0)).color(TEXT_DIM));
                        ui.add_space(4.0);
                        if quiet_button(ui, "Entendido").clicked() {
                            self.core.net.reset_update();
                        }
                    }
                }
            });
        ui.add_space(8.0);
    }

    pub(super) fn me_card(&mut self, ui: &mut egui::Ui) {
        let status = self.core.effective_status();
        let auto_away = self.core.auto_away.load(Ordering::Relaxed);
        let (name, seen, note) = {
            let st = self.store();
            (st.cfg.name.clone(), st.cfg.profile_seen, st.cfg.status_note.clone())
        };
        Frame::new()
            .fill(SURFACE)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::same(6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    // Todo el bloque (foto, nombre, estado) abre "Tu perfil".
                    let w = ui.available_width() - 38.0;
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 48.0), Sense::click());
                    let hovered = resp.hovered();
                    let p = ui.painter();
                    if hovered {
                        p.rect_filled(r, CornerRadius::same(10), SURFACE_HI);
                    }
                    let c = pos2(r.left() + 26.0, r.center().y);
                    paint_avatar(p, c, 19.0, self.me, &name, false);
                    paint_status_dot(p, c, 19.0, if hovered { SURFACE_HI } else { SURFACE }, status_color(status));
                    let x = r.left() + 54.0;
                    let text_w = r.right() - x - 22.0;
                    let title = p.layout_no_wrap(name.clone(), font_bold(14.5), TEXT);
                    let title_rect = egui::Rect::from_min_size(pos2(x, r.top() + 6.0), vec2(text_w, 20.0));
                    p.with_clip_rect(title_rect).galley(title_rect.min, title, TEXT);
                    let (sub, color) = if !seen {
                        ("Completá tu perfil".to_string(), ACCENT_HOVER)
                    } else if auto_away {
                        ("Ausente (automático)".to_string(), TEXT_WEAK)
                    } else if !note.is_empty() {
                        (format!("{} · {note}", status.label()), TEXT_WEAK)
                    } else {
                        (status.label().to_string(), TEXT_WEAK)
                    };
                    let sub_rect = egui::Rect::from_min_size(pos2(x, r.top() + 26.0), vec2(text_w, 18.0));
                    p.with_clip_rect(sub_rect).text(
                        pos2(x, r.top() + 34.0),
                        Align2::LEFT_CENTER,
                        sub,
                        font(12.0),
                        color,
                    );
                    if hovered || !seen {
                        let col = if seen { TEXT_DIM } else { ACCENT_HOVER };
                        icons::paint(p, pos2(r.right() - 14.0, r.center().y), 15.0, Icon::Pencil, col);
                    }
                    let resp = resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Tu perfil: nombre, foto y estado");
                    if resp.clicked() {
                        self.open_profile();
                    }
                    if icon_button(ui, "⚙", "Configuración", self.settings.is_some()).clicked() {
                        self.settings = Some(SettingsDraft {
                            new_ip: String::new(),
                            autostart: platform::autostart_enabled(),
                            error: None,
                        });
                    }
                });
            });
    }

    pub(super) fn open_profile(&mut self) {
        let name = self.my_name();
        self.store().mark_profile_seen();
        let note = self.store().cfg.status_note.clone();
        self.profile = Some(ProfileDraft { name, note, error: None });
    }

    /// Recarga las fotos de perfil si alguna cambió.
    pub(super) fn load_avatars(&mut self, ctx: &egui::Context) {
        let generation = self.store().avatars_gen;
        if generation == self.avatar_gen {
            return;
        }
        self.avatar_gen = generation;
        let list: Vec<(u64, Vec<u8>)> = {
            let st = self.store();
            st.avatars().into_iter().filter_map(|(id, _)| st.avatar_png(id).map(|png| (id, png))).collect()
        };
        let map =
            list.into_iter().filter_map(|(id, png)| images::avatar_texture(ctx, id, &png).map(|t| (id, t))).collect();
        set_avatar_textures(map);
    }
}
