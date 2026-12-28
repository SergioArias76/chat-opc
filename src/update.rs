//! Actualizaciones firmadas de OPC.
//!
//! Cada versión publicada lleva al lado un archivo `chat-opc.sig` con la firma
//! Ed25519 de (versión + SHA-256 del ejecutable). Solo quien tiene la clave
//! privada puede firmar; la app trae incrustada la clave pública y rechaza
//! cualquier actualización cuya firma no cuadre.

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

/// Clave pública del responsable de publicar versiones.
pub const PUBLIC_KEY_HEX: &str = "2d14bcc11db590a543cda35e0aba3f934dc40dc2996c12e4b9964638a392387b";

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Serialize, Deserialize)]
pub struct SigFile {
    pub version: String,
    pub sha256: String,
    pub signature: String,
}

fn message(version: &str, sha: &str) -> Vec<u8> {
    format!("chat-opc-update\n{version}\n{sha}").into_bytes()
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn from_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    to_hex(&Sha256::digest(bytes))
}

pub fn parse_version(v: &str) -> (u64, u64, u64) {
    let mut it = v.trim().split('.').map(|p| p.parse::<u64>().unwrap_or(0));
    (it.next().unwrap_or(0), it.next().unwrap_or(0), it.next().unwrap_or(0))
}

/// ¿`candidate` es más nueva que `current`?
pub fn is_newer(candidate: &str, current: &str) -> bool {
    parse_version(candidate) > parse_version(current)
}

#[allow(dead_code)] // solo lo usa la herramienta opc-firmar
pub fn sign(key: &SigningKey, exe_bytes: &[u8], version: &str) -> SigFile {
    let sha = sha256_hex(exe_bytes);
    let sig = key.sign(&message(version, &sha));
    SigFile { version: version.into(), sha256: sha, signature: to_hex(&sig.to_bytes()) }
}

pub fn verify(exe_bytes: &[u8], sig: &SigFile) -> Result<(), String> {
    let pk: [u8; 32] =
        from_hex(PUBLIC_KEY_HEX).and_then(|v| v.try_into().ok()).ok_or("La clave pública de la app no es válida")?;
    let pk = VerifyingKey::from_bytes(&pk).map_err(|_| "La clave pública de la app no es válida".to_string())?;
    let sha = sha256_hex(exe_bytes);
    if sha != sig.sha256 {
        return Err("El archivo recibido está dañado o incompleto".into());
    }
    let sb: [u8; 64] =
        from_hex(&sig.signature).and_then(|v| v.try_into().ok()).ok_or("La firma tiene un formato inválido")?;
    pk.verify(&message(&sig.version, &sha), &Signature::from_bytes(&sb))
        .map_err(|_| "La firma no es válida: actualización rechazada".to_string())
}

pub fn sig_path(exe: &Path) -> PathBuf {
    exe.with_extension("sig")
}

/// Ejecutable propio + su firma, si la firma es válida y corresponde a esta versión.
/// Solo las copias firmadas se ofrecen como fuente de actualización.
pub fn own_package() -> Option<(Vec<u8>, SigFile)> {
    let exe = std::env::current_exe().ok()?;
    let sig: SigFile = serde_json::from_str(&fs::read_to_string(sig_path(&exe)).ok()?).ok()?;
    if sig.version != VERSION {
        return None;
    }
    let bytes = fs::read(&exe).ok()?;
    verify(&bytes, &sig).ok()?;
    Some((bytes, sig))
}

/// Borra restos de una actualización anterior. La versión vieja puede tardar
/// un momento en cerrarse (y mientras tanto Windows no deja borrarla), así que
/// se reintenta en segundo plano durante unos segundos.
pub fn cleanup_previous() {
    let Ok(exe) = std::env::current_exe() else { return };
    let leftovers = [exe.with_extension("exe.old"), exe.with_extension("exe.new")];
    std::thread::spawn(move || {
        for _ in 0..20 {
            let pending = leftovers.iter().filter(|p| p.exists() && fs::remove_file(p).is_err()).count();
            if pending == 0 {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    });
}

/// Sustituye el ejecutable en uso por el nuevo y reinicia la app.
/// Windows no deja borrar un .exe en ejecución, pero sí renombrarlo.
pub fn install_and_restart(bytes: &[u8], sig: &SigFile) -> Result<(), String> {
    let err = |what: &str, e: std::io::Error| format!("{what}: {e}");
    let exe = std::env::current_exe().map_err(|e| err("No se encontró el ejecutable", e))?;
    let new = exe.with_extension("exe.new");
    let old = exe.with_extension("exe.old");

    fs::write(&new, bytes).map_err(|e| err("No se pudo guardar la nueva versión", e))?;
    let _ = fs::remove_file(&old);
    fs::rename(&exe, &old).map_err(|e| err("No se pudo apartar la versión actual", e))?;
    if let Err(e) = fs::rename(&new, &exe) {
        let _ = fs::rename(&old, &exe);
        return Err(err("No se pudo instalar la nueva versión", e));
    }
    let sig_json = serde_json::to_string_pretty(sig).unwrap_or_default();
    let _ = fs::write(sig_path(&exe), sig_json);

    std::process::Command::new(&exe)
        .arg("--reinicio")
        .spawn()
        .map_err(|e| err("Instalada, pero no se pudo reiniciar", e))?;
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compara_versiones() {
        assert!(is_newer("0.2.1", "0.2.0"));
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(is_newer("1.0.0", "0.99.99"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.1.9", "0.2.0"));
    }

    #[test]
    fn rechaza_firma_de_otra_clave() {
        // Alguien sin tu clave privada intenta repartir un programa propio.
        let impostor = SigningKey::from_bytes(&[7u8; 32]);
        let exe = b"programa malicioso";
        let sig = sign(&impostor, exe, "9.9.9");
        assert!(verify(exe, &sig).is_err());
    }

    #[test]
    fn rechaza_exe_manipulado_y_version_falsa() {
        // Usa la última versión publicada (target/release), si existe.
        let dir = env!("CARGO_MANIFEST_DIR");
        let (Ok(original), Ok(sig_json)) = (
            fs::read(format!("{dir}/target/release/chat-opc.exe")),
            fs::read_to_string(format!("{dir}/target/release/chat-opc.sig")),
        ) else {
            return;
        };
        let sig: SigFile = serde_json::from_str(&sig_json).unwrap();
        if sha256_hex(&original) != sig.sha256 {
            return; // compilado después de la última firma: nada que comprobar
        }
        assert!(verify(&original, &sig).is_ok(), "la versión publicada debe verificar");

        let mut tampered = original.clone();
        let mid = tampered.len() / 2;
        tampered[mid] ^= 1;
        assert!(verify(&tampered, &sig).is_err(), "un solo bit cambiado debe rechazarse");

        let mut fake_version = sig.clone();
        fake_version.version = "99.0.0".into();
        assert!(verify(&original, &fake_version).is_err(), "no se puede inflar la versión");
    }
}
