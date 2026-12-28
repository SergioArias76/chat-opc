//! Integración con Windows: icono, notificaciones nativas e inactividad.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Identificador con el que Windows agrupa y muestra nuestras notificaciones.
pub const AUMID: &str = "OPC.ChatOPC";

static ICON_PNG: OnceLock<PathBuf> = OnceLock::new();

/// Ícono de 64×64 para la bandeja (sobre él se pinta el globo de no leídos).
pub fn icon_rgba() -> (Vec<u8>, u32) {
    logo_rgba(64)
}

/// El logo (assets/logo.png, generado con assets/generar-logo.py) en RGBA, de `side`×`side`.
pub fn logo_rgba(side: u32) -> (Vec<u8>, u32) {
    static PNG: &[u8] = include_bytes!("../assets/logo.png");
    let img = image::load_from_memory(PNG).expect("logo.png incluido").resize_exact(
        side,
        side,
        image::imageops::FilterType::Lanczos3,
    );
    (img.to_rgba8().into_raw(), side)
}

#[link(name = "shell32")]
extern "system" {
    fn SetCurrentProcessExplicitAppUserModelID(app_id: *const u16) -> i32;
}

#[repr(C)]
struct LastInputInfo {
    cb_size: u32,
    dw_time: u32,
}

#[link(name = "user32")]
extern "system" {
    fn GetLastInputInfo(info: *mut LastInputInfo) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetTickCount() -> u32;
}

/// Segundos desde la última vez que se tocó el teclado o el ratón.
pub fn idle_seconds() -> u64 {
    let mut info = LastInputInfo { cb_size: std::mem::size_of::<LastInputInfo>() as u32, dw_time: 0 };
    // SAFETY: estructura con el tamaño correcto inicializado, como pide la API.
    let ok = unsafe { GetLastInputInfo(&mut info) } != 0;
    if !ok {
        return 0;
    }
    // SAFETY: función sin parámetros.
    let now = unsafe { GetTickCount() };
    (now.wrapping_sub(info.dw_time) / 1000) as u64
}

/// Registra la app para que Windows muestre sus notificaciones con nombre e icono
/// propios ("OPC") en vez de aparecer como PowerShell.
pub fn setup_notifications(data_dir: &Path) {
    let png = data_dir.join("icono.png");
    let (rgba, side) = logo_rgba(256);
    let _ = image::save_buffer(&png, &rgba, side, side, image::ExtendedColorType::Rgba8);
    let _ = ICON_PNG.set(png.clone());

    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    if let Ok((key, _)) = hkcu.create_subkey(format!("Software\\Classes\\AppUserModelId\\{AUMID}")) {
        let _ = key.set_value("DisplayName", &crate::BRAND_SHORT);
        let _ = key.set_value("IconUri", &png.to_string_lossy().to_string());
    }

    let wide: Vec<u16> = AUMID.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: cadena UTF-16 terminada en cero que vive durante la llamada.
    unsafe {
        SetCurrentProcessExplicitAppUserModelID(wide.as_ptr());
    }
}

/// Muestra una notificación de Windows. `on_click` se ejecuta si la pulsan.
pub fn toast(title: &str, body: &str, on_click: impl Fn() + Send + 'static) {
    use tauri_winrt_notification::{Duration, IconCrop, Sound, Toast};
    let title = title.to_string();
    let body: String = body.chars().take(200).collect();
    std::thread::spawn(move || {
        let mut t = Toast::new(AUMID).title(&title).text1(&body).sound(Some(Sound::IM)).duration(Duration::Short);
        if let Some(png) = ICON_PNG.get() {
            t = t.icon(png, IconCrop::Circular, "");
        }
        let _ = t
            .on_activated(move |_| {
                on_click();
                Ok(())
            })
            .show();
        // Mantiene vivo el hilo un rato para recibir el clic.
        std::thread::sleep(std::time::Duration::from_secs(30));
    });
}

/// Abre un archivo con su programa predeterminado.
pub fn open_file(path: &Path) {
    let _ = std::process::Command::new("explorer").arg(path).spawn();
}

/// Abre el Explorador con el archivo seleccionado.
pub fn show_in_folder(path: &Path) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", path.display())).spawn();
}

// ---------------------------------------------------------------- Ventana principal
//
// Con la ventana oculta en la bandeja, eframe no ejecuta `update`, así que no
// procesaría los comandos de ventana: se usan las funciones de Windows directo.

use std::sync::atomic::{AtomicIsize, Ordering};

static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);

#[link(name = "user32")]
extern "system" {
    fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
    fn IsWindowVisible(hwnd: isize) -> i32;
    fn IsIconic(hwnd: isize) -> i32;
    fn SetForegroundWindow(hwnd: isize) -> i32;
    fn GetForegroundWindow() -> isize;
    fn GetAsyncKeyState(key: i32) -> i16;
}

const SW_HIDE: i32 = 0;
const SW_SHOW: i32 = 5;
const SW_RESTORE: i32 = 9;

pub fn set_main_window(hwnd: isize) {
    MAIN_HWND.store(hwnd, Ordering::Relaxed);
    style_title_bar(hwnd);
}

#[link(name = "dwmapi")]
extern "system" {
    fn DwmSetWindowAttribute(hwnd: isize, attr: u32, value: *const core::ffi::c_void, size: u32) -> i32;
}

/// Barra de título integrada al diseño: oscura, del color de la barra lateral,
/// con el logo y "OPC" arriba a la izquierda. Se conservan los botones,
/// el arrastre y el acomodo de ventanas nativos. En Windows 10 los colores a
/// medida se ignoran y queda la barra oscura estándar.
fn style_title_bar(hwnd: isize) {
    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMWA_CAPTION_COLOR: u32 = 35;
    const DWMWA_TEXT_COLOR: u32 = 36;
    // COLORREF es 0x00BBGGRR.
    let rgb = |c: eframe::egui::Color32| u32::from(c.r()) | u32::from(c.g()) << 8 | u32::from(c.b()) << 16;
    let caption = rgb(crate::theme::SIDEBAR);
    let border = rgb(eframe::egui::Color32::from_rgb(38, 42, 52));
    let text = rgb(crate::theme::TEXT);
    let dark: i32 = 1;
    // SAFETY: hwnd es la ventana principal recién creada; cada valor vive
    // durante la llamada y su tamaño es el que se informa.
    unsafe {
        DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&dark as *const i32).cast(), 4);
        DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, (&caption as *const u32).cast(), 4);
        DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, (&border as *const u32).cast(), 4);
        DwmSetWindowAttribute(hwnd, DWMWA_TEXT_COLOR, (&text as *const u32).cast(), 4);
    }
}

fn hwnd() -> Option<isize> {
    let h = MAIN_HWND.load(Ordering::Relaxed);
    (h != 0).then_some(h)
}

pub fn show_main_window() {
    if let Some(h) = hwnd() {
        // SAFETY: identificador de la ventana principal, válido mientras vive la app.
        unsafe {
            if IsIconic(h) != 0 {
                ShowWindow(h, SW_RESTORE);
            } else {
                ShowWindow(h, SW_SHOW);
            }
            SetForegroundWindow(h);
        }
    }
}

pub fn hide_main_window() {
    if let Some(h) = hwnd() {
        // SAFETY: ídem.
        unsafe {
            ShowWindow(h, SW_HIDE);
        }
    }
}

/// La ventana está a la vista (ni oculta en la bandeja ni minimizada).
pub fn main_window_shown() -> bool {
    // SAFETY: ídem.
    hwnd().is_some_and(|h| unsafe { IsWindowVisible(h) != 0 && IsIconic(h) == 0 })
}

/// La ventana está a la vista y es la que el usuario está usando.
pub fn main_window_active() -> bool {
    // SAFETY: función sin parámetros.
    main_window_shown() && hwnd() == Some(unsafe { GetForegroundWindow() })
}

/// Ctrl+V pulsado ahora mismo (egui no avisa del pegado si no hay texto).
pub fn paste_keys_down() -> bool {
    const VK_CONTROL: i32 = 0x11;
    const VK_V: i32 = 0x56;
    // SAFETY: consulta de estado de teclas, sin efectos.
    unsafe { GetAsyncKeyState(VK_CONTROL) < 0 && GetAsyncKeyState(VK_V) < 0 }
}

// ---------------------------------------------------------------- Inicio con Windows

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
// Nombre interno de siempre: cambiarlo dejaría una entrada vieja en el registro.
const RUN_VALUE: &str = "Chat OPC";

pub fn autostart_enabled() -> bool {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    hkcu.open_subkey(RUN_KEY).and_then(|k| k.get_value::<String, _>(RUN_VALUE)).is_ok()
}

/// Arranca con Windows directamente en la bandeja (`--bandeja`).
pub fn set_autostart(on: bool) -> Result<(), String> {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let (key, _) = hkcu.create_subkey(RUN_KEY).map_err(|e| e.to_string())?;
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        key.set_value(RUN_VALUE, &format!("\"{}\" --bandeja", exe.display())).map_err(|e| e.to_string())
    } else {
        match key.delete_value(RUN_VALUE) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }
}

// ---------------------------------------------------------------- Portapapeles

/// Lo que hay en el portapapeles cuando no es texto.
pub enum Clip {
    Image { width: usize, height: usize, rgba: Vec<u8> },
    Files(Vec<PathBuf>),
}

pub fn clipboard_non_text() -> Option<Clip> {
    let mut cb = arboard::Clipboard::new().ok()?;
    if cb.get_text().is_ok_and(|t| !t.is_empty()) {
        return None;
    }
    if let Ok(files) = cb.get().file_list() {
        if !files.is_empty() {
            return Some(Clip::Files(files));
        }
    }
    let img = cb.get_image().ok()?;
    Some(Clip::Image { width: img.width, height: img.height, rgba: img.bytes.into_owned() })
}

pub fn copy_text(text: &str) {
    if let Ok(mut cb) = arboard::Clipboard::new() {
        let _ = cb.set_text(text.to_string());
    }
}

// ---------------------------------------------------------------- Una sola instancia
//
// Dos copias de OPC abiertas con el mismo usuario se reparten los mensajes y se
// pisan los archivos. La primera toma un mutex con nombre; si se abre otra,
// le pide a la primera (con un evento con nombre) que muestre su ventana y
// se cierra. Los nombres dependen de la carpeta de datos, así los perfiles de
// prueba (CHATOPC_PERFIL) no chocan con la app real.

static SHOW_EVENT: AtomicIsize = AtomicIsize::new(0);

#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(attrs: *const std::ffi::c_void, initial_owner: i32, name: *const u16) -> isize;
    fn CreateEventW(attrs: *const std::ffi::c_void, manual_reset: i32, initial: i32, name: *const u16) -> isize;
    fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> isize;
    fn SetEvent(h: isize) -> i32;
    fn CloseHandle(h: isize) -> i32;
    fn WaitForSingleObject(h: isize, ms: u32) -> u32;
}

#[link(name = "user32")]
extern "system" {
    fn AllowSetForegroundWindow(pid: u32) -> i32;
}

const WAIT_OBJECT_0: u32 = 0;
const WAIT_ABANDONED: u32 = 0x80;
const INFINITE: u32 = u32::MAX;
const EVENT_MODIFY_STATE: u32 = 0x0002;
const ASFW_ANY: u32 = u32::MAX;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Clave estable entre versiones (FNV-1a de la carpeta de datos en minúsculas).
fn instance_key() -> String {
    let dir = crate::store::data_dir().to_string_lossy().to_lowercase();
    let hash = dir.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
    format!("{hash:016x}")
}

/// Devuelve `true` si esta es la única copia de OPC del usuario y debe seguir.
/// Si ya hay otra abierta, le pide que se muestre (salvo `quiet`) y devuelve `false`.
/// `wait_restart`: venimos de una actualización y la versión anterior todavía
/// se está cerrando; se la espera unos segundos en vez de rendirse.
pub fn claim_single_instance(wait_restart: bool, quiet: bool) -> bool {
    let key = instance_key();
    let mutex_name = wide(&format!("Local\\ChatOPC-{key}"));
    let event_name = wide(&format!("Local\\ChatOPC-mostrar-{key}"));
    // SAFETY: nombres terminados en 0; los identificadores se guardan mientras vive la app.
    unsafe {
        let mutex = CreateMutexW(std::ptr::null(), 0, mutex_name.as_ptr());
        if mutex == 0 {
            return true; // sin mutex no se puede saber: mejor abrir que no abrir
        }
        let waited = WaitForSingleObject(mutex, if wait_restart { 20_000 } else { 0 });
        if waited == WAIT_OBJECT_0 || waited == WAIT_ABANDONED {
            // Somos la instancia principal (el mutex queda tomado hasta salir).
            SHOW_EVENT.store(CreateEventW(std::ptr::null(), 0, 0, event_name.as_ptr()), Ordering::Relaxed);
            return true;
        }
        CloseHandle(mutex);
        if !quiet {
            AllowSetForegroundWindow(ASFW_ANY);
            for _ in 0..25 {
                let ev = OpenEventW(EVENT_MODIFY_STATE, 0, event_name.as_ptr());
                if ev != 0 {
                    SetEvent(ev);
                    CloseHandle(ev);
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        }
        false
    }
}

/// En la instancia principal: cada vez que se abra otra copia, mostrar la ventana.
pub fn listen_show_requests(on_show: impl Fn() + Send + 'static) {
    let ev = SHOW_EVENT.load(Ordering::Relaxed);
    if ev == 0 {
        return;
    }
    let _ = std::thread::Builder::new().name("chat-opc-mostrar".into()).spawn(move || loop {
        // SAFETY: evento propio, abierto durante toda la vida de la app.
        if unsafe { WaitForSingleObject(ev, INFINITE) } != WAIT_OBJECT_0 {
            return;
        }
        show_main_window();
        on_show();
    });
}

// ---------------------------------------------------------------- Mensajes de Windows

#[repr(C)]
struct Msg {
    hwnd: isize,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    pt: [i32; 2],
    private: u32,
}

#[link(name = "user32")]
extern "system" {
    fn MsgWaitForMultipleObjects(count: u32, handles: *const isize, wait_all: i32, ms: u32, mask: u32) -> u32;
    fn PeekMessageW(msg: *mut Msg, hwnd: isize, min: u32, max: u32, remove: u32) -> i32;
    fn TranslateMessage(msg: *const Msg) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> isize;
}

/// Atiende los mensajes de Windows del hilo actual, esperando hasta `ms` a que llegue alguno.
/// Lo usa el hilo del ícono de la bandeja, que no depende de la ventana.
pub fn pump_messages(ms: u32) {
    const QS_ALLINPUT: u32 = 0x04FF;
    const PM_REMOVE: u32 = 1;
    // SAFETY: estructura MSG del tamaño correcto, usada solo en este hilo.
    unsafe {
        MsgWaitForMultipleObjects(0, std::ptr::null(), 0, ms, QS_ALLINPUT);
        let mut msg: Msg = std::mem::zeroed();
        while PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
