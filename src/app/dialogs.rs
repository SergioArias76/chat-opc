//! Ventanas emergentes de avisos y configuración: perfil, urgentes, novedades, ajustes, permisos y confirmaciones.

use super::*;

impl OfiChat {
    pub(super) fn dialogs(&mut self, ctx: &egui::Context) {
        self.dialog_new_channel(ctx);
        self.dialog_group(ctx);
        self.dialog_news(ctx);
        self.dialog_profile(ctx);
        self.dialog_urgent(ctx);
        self.dialog_delete_channel(ctx);
        self.dialog_poll(ctx);
        self.dialog_gif(ctx);
        self.dialog_delete(ctx);
        self.dialog_reminder(ctx);
        self.dialog_perms(ctx);
        self.dialog_settings(ctx);
        self.dialog_pending(ctx);
    }

    pub(super) fn dialog_profile(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.profile.take() else { return };
        let mut keep = true;
        let auto_away = self.core.auto_away.load(Ordering::Relaxed);
        let (chosen, notify_channels) = {
            let st = self.store();
            (st.cfg.status, st.cfg.notify_channels)
        };
        let has_photo = has_avatar(self.me);
        let resp = modal(ctx, Id::new("perfil")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(RichText::new("Tu perfil").font(font_bold(19.0)));
            ui.label(RichText::new("Así te ven tus compañeros en el chat.").font(font(13.0)).color(TEXT_WEAK));
            ui.add_space(14.0);

            // Foto
            ui.horizontal(|ui| {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(84.0), Sense::click());
                let shown = if d.name.trim().is_empty() { "?" } else { d.name.trim() };
                paint_avatar(ui.painter(), r.center(), 42.0, self.me, shown, false);
                let hovered = resp.hovered();
                // Botón de cámara sobre la foto.
                let cam = pos2(r.right() - 12.0, r.bottom() - 12.0);
                ui.painter().circle_filled(cam, 14.0, if hovered { ACCENT_HOVER } else { ACCENT });
                ui.painter().circle_stroke(cam, 14.0, Stroke::new(3.0_f32, SURFACE));
                icons::paint(ui.painter(), cam, 15.0, Icon::Image, ON_ACCENT);
                let pick =
                    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Elegir una foto").clicked();
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    // Centrado con la foto (84 px): botón de 30 + enlace "Quitar foto".
                    ui.add_space(if has_photo { 14.0 } else { 27.0 });
                    let label = if has_photo { "Cambiar foto…" } else { "Subir una foto…" };
                    if quiet_button(ui, label).clicked() || pick {
                        let file = rfd::FileDialog::new()
                            .set_title("Elegí tu foto de perfil")
                            .add_filter("Imágenes", &["jpg", "jpeg", "png", "bmp", "gif"])
                            .pick_file();
                        if let Some(path) = file {
                            d.error = match std::fs::metadata(&path) {
                                Ok(m) if m.len() > 40 * 1024 * 1024 => {
                                    Some("La imagen es muy grande (más de 40 MB).".into())
                                }
                                _ => match std::fs::read(&path) {
                                    Ok(bytes) => self.core.set_my_avatar(Some(&bytes)).err(),
                                    Err(e) => Some(format!("No se pudo abrir la imagen: {e}")),
                                },
                            };
                        }
                    }
                    if has_photo
                        && ui
                            .add(
                                egui::Button::new(RichText::new("Quitar foto").font(font(12.5)).color(TEXT_WEAK))
                                    .frame(false),
                            )
                            .clicked()
                    {
                        d.error = self.core.set_my_avatar(None).err();
                    }
                });
            });
            if let Some(e) = &d.error {
                ui.add_space(4.0);
                ui.label(RichText::new(e).font(font(12.5)).color(DANGER));
            }
            ui.add_space(14.0);

            // Nombre
            ui.label(RichText::new("Tu nombre").font(font_bold(12.5)).color(TEXT_DIM));
            ui.add(
                egui::TextEdit::singleline(&mut d.name)
                    .hint_text("Nombre y apellido")
                    .char_limit(40)
                    .desired_width(f32::INFINITY)
                    .margin(Margin::symmetric(10, 8)),
            );
            ui.label(
                RichText::new("Ej.: «Ana Gómez». Es el nombre que aparece en tus mensajes.")
                    .font(font(11.5))
                    .color(TEXT_WEAK),
            );
            ui.add_space(14.0);

            // Estado
            ui.label(RichText::new("Estado").font(font_bold(12.5)).color(TEXT_DIM));
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for s in Status::ALL {
                    let on = chosen == s && !auto_away;
                    let resp = {
                        let galley = ui.painter().layout_no_wrap(s.label().to_string(), font(13.0), TEXT);
                        let size = vec2(galley.size().x + 34.0, 32.0);
                        let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                        let fill = if on {
                            status_color(s).gamma_multiply(0.18)
                        } else if resp.hovered() {
                            SURFACE_HI
                        } else {
                            BG
                        };
                        let stroke = if on { status_color(s) } else { BORDER };
                        ui.painter().rect(
                            r,
                            CornerRadius::same(16),
                            fill,
                            Stroke::new(1.0_f32, stroke),
                            egui::StrokeKind::Inside,
                        );
                        ui.painter().circle_filled(pos2(r.left() + 15.0, r.center().y), 4.5, status_color(s));
                        ui.painter().galley(
                            pos2(r.left() + 26.0, r.center().y - galley.size().y / 2.0),
                            galley,
                            if on { TEXT } else { TEXT_DIM },
                        );
                        resp
                    };
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.store().set_status(s);
                        self.core.auto_away.store(false, Ordering::Relaxed);
                        self.core.net.set_status(s);
                    }
                }
            });
            ui.add_space(6.0);
            ui.add(
                egui::TextEdit::singleline(&mut d.note)
                    .hint_text("Mensaje de estado, ej. «Vuelvo 15 hs»")
                    .char_limit(60)
                    .desired_width(f32::INFINITY)
                    .margin(Margin::symmetric(10, 8)),
            );
            let away = if auto_away { "Ahora estás Ausente porque no usaste el PC. " } else { "" };
            ui.label(
                RichText::new(format!("{away}Tras 10 min sin usar el PC pasás a Ausente solo."))
                    .font(font(11.5))
                    .color(TEXT_WEAK),
            );
            ui.add_space(14.0);

            // Avisos
            let mut all = notify_channels;
            if ui.add(Switch { on: &mut all, text: "Avisarme de todos los mensajes" }).changed() {
                self.store().set_notify_channels(all);
            }
            ui.label(RichText::new("Apagado: solo privados, grupos y @menciones.").font(font(11.5)).color(TEXT_WEAK));
            ui.add_space(14.0);

            let n: String = d.name.trim().chars().take(40).collect();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if accent_button(ui, "  Listo  ", !n.is_empty()).clicked() {
                    keep = false;
                }
            });
        });
        if resp.should_close() {
            keep = false;
        }
        if !keep {
            let note: String = d.note.trim().chars().take(60).collect();
            if note != self.store().cfg.status_note {
                self.store().set_status_note(&note);
                self.core.net.set_note(note);
            }
            let n: String = d.name.trim().chars().take(40).collect();
            if !n.is_empty() && n != self.my_name() {
                self.store().set_my_name(&n);
                self.core.net.set_name(n.clone());
                self.name_edit = n;
            }
            return;
        }
        self.profile = Some(d);
    }

    /// Aviso urgente que todavía no confirmé: se muestra hasta tocar "Leído".
    pub(super) fn dialog_urgent(&mut self, ctx: &egui::Context) {
        // De a una ventana: el aviso aparece apenas se cierran las novedades.
        if !self.news.is_empty() {
            return;
        }
        let pending = {
            let st = self.store();
            st.pending_urgent().map(|m| {
                let place = match &m.conv {
                    Conv::Channel(id) => format!("en #{id}"),
                    Conv::Group(id) => {
                        format!("en el grupo «{}»", st.group(*id).map(|g| g.name.as_str()).unwrap_or(""))
                    }
                    Conv::Dm(..) => "en privado".into(),
                };
                (
                    m.conv.clone(),
                    m.id,
                    m.author,
                    m.author_name.clone(),
                    m.text().unwrap_or_default().to_string(),
                    place,
                    m.ts,
                )
            })
        };
        let Some((conv, id, author, author_name, text, place, ts)) = pending else { return };
        let mut ack = false;
        let mut go = false;
        modal(ctx, Id::new(("urgente", id))).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::same(12), DANGER.gamma_multiply(0.2));
                icons::paint(ui.painter(), r.center(), 24.0, Icon::Alert, DANGER);
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(RichText::new("Aviso urgente").font(font_bold(19.0)).color(DANGER));
                    ui.label(RichText::new(format!("{place} · {}", time_label(ts))).font(font(13.0)).color(TEXT_WEAK));
                });
            });
            ui.add_space(12.0);
            Frame::new()
                .fill(BG)
                .stroke(Stroke::new(1.0_f32, DANGER.gamma_multiply(0.5)))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
                        paint_avatar(ui.painter(), r.center(), 14.0, author, &author_name, false);
                        ui.label(RichText::new(&author_name).font(font_bold(14.0)).color(name_color(&author_name)));
                    });
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        ui.add(
                            egui::Label::new(RichText::new(&text).font(font(15.0)).color(TEXT)).wrap().selectable(true),
                        );
                    });
                });
            ui.add_space(14.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let b = egui::Button::new(RichText::new("  Leído  ").font(font_bold(14.0)).color(ON_DANGER))
                    .fill(DANGER)
                    .corner_radius(CornerRadius::same(10))
                    .min_size(vec2(0.0, 34.0));
                if ui.add(b).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    ack = true;
                }
                if quiet_button(ui, "Ir al mensaje").clicked() {
                    ack = true;
                    go = true;
                }
            });
        });
        if ack {
            self.core.ack_urgent(&conv, id);
        }
        if go {
            self.apply(ctx, Action::Jump(conv, id));
        }
    }

    pub(super) fn dialog_news(&mut self, ctx: &egui::Context) {
        if self.news.is_empty() {
            return;
        }
        let mut close = false;
        let resp = modal(ctx, Id::new("novedades")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::same(12), ACCENT.gamma_multiply(0.22));
                icons::paint(ui.painter(), r.center(), 24.0, Icon::Sparkle, ACCENT_HOVER);
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(RichText::new("OPC se actualizó").font(font_bold(19.0)));
                    ui.label(
                        RichText::new(format!("Ahora tenés la versión {}", env!("CARGO_PKG_VERSION")))
                            .font(font(13.0))
                            .color(TEXT_WEAK),
                    );
                });
            });
            ui.add_space(14.0);
            egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show(ui, |ui| {
                for (i, v) in self.news.iter().enumerate() {
                    if i > 0 {
                        ui.add_space(10.0);
                    }
                    let label = if i == 0 {
                        format!("NOVEDADES DE LA {}", v.version)
                    } else {
                        format!("TAMBIÉN EN LA {}", v.version)
                    };
                    section_label(ui, &label);
                    ui.add_space(4.0);
                    for (icon, text) in v.items {
                        Frame::new()
                            .fill(BG)
                            .stroke(Stroke::new(1.0_f32, BORDER))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let (r, _) = ui.allocate_exact_size(vec2(30.0, 22.0), Sense::hover());
                                    match Icon::from_glyph(icon) {
                                        Some(i) => icons::paint(ui.painter(), r.center(), 20.0, i, ACCENT_HOVER),
                                        None => {
                                            ui.painter().text(
                                                r.center(),
                                                Align2::CENTER_CENTER,
                                                *icon,
                                                font(17.0),
                                                TEXT,
                                            );
                                        }
                                    }
                                    ui.add(egui::Label::new(RichText::new(*text).font(font(14.0)).color(TEXT)).wrap());
                                });
                            });
                        ui.add_space(4.0);
                    }
                }
            });
            ui.add_space(10.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if accent_button(ui, "  ¡Entendido!  ", true).clicked() {
                    close = true;
                }
            });
        });
        if close || resp.should_close() {
            self.news.clear();
        }
    }

    pub(super) fn dialog_delete_channel(&mut self, ctx: &egui::Context) {
        let Some(channel) = self.confirm_delete_channel.clone() else { return };
        let mut close = false;
        let resp = modal(ctx, Id::new("eliminar-canal")).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.label(RichText::new(format!("¿Eliminar #{channel}?")).font(font_bold(18.0)));
            ui.add_space(6.0);
            ui.label(
                RichText::new("Se borra para toda la oficina, con todos sus mensajes, y no se puede deshacer. Los archivos que alguien ya descargó siguen en su PC.")
                    .font(font(13.5))
                    .color(TEXT_DIM),
            );
            ui.add_space(14.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if danger_button(ui, "  Eliminar canal  ").clicked() {
                    if self.core.delete_channel(&channel) && self.current == Conv::Channel(channel.clone()) {
                        self.select(Conv::general());
                    }
                    close = true;
                }
                if quiet_button(ui, "Cancelar").clicked() {
                    close = true;
                }
            });
        });
        if close || resp.should_close() {
            self.confirm_delete_channel = None;
        }
    }

    pub(super) fn dialog_delete(&mut self, ctx: &egui::Context) {
        let Some((conv, id)) = self.confirm_delete.clone() else { return };
        let preview = self.store().get(&conv, id).map(Message::preview).unwrap_or_default();
        let mut close = false;
        let resp = modal(ctx, Id::new("borrar-mensaje")).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.label(RichText::new("¿Borrar este mensaje?").font(font_bold(18.0)));
            ui.add_space(6.0);
            Frame::new().fill(SURFACE).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(10)).show(
                ui,
                |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(
                        egui::Label::new(
                            RichText::new(preview.chars().take(300).collect::<String>())
                                .font(font(13.5))
                                .color(TEXT_DIM),
                        )
                        .wrap(),
                    );
                },
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new("Se borra para todos: ya mismo en los PCs conectados y en los demás cuando se conecten.")
                    .font(font(12.5))
                    .color(TEXT_WEAK),
            );
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let del = ui
                    .add(
                        egui::Button::new(RichText::new("  Borrar  ").font(font_bold(14.0)).color(ON_DANGER))
                            .fill(DANGER)
                            .corner_radius(CornerRadius::same(10))
                            .min_size(vec2(0.0, 34.0)),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if del.clicked() {
                    self.core.edit_message(&conv, id, |m| m.set_deleted());
                    if matches!(&self.compose, Compose::Edit(c, i) if *c == conv && *i == id) {
                        self.cancel_compose();
                    }
                    close = true;
                }
                if quiet_button(ui, "Cancelar").clicked() {
                    close = true;
                }
            });
        });
        if close || resp.should_close() {
            self.confirm_delete = None;
        }
    }

    pub(super) fn dialog_settings(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.settings.take() else { return };
        let mut keep = true;
        let (tray_on, manual) = {
            let st = self.store();
            (st.cfg.tray, st.cfg.manual_peers.clone())
        };
        let peers = self.core.net.peers();
        let insecure: Vec<String> =
            peers.iter().filter(|p| !p.secure).map(|p| format!("{} (v{})", p.name, p.version)).collect();
        let resp = modal(ctx, Id::new("configuracion")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.label(RichText::new("Configuración").font(font_bold(18.0)));
            ui.add_space(10.0);

            ui.label(RichText::new("VENTANA").font(font_bold(11.5)).color(TEXT_WEAK));
            let mut t = tray_on;
            if ui.add_enabled(self.tray.is_some(), Switch { on: &mut t, text: "Al cerrar la ventana, seguir abierto junto al reloj" }).changed() {
                self.store().set_tray(t);
            }
            ui.label(RichText::new("Así te siguen llegando mensajes y avisos. Para salir del todo: clic derecho en el ícono → Salir.").font(font(12.0)).color(TEXT_WEAK));
            ui.add_space(6.0);
            let mut a = d.autostart;
            if ui.add(Switch { on: &mut a, text: "Abrir OPC al iniciar Windows (en la bandeja)" }).changed() {
                match platform::set_autostart(a) {
                    Ok(()) => d.autostart = a,
                    Err(e) => d.error = Some(format!("No se pudo cambiar el inicio automático: {e}")),
                }
            }

            ui.add_space(12.0);
            ui.label(RichText::new("CONEXIÓN MANUAL").font(font_bold(11.5)).color(TEXT_WEAK));
            ui.label(
                RichText::new("Para compañeros de otra oficina o subred que no aparecen solos. Con que uno de los dos agregue al otro alcanza.")
                    .font(font(12.0))
                    .color(TEXT_WEAK),
            );
            let mut remove = None;
            for (i, host) in manual.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(host).font(font(13.5)));
                    if ui.small_button("Quitar").clicked() {
                        remove = Some(i);
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut d.new_ip)
                        .hint_text("IP o nombre del PC, ej. 10.0.5.23")
                        .desired_width(280.0)
                        .margin(Margin::symmetric(10, 9)),
                );
                let host = d.new_ip.trim().to_string();
                let valid = !host.is_empty() && host.len() <= 100 && !host.contains(char::is_whitespace);
                if ui.add_enabled(valid, egui::Button::new("Agregar").min_size(vec2(0.0, 38.0))).clicked() {
                    let mut list = manual.clone();
                    if !list.iter().any(|h| h.eq_ignore_ascii_case(&host)) {
                        list.push(host);
                    }
                    self.store().set_manual_peers(list.clone());
                    self.core.net.set_manual_peers(list);
                    d.new_ip.clear();
                }
            });
            if let Some(i) = remove {
                let mut list = manual.clone();
                list.remove(i);
                self.store().set_manual_peers(list.clone());
                self.core.net.set_manual_peers(list);
            }

            ui.add_space(12.0);
            ui.label(RichText::new("SEGURIDAD").font(font_bold(11.5)).color(TEXT_WEAK));
            ui.label(RichText::new("🔒  Los mensajes y archivos viajan cifrados con los compañeros que tienen la versión 0.4 o posterior.").font(font(12.5)).color(TEXT_DIM));
            if !insecure.is_empty() {
                ui.label(
                    RichText::new(format!("Sin cifrar (versión anterior): {}. Pediles que actualicen.", insecure.join(", ")))
                        .font(font(12.0))
                        .color(AMBER),
                );
            }

            ui.add_space(12.0);
            ui.label(RichText::new(format!("Tu IP: {} · OPC v{}", self.my_ip, update::VERSION)).font(font(12.0)).color(TEXT_WEAK));
            if let Some(e) = &d.error {
                ui.label(RichText::new(e).font(font(12.0)).color(DANGER));
            }
            ui.add_space(10.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if accent_button(ui, "  Listo  ", true).clicked() {
                    keep = false;
                }
            });
        });
        if resp.should_close() {
            keep = false;
        }
        if keep {
            self.settings = Some(d);
        }
    }

    pub(super) fn dialog_perms(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.perms.take() else { return };
        let mut keep = true;
        let (meta, people) = {
            let st = self.store();
            let meta = st.channel_meta(&d.channel);
            let mut people: Vec<(u64, String)> = st.cfg.names.iter().map(|(id, n)| (*id, n.clone())).collect();
            for p in self.core.net.peers() {
                if !people.iter().any(|(id, _)| *id == p.id) {
                    people.push((p.id, p.name));
                }
            }
            people.retain(|(id, _)| !meta.admins.contains(id));
            people.push((self.me, format!("{} (vos)", st.cfg.name)));
            people.retain(|(id, _)| !meta.admins.contains(id));
            people.sort_by_key(|(_, n)| n.to_lowercase());
            (meta, people)
        };
        let can_manage = meta.can_manage(self.me);
        let can_delete = self.store().can_delete_channel(&d.channel, self.me);
        let admin_names: Vec<(u64, String)> = {
            let st = self.store();
            meta.admins.iter().map(|a| (*a, self.person_name(&st, *a))).collect()
        };
        let channel = d.channel.clone();
        let resp = modal(ctx, Id::new("permisos")).show(ctx, |ui| {
            ui.set_width(430.0);
            ui.label(RichText::new(format!("Permisos de #{channel}")).font(font_bold(18.0)));
            ui.add_space(8.0);
            let mut ro = meta.readonly;
            let r =
                ui.add_enabled(can_manage, Switch { on: &mut ro, text: "Solo los administradores pueden publicar" });
            if r.changed() {
                self.core.change_channel_meta(&channel, |m| m.readonly = ro);
            }
            ui.label(
                RichText::new("Todos pueden leer el canal, reaccionar y votar. Ideal para #avisos.")
                    .font(font(12.5))
                    .color(TEXT_WEAK),
            );
            ui.add_space(10.0);
            ui.label(RichText::new("Administradores").font(font_bold(12.5)).color(TEXT_DIM));
            if admin_names.is_empty() {
                ui.label(
                    RichText::new("Todavía nadie. Quien active \"solo administradores\" queda como administrador.")
                        .font(font(12.5))
                        .color(TEXT_WEAK),
                );
            }
            let mut remove = None;
            for (id, name) in &admin_names {
                ui.horizontal(|ui| {
                    paint_avatar(ui.painter(), ui.cursor().min + vec2(12.0, 12.0), 11.0, *id, name, false);
                    ui.add_space(28.0);
                    ui.label(RichText::new(name).font(font(14.0)));
                    if can_manage {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let last = meta.readonly && admin_names.len() == 1;
                            if ui
                                .add_enabled(!last, egui::Button::new("Quitar"))
                                .on_disabled_hover_text("Un canal de solo lectura necesita al menos un administrador")
                                .clicked()
                            {
                                remove = Some(*id);
                            }
                        });
                    }
                });
            }
            if let Some(id) = remove {
                self.core.change_channel_meta(&channel, |m| m.admins.retain(|a| *a != id));
            }
            if can_manage {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().interact_size.y = 38.0;
                    let label = d
                        .add
                        .and_then(|id| people.iter().find(|(p, _)| *p == id))
                        .map(|(_, n)| n.clone())
                        .unwrap_or_else(|| "Elegir persona…".into());
                    egui::ComboBox::from_id_salt("admin-nuevo").selected_text(label).width(260.0).show_ui(ui, |ui| {
                        for (id, name) in &people {
                            ui.selectable_value(&mut d.add, Some(*id), name);
                        }
                    });
                    if ui.add_enabled(d.add.is_some(), egui::Button::new("Agregar").min_size(vec2(0.0, 38.0))).clicked()
                    {
                        if let Some(id) = d.add.take() {
                            self.core.change_channel_meta(&channel, |m| {
                                if !m.admins.contains(&id) {
                                    m.admins.push(id);
                                }
                            });
                        }
                    }
                });
            } else {
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Solo los administradores pueden cambiar estos permisos.")
                        .font(font(12.5))
                        .color(TEXT_WEAK),
                );
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if can_delete && danger_button(ui, "Eliminar canal…").clicked() {
                    self.confirm_delete_channel = Some(channel.clone());
                    keep = false;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if accent_button(ui, "  Listo  ", true).clicked() {
                        keep = false;
                    }
                });
            });
        });
        if resp.should_close() {
            keep = false;
        }
        if keep {
            self.perms = Some(d);
        }
    }

    pub(super) fn dialog_pending(&mut self, ctx: &egui::Context) {
        let Some(p) = self.pending.take() else { return };
        let mut keep = true;
        let mut send = false;
        let title = {
            let st = self.store();
            self.conv_title(&st, &p.conv)
        };
        let resp = modal(ctx, Id::new("pegar")).show(ctx, |ui| {
            ui.set_width(460.0);
            match &p.kind {
                PendingKind::Image { width, height, preview, .. } => {
                    ui.label(RichText::new(format!("Enviar imagen a {title}")).font(font_bold(18.0)));
                    ui.add_space(8.0);
                    let size = images::fit(preview.size_vec2(), vec2(440.0, 320.0));
                    ui.vertical_centered(|ui| {
                        ui.add(egui::Image::new(preview).fit_to_exact_size(size).corner_radius(CornerRadius::same(8)));
                    });
                    ui.label(
                        RichText::new(format!("{width} × {height} px · se envía como PNG"))
                            .font(font(12.0))
                            .color(TEXT_WEAK),
                    );
                }
                PendingKind::Files(files) => {
                    let n = files.len();
                    ui.label(RichText::new(format!("Enviar {n} archivo(s) a {title}")).font(font_bold(18.0)));
                    ui.add_space(8.0);
                    for f in files.iter().take(8) {
                        ui.label(
                            RichText::new(f.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default())
                                .font(font(13.5)),
                        );
                    }
                    if n > 8 {
                        ui.label(RichText::new(format!("… y {} más", n - 8)).font(font(12.5)).color(TEXT_WEAK));
                    }
                }
            }
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if accent_button(ui, "  Enviar  ", true).clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                    send = true;
                }
                if quiet_button(ui, "Cancelar").clicked() {
                    keep = false;
                }
            });
        });
        if resp.should_close() {
            keep = false;
        }
        if send {
            match p.kind {
                PendingKind::Image { width, height, rgba, .. } => {
                    self.core.send_pasted_image(&p.conv, width, height, &rgba)
                }
                PendingKind::Files(files) => self.core.send_files(&p.conv, files),
            }
            return;
        }
        if keep {
            self.pending = Some(p);
        }
    }

    pub(super) fn draw_flash(&mut self, ctx: &egui::Context) {
        let Some((text, since)) = &self.flash else { return };
        if since.elapsed() > Duration::from_millis(2800) {
            self.flash = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(200));
        egui::Area::new(Id::new("flash"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_BOTTOM, vec2(130.0, -96.0))
            .interactable(false)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(SURFACE_HI)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(Margin::symmetric(14, 7))
                    .show(ui, |ui| {
                        ui.label(RichText::new(text.chars().take(90).collect::<String>()).font(font(13.0)).color(TEXT));
                    });
            });
    }
}
