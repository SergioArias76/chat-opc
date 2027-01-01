//! Cifrado de las conexiones entre PCs.
//!
//! Cada PC tiene un par de claves X25519 fijo y anuncia la pública en su beacon.
//! Quien abre una conexión genera una clave efímera, la manda en la primera línea
//! (`{"cifrado":1,"e":"<hex>"}`) y ambos derivan con HKDF-SHA256 una clave de
//! sesión a partir de DH(efímera, fija del otro). Después todo viaja en tramas
//! `[largo u32][ChaCha20-Poly1305]`, con un contador por sentido como nonce: una
//! trama alterada, repetida o reordenada corta la conexión.
//!
//! Protege contra quien escuche la red. No autentica a quien llama (cualquiera
//! con la app puede hablar con cualquiera, como antes).

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use hkdf::Hkdf;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::io::{self, BufRead, Read, Write};
use x25519_dalek::{PublicKey, StaticSecret};

/// Tamaño máximo del contenido de una trama.
const FRAME: usize = 64 * 1024;
const TAG: usize = 16;

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn from_hex32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

/// Claves fijas de este PC.
pub struct Keys {
    secret: StaticSecret,
    pub public: [u8; 32],
}

impl Keys {
    pub fn from_secret(bytes: [u8; 32]) -> Keys {
        let secret = StaticSecret::from(bytes);
        let public = PublicKey::from(&secret).to_bytes();
        Keys { secret, public }
    }

    /// Código de autenticación que solo pueden calcular este PC y el dueño de
    /// `their_public` (mismo secreto DH de los dos lados). Lo usa Vacaciones
    /// para que un PC de respaldo demuestre quién es.
    pub fn mac(&self, their_public: &[u8; 32], datos: &[u8]) -> Option<[u8; 32]> {
        let shared = self.secret.diffie_hellman(&PublicKey::from(*their_public)).to_bytes();
        if shared == [0u8; 32] {
            return None;
        }
        let hk = Hkdf::<Sha256>::new(Some(b"opc vacaciones mac v1"), &shared);
        let mut out = [0u8; 32];
        hk.expand(datos, &mut out).ok()?;
        Some(out)
    }
}

#[derive(Serialize, Deserialize)]
pub struct Hello {
    pub cifrado: u8,
    pub e: String,
}

fn session_key(shared: &[u8; 32], eph_pub: &[u8; 32], static_pub: &[u8; 32]) -> [u8; 32] {
    let mut info = Vec::with_capacity(64);
    info.extend_from_slice(eph_pub);
    info.extend_from_slice(static_pub);
    let hk = Hkdf::<Sha256>::new(Some(b"chat-opc v1"), shared);
    let mut key = [0u8; 32];
    hk.expand(&info, &mut key).expect("32 bytes es un largo válido para HKDF");
    key
}

fn random32() -> [u8; 32] {
    let mut b = [0u8; 32];
    getrandom::getrandom(&mut b).expect("generador aleatorio del sistema");
    b
}

/// Lado que llama: devuelve la línea de saludo y el canal cifrado (sin conectar aún).
pub fn initiate<S: BufRead + Write>(mut inner: S, their_public: &[u8; 32]) -> io::Result<SecureStream<S>> {
    let eph = StaticSecret::from(random32());
    let eph_pub = PublicKey::from(&eph).to_bytes();
    let shared = eph.diffie_hellman(&PublicKey::from(*their_public)).to_bytes();
    if shared == [0u8; 32] {
        return Err(io::Error::other("clave pública del compañero no válida"));
    }
    let mut hello = serde_json::to_string(&Hello { cifrado: 1, e: to_hex(&eph_pub) }).map_err(io::Error::other)?;
    hello.push('\n');
    inner.write_all(hello.as_bytes())?;
    let key = session_key(&shared, &eph_pub, their_public);
    Ok(SecureStream::new(inner, &key, 0))
}

/// Lado que atiende, tras leer la línea de saludo.
pub fn accept<S: BufRead + Write>(inner: S, hello: &Hello, keys: &Keys) -> io::Result<SecureStream<S>> {
    let eph_pub = from_hex32(&hello.e).ok_or_else(|| io::Error::other("saludo cifrado no válido"))?;
    let shared = keys.secret.diffie_hellman(&PublicKey::from(eph_pub)).to_bytes();
    if shared == [0u8; 32] {
        return Err(io::Error::other("clave efímera no válida"));
    }
    let key = session_key(&shared, &eph_pub, &keys.public);
    Ok(SecureStream::new(inner, &key, 1))
}

/// Flujo cifrado sobre otro flujo (normalmente un `BufConn<TcpStream>`).
pub struct SecureStream<S> {
    inner: S,
    cipher: ChaCha20Poly1305,
    /// 0: quien llamó; 1: quien atiende. Cada uno cifra con su propio sentido.
    role: u8,
    send_ctr: u64,
    recv_ctr: u64,
    rbuf: Vec<u8>,
    rpos: usize,
}

impl<S: Read + Write> SecureStream<S> {
    fn new(inner: S, key: &[u8; 32], role: u8) -> Self {
        Self {
            inner,
            cipher: ChaCha20Poly1305::new(Key::from_slice(key)),
            role,
            send_ctr: 0,
            recv_ctr: 0,
            rbuf: Vec::new(),
            rpos: 0,
        }
    }

    fn nonce(direction: u8, ctr: u64) -> [u8; 12] {
        let mut n = [0u8; 12];
        n[0] = direction;
        n[4..].copy_from_slice(&ctr.to_be_bytes());
        n
    }

    /// Lee la próxima trama. `false` si la conexión terminó limpiamente.
    fn read_frame(&mut self) -> io::Result<bool> {
        let mut len = [0u8; 4];
        // Fin de la conexión justo entre tramas: final normal.
        let mut got = 0;
        while got < 4 {
            let n = self.inner.read(&mut len[got..])?;
            if n == 0 {
                return if got == 0 { Ok(false) } else { Err(io::ErrorKind::UnexpectedEof.into()) };
            }
            got += n;
        }
        let len = u32::from_be_bytes(len) as usize;
        if !(TAG..=FRAME + TAG).contains(&len) {
            return Err(io::Error::other("trama cifrada con largo no válido"));
        }
        let mut ct = vec![0u8; len];
        self.inner.read_exact(&mut ct)?;
        let nonce = Self::nonce(1 - self.role, self.recv_ctr);
        let pt = self
            .cipher
            .decrypt(Nonce::from_slice(&nonce), ct.as_slice())
            .map_err(|_| io::Error::other("trama cifrada alterada o fuera de orden"))?;
        self.recv_ctr += 1;
        self.rbuf = pt;
        self.rpos = 0;
        Ok(true)
    }
}

impl<S: Read + Write> Read for SecureStream<S> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while self.rpos >= self.rbuf.len() {
            if !self.read_frame()? {
                return Ok(0);
            }
        }
        let n = out.len().min(self.rbuf.len() - self.rpos);
        out[..n].copy_from_slice(&self.rbuf[self.rpos..self.rpos + n]);
        self.rpos += n;
        Ok(n)
    }
}

impl<S: Read + Write> Write for SecureStream<S> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.is_empty() {
            return Ok(0);
        }
        let chunk = &data[..data.len().min(FRAME)];
        let nonce = Self::nonce(self.role, self.send_ctr);
        let ct =
            self.cipher.encrypt(Nonce::from_slice(&nonce), chunk).map_err(|_| io::Error::other("no se pudo cifrar"))?;
        self.send_ctr += 1;
        let mut frame = Vec::with_capacity(4 + ct.len());
        frame.extend_from_slice(&(ct.len() as u32).to_be_bytes());
        frame.extend_from_slice(&ct);
        self.inner.write_all(&frame)?;
        Ok(chunk.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Lector con búfer que además deja escribir (como un `BufReader` de ida y vuelta).
/// Así se puede leer la línea de saludo sin perder lo que llegue detrás.
pub struct BufConn<S> {
    inner: S,
    buf: Box<[u8]>,
    pos: usize,
    cap: usize,
}

impl<S: Read + Write> BufConn<S> {
    pub fn new(inner: S) -> Self {
        Self { inner, buf: vec![0u8; 16 * 1024].into_boxed_slice(), pos: 0, cap: 0 }
    }
}

impl<S: Read + Write> Read for BufConn<S> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.cap && out.len() >= self.buf.len() {
            return self.inner.read(out);
        }
        let avail = self.fill_buf()?;
        let n = out.len().min(avail.len());
        out[..n].copy_from_slice(&avail[..n]);
        self.consume(n);
        Ok(n)
    }
}

impl<S: Read + Write> BufRead for BufConn<S> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.pos >= self.cap {
            self.cap = self.inner.read(&mut self.buf)?;
            self.pos = 0;
        }
        Ok(&self.buf[self.pos..self.cap])
    }

    fn consume(&mut self, amt: usize) {
        self.pos = (self.pos + amt).min(self.cap);
    }
}

impl<S: Read + Write> Write for BufConn<S> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.inner.write(data)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};

    #[test]
    fn conversacion_cifrada_de_ida_y_vuelta() {
        let server = Keys::from_secret(random32());
        let server_pub = server.public;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let handle = std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut conn = BufConn::new(s);
            let mut line = String::new();
            conn.read_line(&mut line).unwrap();
            let hello: Hello = serde_json::from_str(&line).unwrap();
            let mut sec = BufConn::new(accept(conn, &hello, &server).unwrap());
            let mut req = String::new();
            sec.read_line(&mut req).unwrap();
            assert_eq!(req, "hola servidor\n");
            // Respuesta grande: varias tramas.
            let big: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
            sec.write_all(&big).unwrap();
        });

        let mut client = BufConn::new(initiate(BufConn::new(TcpStream::connect(addr).unwrap()), &server_pub).unwrap());
        client.write_all(b"hola servidor\n").unwrap();
        let mut got = Vec::new();
        client.read_to_end(&mut got).unwrap();
        handle.join().unwrap();
        assert_eq!(got.len(), 200_000);
        assert!(got.iter().enumerate().all(|(i, b)| *b == (i % 251) as u8));
    }

    #[test]
    fn rechaza_tramas_alteradas() {
        let server = Keys::from_secret(random32());
        let server_pub = server.public;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut conn = BufConn::new(s);
            let mut line = String::new();
            conn.read_line(&mut line).unwrap();
            let hello: Hello = serde_json::from_str(&line).unwrap();
            let mut sec = accept(conn, &hello, &server).unwrap();
            let mut buf = [0u8; 64];
            sec.read(&mut buf).is_err()
        });

        // Cliente que cifra bien pero altera un byte del texto cifrado.
        let mut raw = TcpStream::connect(addr).unwrap();
        let mut tap = Vec::new();
        {
            let mut cl = initiate(BufConn::new(TapStream { out: &mut tap }), &server_pub).unwrap();
            cl.write_all(b"secreto").unwrap();
        }
        let last = tap.len() - 1;
        tap[last] ^= 0x01;
        raw.write_all(&tap).unwrap();
        assert!(handle.join().unwrap(), "la trama alterada debía rechazarse");
    }

    #[test]
    fn el_texto_no_viaja_en_claro() {
        let server = Keys::from_secret(random32());
        let mut tap = Vec::new();
        {
            let mut cl = initiate(BufConn::new(TapStream { out: &mut tap }), &server.public).unwrap();
            cl.write_all(b"Licitacion 45/2026 presupuesto confidencial").unwrap();
        }
        let as_text = String::from_utf8_lossy(&tap);
        assert!(!as_text.contains("presupuesto"));
        assert!(!as_text.contains("Licitacion"));
    }

    /// Flujo de prueba que solo guarda lo escrito.
    struct TapStream<'a> {
        out: &'a mut Vec<u8>,
    }

    impl Read for TapStream<'_> {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Ok(0)
        }
    }

    impl Write for TapStream<'_> {
        fn write(&mut self, d: &[u8]) -> io::Result<usize> {
            self.out.extend_from_slice(d);
            Ok(d.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
}
