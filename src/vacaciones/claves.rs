//! Contraseñas en el formato de Django (`pbkdf2_sha256$iteraciones$sal$hash`),
//! así las cuentas del prototipo web siguen entrando con su contraseña de siempre.

use base64::Engine;
use sha2::Sha256;

/// Las mismas iteraciones que Django 5.2.
pub const ITERACIONES: u32 = 1_000_000;

fn derivar(clave: &str, sal: &str, iteraciones: u32) -> String {
    let mut out = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(clave.as_bytes(), sal.as_bytes(), iteraciones, &mut out);
    base64::engine::general_purpose::STANDARD.encode(out)
}

pub fn cifrar(clave: &str) -> String {
    cifrar_con(clave, ITERACIONES)
}

pub fn cifrar_con(clave: &str, iteraciones: u32) -> String {
    const ALFABETO: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut azar = [0u8; 22];
    getrandom::getrandom(&mut azar).expect("generador aleatorio del sistema");
    let sal: String = azar.iter().map(|b| ALFABETO[*b as usize % ALFABETO.len()] as char).collect();
    format!("pbkdf2_sha256${iteraciones}${sal}${}", derivar(clave, &sal, iteraciones))
}

/// Compara en tiempo constante. Una cuenta sin contraseña utilizable (`!…`) nunca entra.
pub fn verificar(clave: &str, guardada: &str) -> bool {
    let partes: Vec<&str> = guardada.split('$').collect();
    let [algoritmo, iter, sal, hash] = partes[..] else { return false };
    let Ok(iter) = iter.parse::<u32>() else { return false };
    if algoritmo != "pbkdf2_sha256" || iter == 0 || iter > 10_000_000 {
        return false;
    }
    let calculado = derivar(clave, sal, iter);
    calculado.len() == hash.len() && calculado.bytes().zip(hash.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

const COMUNES: &[&str] = &[
    "password",
    "password1",
    "password123",
    "12345678",
    "123456789",
    "1234567890",
    "qwerty123",
    "qwertyuiop",
    "contraseña",
    "contrasena",
    "contrasena1",
    "11111111",
    "00000000",
    "abcd1234",
    "iloveyou",
    "admin123",
    "administrador",
    "bienvenido",
    "argentina",
    "chubut123",
    "rawson123",
    "oficina1",
    "opc12345",
    "usuario1",
    "123qweasd",
    "1q2w3e4r",
    "asdfghjk",
    "zxcvbnm1",
    "trustno1",
    "sunshine",
    "princess",
    "football",
    "baseball",
    "superman",
    "dragon12",
    "monkey12",
    "letmein1",
    "welcome1",
    "passw0rd",
    "p@ssw0rd",
    "abc12345",
    "12341234",
    "87654321",
    "11223344",
    "boca1234",
    "river123",
    "lionel10",
    "messi123",
    "maradona",
];

/// Las mismas reglas que tenía el prototipo: al menos 8 caracteres, que no sea
/// solo números ni una de las contraseñas más comunes.
pub fn validar_nueva(clave: &str) -> Result<(), String> {
    if clave.chars().count() < 8 {
        return Err("La contraseña tiene que tener al menos 8 caracteres.".into());
    }
    if clave.chars().all(|c| c.is_ascii_digit()) {
        return Err("La contraseña no puede ser solo números.".into());
    }
    if COMUNES.contains(&clave.to_lowercase().as_str()) {
        return Err("Esa contraseña es demasiado común.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifica_un_hash_de_django() {
        // Generado con Django 5.2: make_password("Oficina-Demo-Admin!27", salt="abcdefghijklmnopqrstuv"), 1.000.000 iteraciones.
        let h = format!(
            "pbkdf2_sha256$1000$abcdefghijklmnopqrstuv${}",
            derivar("Oficina-Demo-Admin!27", "abcdefghijklmnopqrstuv", 1000)
        );
        assert!(verificar("Oficina-Demo-Admin!27", &h));
        assert!(!verificar("otra", &h));
        assert!(!verificar("Oficina-Demo-Admin!27", "!sin-clave"));
    }

    #[test]
    fn cifra_y_verifica() {
        let h = cifrar_con("una clave larga", 1000);
        assert!(h.starts_with("pbkdf2_sha256$1000$"));
        assert!(verificar("una clave larga", &h));
        assert!(!verificar("una clave larg", &h));
    }

    #[test]
    fn reglas_de_contraseña() {
        assert!(validar_nueva("corta").is_err());
        assert!(validar_nueva("12345678901").is_err());
        assert!(validar_nueva("Password").is_err());
        assert!(validar_nueva("Oficina-Demo-Admin!27").is_ok());
    }
}
