<p align="center">
  <img src="assets/logo.png" alt="Logo de OPC" width="96" />
</p>

<h1 align="center">OPC · Chat de oficina sin servidor</h1>

<p align="center">
  Chat interno para la Oficina Provincial de Contrataciones del Gobierno del Chubut.<br/>
  Un solo <code>.exe</code> para Windows, hecho en Rust. Cada PC habla directo con las demás de la red local.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Rust-2021-000000?style=flat-square&logo=rust&logoColor=white" alt="Rust" />
  <img src="https://img.shields.io/badge/UI-egui%200.31-4B8BBE?style=flat-square" alt="egui" />
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?style=flat-square&logo=windows&logoColor=white" alt="Windows" />
  <img src="https://img.shields.io/badge/cifrado-X25519%20%2B%20ChaCha20--Poly1305-2E7D32?style=flat-square" alt="Cifrado" />
  <img src="https://img.shields.io/badge/versi%C3%B3n-0.8.2-58A6FF?style=flat-square" alt="Versión 0.8.2" />
  <img src="https://img.shields.io/badge/licencia-MIT-yellow?style=flat-square" alt="Licencia MIT" />
</p>

<p align="center">
  <img src="docs/capturas/principal.png" alt="Ventana principal de OPC" width="820" />
</p>

> Las capturas usan el modo demo (`CHATOPC_DEMO=1`): las personas y los mensajes son de ejemplo.

## La idea

Un chat propio para la oficina que se instale copiando dos archivos y funcione
sin servidor, sin internet y sin permisos de administrador: alcanza con estar
en la misma red. El historial vive en cada PC y se sincroniza solo cuando los
compañeros se vuelven a conectar.

## Qué se puede hacer

| | |
|---|---|
| 💬 **Canales, grupos y privados** | `#general`, `#avisos` y los que se creen, grupos privados y mensajes uno a uno. |
| 🚨 **Avisos urgentes** | Aparecen en una ventana aparte en todas las PCs y muestran quién los leyó. |
| 📎 **Archivos** | Se comparten sin pasar por un servidor: se piden al autor o a quien ya los tenga. |
| 📊 **Encuestas, reacciones y fijados** | Votaciones rápidas, emojis a color y mensajes fijados arriba del chat. |
| ⏰ **Recordatorios y mensajes programados** | "Recordame esto mañana a las 10" o "mandá esto el lunes a las 8". |
| 🔎 **Búsqueda, menciones y expedientes** | `@menciones`, links, *negrita*, `código` y números de expediente resaltados. |
| 🎞️ **GIFs** | Búsqueda en GIPHY integrada. |
| 🔔 **Notificaciones y bandeja** | Notificaciones de Windows, estado "Ausente" automático y la app sigue viva junto al reloj. |
| 🔄 **Actualización entre PCs** | Una versión nueva se contagia de PC en PC, solo si está firmada (Ed25519). |

<table>
  <tr>
    <td width="50%"><img src="docs/capturas/aviso-urgente.png" alt="Aviso urgente" /></td>
    <td width="50%"><img src="docs/capturas/grupo.png" alt="Grupo privado" /></td>
  </tr>
  <tr>
    <td align="center"><sub>Aviso urgente</sub></td>
    <td align="center"><sub>Grupo privado</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/capturas/ajustes.png" alt="Configuración" /></td>
    <td width="50%">

**En números**

- ~12.000 líneas de Rust
- 40 pruebas automáticas
- 0 servidores
- 1 ejecutable de ~12 MB

</td>
  </tr>
  <tr>
    <td align="center"><sub>Configuración</sub></td>
    <td></td>
  </tr>
</table>

## Tecnologías

- **Rust** con **eframe/egui** para la interfaz, dibujada a 60 FPS como máximo.
- **UDP broadcast** para descubrir compañeros y **TCP** para los mensajes.
- **X25519 + ChaCha20-Poly1305** (con HKDF) para cifrar cada conexión.
- **Ed25519** para firmar y verificar las actualizaciones.
- **Windows API**: DirectWrite/Direct2D para los emojis, notificaciones nativas, bandeja e inicio automático.
- Tipografía **Geist** (licencia OFL, incluida en `assets/fuentes`).

## Compilar

```powershell
# Requiere Rust (rustup, toolchain MSVC) en Windows 10 u 11
git clone https://github.com/SergioArias76/chat-opc.git
cd chat-opc
cargo build --release
.\target\release\chat-opc.exe
```

Para probarlo solo, sin otras PCs, abrí dos usuarios con datos de ejemplo:

```powershell
$env:CHATOPC_PERFIL="ana";  $env:CHATOPC_PUERTO="47911"; $env:CHATOPC_DEMO="1"; .\target\release\chat-opc.exe
```

El buscador de GIFs necesita una clave propia de GIPHY en `giphy-clave.txt`
(no está en el repositorio). Para publicar versiones que se actualicen solas
hay que generar una clave propia con `opc-firmar generar-clave` y poner su
parte pública en `src/update.rs`.

## Licencia

El código está bajo la [licencia MIT](LICENSE). La tipografía Geist de
`assets/fuentes` tiene su propia licencia, la SIL Open Font License
([OFL-Geist.txt](assets/fuentes/OFL-Geist.txt)).

---

# Documentación técnica


Chat interno de la Oficina Provincial de Contrataciones. Es un solo `.exe` para
Windows, escrito en Rust. **No usa servidor:** cada PC habla directo con las
demás de la red de la oficina.

## Cómo funciona, en breve

```
 PC de Ana                             PC de Beto
┌────────────────────┐   UDP 47800    ┌────────────────────┐
│ app  (la ventana)  │ ◄─ anuncios ─► │ app                │
│  ▲ dibuja          │    cada 2 s    │                    │
│  │                 │                │                    │
│ core (el núcleo)   │  ◄══ TCP ══►   │ core               │
│  ├ net   (red)     │    cifrado,    │                    │
│  └ store (datos)   │  líneas JSON   │                    │
└────────────────────┘                └────────────────────┘
```

1. **Descubrimiento.** Cada PC anuncia cada 2 segundos, por broadcast UDP en el
   puerto 47800, su id, su nombre, su estado, su versión y su clave pública.
   Si una PC deja de anunciarse durante 7 segundos, figura como desconectada.
2. **Mensajes.** Se mandan por TCP, una conexión por envío, cifrada con
   X25519 + ChaCha20-Poly1305. Un canal le llega a todos; un privado o un
   grupo, solo a quienes participan.
3. **Sincronización.** Cuando aparece un compañero, se le pide lo que nos
   perdimos mientras no estábamos. Así no hace falta un servidor que guarde el
   historial.
4. **Sin conflictos.** Un mismo mensaje puede estar en varias PCs. Sus
   reacciones, votos, ediciones, fijados y borrados son campos "el último que
   escribe gana" (`Lww`, con fecha y hora), así que dos copias siempre se
   fusionan igual en cualquier orden.
5. **Archivos.** No viajan con el mensaje. Se piden cuando alguien los quiere
   abrir, a su autor o a cualquiera que ya los haya bajado.
6. **Actualizaciones.** La PC que tiene una versión más nueva se la pasa a las
   demás. Solo se instala si está firmada con la clave privada del responsable
   (Ed25519) y es más nueva que la instalada.

La ventana y el núcleo están separados a propósito. Cuando la ventana se
esconde en la bandeja, egui deja de dibujar, pero el núcleo sigue corriendo en
su propio hilo: recibe, guarda, avisa y manda lo programado.

## Mapa del código

| Archivo | Qué hace |
|---|---|
| `main.rs` | Arranque: una sola copia abierta por usuario, limpieza tras actualizar y la ventana. |
| `core.rs` | Núcleo en su hilo: procesa lo que llega, notificaciones, recordatorios, mensajes programados, estado "Ausente". |
| `net.rs` | Red: anuncios UDP, conexiones TCP, sincronización, archivos, actualizaciones. |
| `crypto.rs` | Cifrado de las conexiones. |
| `update.rs` | Firma y verificación de actualizaciones. |
| `store.rs` | Datos locales: configuración, canales, grupos, historial, permisos, recordatorios. Fusiona los mensajes que llegan. |
| `app/` | La interfaz (egui). Solo dibuja y convierte los clics en acciones. |
| `app/mod.rs` | Estado de la ventana, ciclo de dibujo y acciones. |
| `app/sidebar.rs` | Lista de chats, aviso de actualización, tarjeta propia. |
| `app/header.rs` | Cabecera de la conversación, búsqueda, recordatorios. |
| `app/messages.rs` | Globos, archivos, encuestas, barra de acciones. |
| `app/composer.rs` | Caja de escribir, menciones, emojis, menú "+". |
| `app/dialogs.rs` | Perfil, avisos urgentes, novedades, ajustes, permisos, confirmaciones. |
| `app/forms.rs` | Crear grupo, canal, encuesta, GIF, recordatorio. |
| `view.rs` | Piezas visuales reutilizables: botones, filas, insignias, calendario. |
| `theme.rs` | Colores, tipografías (Geist) y estilo de la marca. |
| `icons.rs` | Íconos de línea dibujados con vectores. |
| `emoji.rs` | Emojis a color, dibujados por Windows (DirectWrite). |
| `richtext.rs` | Links, menciones, expedientes, *negrita* y `código` en los mensajes. |
| `images.rs`, `gifs.rs` | Miniaturas, GIF animados, búsqueda en GIPHY. |
| `platform.rs`, `tray.rs` | Windows: barra de título, notificaciones, inicio automático, bandeja. |
| `novedades.rs` | Texto de la ventana "OPC se actualizó". |
| `bin/opc-firmar.rs` | Herramienta del responsable para firmar versiones. |

**Regla importante:** el `Store` está detrás de un `Mutex` que no se puede
volver a tomar desde el mismo hilo. Nunca llames a algo que lo bloquee mientras
ya lo tenés tomado, porque la app se cuelga (fue el error de la 0.6.1). Pasá el
`&Store` como parámetro.

## Dónde se guardan las cosas

- `%APPDATA%\ChatOPC\`: `config.json` (identidad y ajustes), `canales*.json`,
  `grupos.json`, `historial\` (un archivo por conversación) y `avatares\`.
- `Descargas\Chat OPC\`: los archivos recibidos.
- `%USERPROFILE%\.chat-opc\clave-privada.txt`: la clave que firma las versiones.
  Solo existe en la PC del responsable. Guardá una copia fuera de la PC.

Algunos nombres internos siguen siendo "Chat OPC" o `chat-opc` (el `.exe`, las
carpetas, el valor del inicio automático). Si se cambian, se rompen las
instalaciones que ya existen.

## Desarrollo

```powershell
cargo build --release          # compilar
cargo test --release           # pruebas
cargo clippy --all-targets     # linter: tiene que quedar sin avisos
cargo fmt                      # formato (reglas en rustfmt.toml)
```

Para probar sin molestar a la oficina, usá variables de entorno:

| Variable | Para qué |
|---|---|
| `CHATOPC_PERFIL=nombre` | Datos aparte en `perfiles\nombre`. Sirve para abrir dos usuarios en la misma PC. |
| `CHATOPC_PUERTO=47911` | Otro puerto de descubrimiento, invisible para la red real. |
| `CHATOPC_DEMO=1` | Carga conversaciones de ejemplo. |
| `CHATOPC_DIALOGO=perfil` (`ajustes`, `grupo`, `emojis`…) | Abre esa ventana al arrancar, para sacar capturas. |

Si la app publicada está abierta, el `.exe` de `target\` queda bloqueado. En ese
caso compilá con otro `CARGO_TARGET_DIR`.

La búsqueda de GIFs necesita la clave de GIPHY en `giphy-clave.txt`. `build.rs`
la incorpora al compilar; no se guarda en el código.

## Publicar una versión

1. Subí `version` en `Cargo.toml`.
2. Agregá arriba de todo, en `src/novedades.rs`, qué trae la versión. Hay una
   prueba que falla si te lo olvidás.
3. Ejecutá `.\publicar.ps1`. Compila, firma, copia a `%USERPROFILE%\ChatOPC` y
   la abre. Desde ahí se contagia de PC en PC.

Publicar llega a toda la oficina, así que probá antes.

## Seguridad: estado actual

- ✅ El tráfico va cifrado: quien escuche la red no lee nada.
- ✅ Solo se instalan actualizaciones firmadas y más nuevas.
- ✅ Los nombres de archivos recibidos se limpian, hay límites de tamaño y
  tiempo, y los enlaces solo se abren si son web.
- ⚠️ **Las PCs no prueban quiénes son.** Un programa hecho a propósito podría
  hacerse pasar por otro compañero y pedir sus privados o mandar mensajes en su
  nombre. Plan: identidad atada a la clave de cada PC y mensajes firmados.
- ⚠️ Los ejecutables recibidos se abren sin advertencia de Windows.
- ⚠️ Todavía se aceptan conexiones sin cifrar de versiones anteriores a la 0.4.
