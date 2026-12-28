//! Herramienta del responsable de publicar versiones de OPC.
//!
//!   opc-firmar generar-clave           crea la clave privada (una sola vez)
//!   opc-firmar firmar <chat-opc.exe>   firma un ejecutable (crea chat-opc.sig)

#[allow(dead_code)]
#[path = "../update.rs"]
mod update;

use ed25519_dalek::SigningKey;
use std::path::PathBuf;
use std::{env, fs, process};

fn key_path() -> PathBuf {
    let home = env::var("USERPROFILE").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".chat-opc").join("clave-privada.txt")
}

fn fail(msg: &str) -> ! {
    eprintln!("ERROR: {msg}");
    process::exit(1);
}

fn load_key() -> SigningKey {
    let path = key_path();
    let hex = fs::read_to_string(&path)
        .unwrap_or_else(|_| fail(&format!("no se encontró la clave privada en {}", path.display())));
    let bytes: [u8; 32] = update::from_hex(hex.trim())
        .and_then(|v| v.try_into().ok())
        .unwrap_or_else(|| fail("la clave privada está dañada"));
    SigningKey::from_bytes(&bytes)
}

fn main() {
    let args: Vec<String> = env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("generar-clave") => {
            let path = key_path();
            if path.exists() {
                fail(&format!("ya existe una clave en {} (no se sobrescribe)", path.display()));
            }
            let mut seed = [0u8; 32];
            getrandom::getrandom(&mut seed).unwrap_or_else(|_| fail("no se pudo generar aleatoriedad"));
            let key = SigningKey::from_bytes(&seed);
            fs::create_dir_all(path.parent().unwrap()).unwrap_or_else(|e| fail(&e.to_string()));
            fs::write(&path, update::to_hex(&seed)).unwrap_or_else(|e| fail(&e.to_string()));
            println!("Clave privada guardada en: {}", path.display());
            println!("CLAVE PUBLICA: {}", update::to_hex(&key.verifying_key().to_bytes()));
        }
        Some("firmar") => {
            let exe = args.get(2).map(PathBuf::from).unwrap_or_else(|| fail("falta la ruta del .exe"));
            let key = load_key();
            let bytes = fs::read(&exe).unwrap_or_else(|e| fail(&format!("no se pudo leer {}: {e}", exe.display())));
            let sig = update::sign(&key, &bytes, update::VERSION);
            // Comprueba que la clave privada corresponde a la pública que lleva la app.
            if let Err(e) = update::verify(&bytes, &sig) {
                fail(&format!("{e}. ¿La CLAVE PUBLICA de src/update.rs es la de esta clave privada?"));
            }
            let out = update::sig_path(&exe);
            fs::write(&out, serde_json::to_string_pretty(&sig).unwrap()).unwrap_or_else(|e| fail(&e.to_string()));
            println!("Firmada la versión {} -> {}", update::VERSION, out.display());
        }
        _ => {
            eprintln!("Uso:\n  opc-firmar generar-clave\n  opc-firmar firmar <ruta\\chat-opc.exe>");
            process::exit(2);
        }
    }
}
