//! OPC: chat de la Oficina Provincial de Contrataciones, sin servidor.
//!
//! Arranca la ventana (`app`) sobre el núcleo (`core`), que maneja la red y los
//! datos aunque la ventana esté oculta. Ver README.md para el panorama general.

// En la versión release no se abre la ventana negra de consola.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod core;
mod crypto;
mod emoji;
mod gifs;
mod icons;
mod images;
mod net;
mod novedades;
mod platform;
mod richtext;
mod store;
mod theme;
mod tray;
mod update;
mod vacaciones;
mod view;

use eframe::egui;

pub const BRAND_SHORT: &str = "OPC";

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let restarting = args.iter().any(|a| a == "--reinicio");
    let at_login = args.iter().any(|a| a == "--bandeja");
    if !platform::claim_single_instance(restarting, at_login) {
        return Ok(()); // ya estaba abierta: se le pidió que muestre su ventana
    }
    update::cleanup_previous();
    let (rgba, side) = platform::logo_rgba(256);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(BRAND_SHORT)
            .with_app_id("chat-opc")
            .with_icon(egui::IconData { rgba, width: side, height: side })
            .with_drag_and_drop(true)
            .with_inner_size([1040.0, 680.0])
            .with_min_inner_size([720.0, 460.0]),
        vsync: true,
        ..Default::default()
    };
    eframe::run_native(BRAND_SHORT, options, Box::new(|cc| Ok(Box::new(app::OfiChat::new(cc)))))
}
