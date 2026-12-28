//! Incrusta el ícono de OPC en chat-opc.exe, para que el Explorador,
//! los accesos directos y la barra de tareas muestren el logo.
//! El .ico y assets/logo.png (el que usa la app) salen de assets/generar-logo.py.

fn main() {
    // Clave de la API de GIPHY para el buscador de GIFs (ver src/gifs.rs).
    // No está en el código: se lee de giphy-clave.txt al compilar.
    println!("cargo:rerun-if-changed=giphy-clave.txt");
    if let Ok(key) = std::fs::read_to_string("giphy-clave.txt") {
        let key = key.trim();
        if !key.is_empty() {
            println!("cargo:rustc-env=CHATOPC_GIPHY_KEY={key}");
        }
    }

    println!("cargo:rerun-if-changed=assets/chat-opc.rc");
    println!("cargo:rerun-if-changed=assets/chat-opc.ico");
    embed_resource::compile_for("assets/chat-opc.rc", ["chat-opc"], embed_resource::NONE)
        .manifest_optional()
        .expect("no se pudo incrustar el ícono");
}
