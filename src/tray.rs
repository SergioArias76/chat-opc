//! Ícono de OPC en la bandeja del sistema (junto al reloj).
//!
//! Clic: abre la ventana. Menú: "Abrir OPC" y "Salir". Con mensajes sin
//! leer, el icono muestra un punto rojo y el tooltip dice cuántos hay.

use crate::core::Core;
use crate::platform;
use std::sync::Arc;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// El ícono vive en su propio hilo ("chat-opc-bandeja"), con su propia cola
/// de mensajes de Windows: así el globo rojo y el tooltip se actualizan aunque
/// la ventana esté oculta (en ese caso eframe no ejecuta `update`).
pub struct Tray;

fn make_icon(badge: bool) -> Option<Icon> {
    let (mut rgba, side) = platform::icon_rgba();
    if badge {
        let s = side as f32;
        let (cx, cy, r) = (s - 14.0, 14.0, 13.0);
        for y in 0..side {
            for x in 0..side {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
                let px = if d <= r - 2.5 {
                    Some([235u8, 64, 52, 255])
                } else if d <= r {
                    Some([255u8, 255, 255, 255])
                } else {
                    None
                };
                if let Some(px) = px {
                    let i = ((y * side + x) * 4) as usize;
                    rgba[i..i + 4].copy_from_slice(&px);
                }
            }
        }
    }
    Icon::from_rgba(rgba, side, side).ok()
}

impl Tray {
    /// Crea el ícono en su hilo; `None` si Windows no lo permitió.
    pub fn create(core: Arc<Core>, ctx: eframe::egui::Context) -> Option<Tray> {
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("chat-opc-bandeja".into())
            .spawn(move || {
                let Some(icon) = build(core.clone(), ctx) else {
                    let _ = ready_tx.send(false);
                    return;
                };
                let _ = ready_tx.send(true);
                let mut shown: Option<usize> = None;
                loop {
                    platform::pump_messages(1000);
                    let unread = core.store.lock().unwrap().total_unread();
                    set_unread(&icon, &mut shown, unread);
                }
            })
            .ok()?;
        ready_rx.recv().ok()?.then_some(Tray)
    }
}

/// Crea el ícono y su menú en el hilo actual (que tiene que atender sus mensajes).
fn build(core: Arc<Core>, ctx: eframe::egui::Context) -> Option<TrayIcon> {
    let open = MenuItem::new("Abrir OPC", true, None);
    let quit = MenuItem::new("Salir de OPC", true, None);
    let menu = Menu::new();
    menu.append_items(&[&open, &PredefinedMenuItem::separator(), &quit]).ok()?;
    let (open_id, quit_id) = (open.id().clone(), quit.id().clone());

    let ctx2 = ctx.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
        if e.id == open_id {
            platform::show_main_window();
            ctx2.request_repaint();
        } else if e.id == quit_id {
            core.shutdown();
            std::process::exit(0);
        }
    })));
    TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
        let open = matches!(
            e,
            TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }
                | TrayIconEvent::DoubleClick { button: MouseButton::Left, .. }
        );
        if open {
            platform::show_main_window();
            ctx.request_repaint();
        }
    }));

    let icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip(crate::BRAND_SHORT)
        .with_icon(make_icon(false)?)
        .build()
        .ok()?;
    Some(icon)
}

/// Muestra u oculta el punto rojo y actualiza el tooltip (solo si cambió).
fn set_unread(icon: &TrayIcon, shown: &mut Option<usize>, unread: usize) {
    if *shown == Some(unread) {
        return;
    }
    *shown = Some(unread);
    let _ = icon.set_icon(make_icon(unread > 0));
    let tip = match unread {
        0 => crate::BRAND_SHORT.to_string(),
        1 => format!("{} · 1 mensaje sin leer", crate::BRAND_SHORT),
        n => format!("{} · {n} mensajes sin leer", crate::BRAND_SHORT),
    };
    let _ = icon.set_tooltip(Some(tip));
}
