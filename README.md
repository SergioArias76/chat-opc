<p align="center">
  <img src="assets/logo.png" alt="Logo de OPC" width="96" />
</p>

<h1 align="center">OPC · Los programas de la oficina, sin servidor</h1>

<p align="center">
  El pack de programas internos de la Oficina Provincial de Contrataciones del Gobierno del Chubut:<br/>
  <b>Chat</b> y <b>Control de personal</b>. Un solo <code>.exe</code> para Windows, hecho en Rust.<br/>
  Cada PC habla directo con las demás de la red local.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Rust-2021-000000?style=flat-square&logo=rust&logoColor=white" alt="Rust" />
  <img src="https://img.shields.io/badge/UI-egui%200.31-4B8BBE?style=flat-square" alt="egui" />
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?style=flat-square&logo=windows&logoColor=white" alt="Windows" />
  <img src="https://img.shields.io/badge/cifrado-X25519%20%2B%20ChaCha20--Poly1305-2E7D32?style=flat-square" alt="Cifrado" />
  <img src="https://img.shields.io/badge/versi%C3%B3n-0.9.0-58A6FF?style=flat-square" alt="Versión 0.9.0" />
  <img src="https://img.shields.io/badge/licencia-MIT-yellow?style=flat-square" alt="Licencia MIT" />
</p>

<p align="center">
  <img src="docs/capturas/principal.png" alt="Ventana principal de OPC" width="820" />
</p>

> Las capturas usan el modo demo (`CHATOPC_DEMO=1` y `CHATOPC_VAC_DEMO=1`): las personas, los mensajes y los trámites son de ejemplo.

## La idea

Programas propios para la oficina que se instalen copiando dos archivos y
funcionen sin servidor, sin internet y sin permisos de administrador: alcanza
con estar en la misma red. Arriba a la izquierda se elige el programa:

- **Chat**: mensajes, avisos y archivos entre compañeros. El historial vive en
  cada PC y se sincroniza solo cuando los compañeros se vuelven a conectar.
- **Control de personal**: legajos, licencias, artículo 125, salidas
  particulares y tardanzas, con los formularios oficiales listos para imprimir.
  La base vive en una PC principal y otras guardan copia, por si esa no está.

## Chat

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

- ~19.000 líneas de Rust
- 70 pruebas automáticas
- 0 servidores
- 1 ejecutable de ~16 MB

</td>
  </tr>
  <tr>
    <td align="center"><sub>Configuración</sub></td>
    <td></td>
  </tr>
</table>

## Control de personal

Reemplaza las consultas permanentes a Recursos Humanos: cada agente ve su
situación y la administración lleva el control de toda la oficina.

| | |
|---|---|
| 🗂️ **Legajo digital** | Datos personales, ingreso a la Administración y a la OPC, cargo, área, contacto, observaciones y documentación adjunta. |
| 🏖️ **Licencias** | Vacaciones con cupo por año, períodos y saldo; otras licencias con su respaldo. Estados pendiente, autorizada o rechazada. |
| 🕐 **Salidas particulares** | 10 horas por mes con cálculo automático de lo usado y lo que queda; se reinicia cada mes y guarda el historial. |
| 📅 **Artículo 125** | Hasta 6 permisos por año, con conteo automático; se reinicia cada año calendario. |
| ⏱️ **Faltas de puntualidad** | Registro con minutos de retraso y motivo. |
| 👤 **Panel de cada agente** | Licencias, horas de salida del mes, artículo 125 y días disponibles, y su historial. Cada uno ve solo lo suyo. |
| 🧑‍💼 **Administración** | Altas, bajas y permisos de usuarios, aprobación y circuito de cada solicitud, auditoría de cada paso. |
| 📊 **Reportes** | Por agente, mes o año, exportables a Excel y a PDF. |
| 🖨️ **Formularios oficiales** | Las planillas 001 a 004 se generan con lo que se cargó: vista previa con marca BORRADOR y definitiva cuando está completa. |
| 💾 **Base replicada** | Una PC principal, copias en PCs de respaldo autorizadas, relevo automático y copia de seguridad diaria. |

<table>
  <tr>
    <td width="50%"><img src="docs/capturas/personal-admin.png" alt="Panel de administración" /></td>
    <td width="50%"><img src="docs/capturas/personal-agente.png" alt="Panel de un agente" /></td>
  </tr>
  <tr>
    <td align="center"><sub>Panel de administración</sub></td>
    <td align="center"><sub>Panel de un agente, desde otra PC</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/capturas/personal-solicitudes.png" alt="Solicitudes" /></td>
    <td width="50%"><img src="docs/capturas/personal-solicitud.png" alt="Detalle de una solicitud" /></td>
  </tr>
  <tr>
    <td align="center"><sub>Todas las solicitudes, con filtros</sub></td>
    <td align="center"><sub>Una solicitud: circuito, formulario e historial</sub></td>
  </tr>
</table>

## Tecnologías

- **Rust** con **eframe/egui** para la interfaz, dibujada a 60 FPS como máximo.
- **UDP broadcast** para descubrir compañeros y **TCP** para los mensajes.
- **X25519 + ChaCha20-Poly1305** (con HKDF) para cifrar cada conexión.
- **Ed25519** para firmar y verificar las actualizaciones.
- **SQLite** (rusqlite, incluido en el `.exe`) para la base de Control de personal.
- **PDF y Excel escritos a mano**, sin dependencias externas: formularios, reportes y planillas `.xlsx`.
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

Y para Control de personal, una base de ejemplo con cuentas de prueba
(`admin.demo` / `Oficina-Demo-Admin!27`, `agente.demo` / `Oficina-Demo-Agente!27`):

```powershell
$env:CHATOPC_PERFIL="rrhh"; $env:CHATOPC_PUERTO="47911"; $env:CHATOPC_VAC_DEMO="1"; $env:CHATOPC_PROGRAMA="vacaciones"; .\target\release\chat-opc.exe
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

Programas internos de la Oficina Provincial de Contrataciones. Es un solo `.exe`
para Windows, escrito en Rust. **No usa servidor:** cada PC habla directo con
las demás de la red de la oficina.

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

## Control de personal, en breve

```
 PC principal                    PC de respaldo                 PC de un agente
┌────────────────────┐         ┌────────────────────┐         ┌──────────────────┐
│ base.sqlite3       │ ══════► │ copia de la base   │         │ sin base         │
│ única que escribe  │  copia  │ (si la principal   │         │                  │
│ resguardo diario   │ cifrada │  falta, toma el    │         │ pide y muestra   │
│                    │ ◄═══════╪════════════════════╪════════ │ por el canal     │
└────────────────────┘ pedidos └────────────────────┘ cifrado └──────────────────┘
```

1. **Una sola PC escribe.** La principal tiene la base SQLite y atiende los
   pedidos de las demás (ingresar, ver, cargar, aprobar) por el mismo canal
   cifrado del chat. Las demás no guardan datos, salvo las de respaldo.
2. **Cada pedido se controla en la principal.** La sesión dura 10 horas; un
   agente solo puede ver y tocar lo suyo, y lo de administración exige ese
   permiso. Las contraseñas usan PBKDF2-SHA256 (compatibles con el prototipo
   Django) y hay un límite de intentos fallidos.
3. **Versión de la base.** Cada escritura sube un contador (`época`, `cambio`)
   que la principal anuncia en el broadcast. Así cada pantalla se recarga sola
   cuando algo cambia, y los respaldos saben cuándo bajar otra copia.
4. **Respaldo y relevo.** La administración elige qué PCs guardan copia. Para
   bajarla, cada una prueba con su clave quién es (desafío y respuesta). Si la
   principal no aparece durante 3 minutos, el respaldo más actualizado toma el
   relevo y sube la época. Si la vieja principal vuelve, ve que hay una base
   más nueva, aparta la suya en `anteriores\` y queda de respaldo.
5. **Formularios.** `impresos.rs` arma las planillas oficiales en PDF desde
   cero y escribe cada dato en su renglón; lo que no entra va a una hoja anexa.
   Las planillas en sí (texto, medidas y logos) **no están en este repositorio**:
   viven en la carpeta `formularios\`, que está en `.gitignore`. Si la carpeta
   existe, `build.rs` las incluye en el `.exe`; si no, OPC compila igual pero
   no imprime formularios, y `publicar.ps1` se niega a publicar.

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
| `vacaciones/` | **Control de personal** (el nombre interno del módulo es el del prototipo). |
| `vacaciones/pantalla.rs` | La interfaz: selector de programas, ingreso, paneles, solicitudes, legajos, reportes, respaldo. |
| `vacaciones/red.rs` | Principal, respaldos y relevo; sesiones y pedidos por la red. |
| `vacaciones/api.rs` | Los pedidos que se pueden hacer y quién puede hacer cada uno. |
| `vacaciones/dominio.rs` | Reglas: saldos, cupos, circuito de cada solicitud, archivos, auditoría. |
| `vacaciones/db.rs` | Esquema SQLite, verificación de integridad y copia instantánea. |
| `vacaciones/cuentas.rs`, `claves.rs` | Usuarios, permisos y contraseñas. |
| `vacaciones/reportes.rs` | Reportes y exportación a Excel. |
| `vacaciones/impresos.rs`, `pdf.rs` | Impresión de formularios (las planillas van aparte, en `formularios\`) y reportes en PDF. |

**Regla importante:** el `Store` está detrás de un `Mutex` que no se puede
volver a tomar desde el mismo hilo. Nunca llames a algo que lo bloquee mientras
ya lo tenés tomado, porque la app se cuelga (fue el error de la 0.6.1). Pasá el
`&Store` como parámetro.

## Dónde se guardan las cosas

- `%APPDATA%\ChatOPC\`: `config.json` (identidad y ajustes), `canales*.json`,
  `grupos.json`, `historial\` (un archivo por conversación) y `avatares\`.
- `%APPDATA%\ChatOPC\vacaciones\`: la base de Control de personal (`base.sqlite3`,
  solo en la principal y los respaldos), `estado.json` (rol y PCs de confianza),
  `resguardos\` (una copia por día, se guardan 30) y `anteriores\`.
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
| `CHATOPC_PROGRAMA=vacaciones` | Arranca en Control de personal. |
| `CHATOPC_VAC_DEMO=1` | Crea una base de Control de personal con personas y trámites de ejemplo. |
| `CHATOPC_VAC_USUARIO`, `CHATOPC_VAC_CLAVE` | Ingresa solo con esa cuenta, para pruebas y capturas. |

Todas funcionan solo junto con `CHATOPC_PERFIL`, para que nunca toquen los datos reales.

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
  Control de personal no: sus pedidos solo se atienden por conexiones cifradas.
- ✅ Control de personal: contraseñas con PBKDF2, límite de intentos, permisos
  revisados en la principal, auditoría de altas, cambios y autorizaciones, y
  copias solo a las PCs autorizadas (que prueban quiénes son con su clave).
- ⚠️ La primera vez, cada PC confía en la principal que encuentra; desde ahí
  solo acepta las PCs de la lista. Las PCs de respaldo guardan datos personales:
  conviene elegir pocas y de confianza.
