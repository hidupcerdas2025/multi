// =====================================================================
// AkariuMulti - Perangkat Lunak Proprietary / Proprietary Software
// (c) 2026 AkariuMulti (akariu.my.id). Seluruh hak cipta dilindungi.
//
// Berkas ini adalah bagian dari AkariuMulti, perangkat lunak
// komersial berlisensi. Dilarang menyalin, membongkar (reverse
// engineer), memodifikasi, atau mendistribusikan berkas ini di luar
// penggunaan aplikasi AkariuMulti berlisensi. Pelanggaran dapat
// dikenai sanksi sesuai hukum hak cipta yang berlaku.
//
// This file is part of AkariuMulti, licensed commercial software.
// Copying, reverse engineering, modifying, or distributing this file
// outside a licensed AkariuMulti installation is prohibited.
// =====================================================================
// wry_cdp.rs — Primitif CDP untuk akun mesin wry (Tahap A Flow
// Driver, 2026-12-04). Selama ini akun wry hanya punya eval Tauri
// (tanpa nilai balik) dan trusted_click (klik CDP titik, tanpa
// lintasan); /paste dan /upload menolak wry. Modul ini membuka
// saluran yang sama seperti webview_manager::trusted_click —
// with_webview → controller().CoreWebView2() →
// CallDevToolsProtocolMethod — untuk metode CDP lain:
//
//   cdp_call     : satu panggilan CDP generik, menunggu teks hasil.
//   eval_value   : Runtime.evaluate returnByValue — kontrak hasil
//                  sama seperti clean_webview::eval_value (teks JSON
//                  dari nilai balik skrip).
//   human_click  : klik berlintasan bezier + tempo (port dari
//                  clean_webview), kanan maupun kiri.
//   paste_text   : clipboard Win32 + Ctrl+V CDP (port).
//   upload_files : Runtime.evaluate mencari objectId input berkas,
//                  lalu DOM.setFileInputFiles (port, jalur objectId).
//
// PENTING (anti-deadlock): handler penyelesaian WebView2 diantar
// lewat antrean pesan utas utama. Karena itu fungsi-fungsi di sini
// TIDAK BOLEH dipanggil dari utas utama — penutup with_webview hanya
// MENERBITKAN panggilan lalu kembali; utas pemanggil (utas API /
// utas pekerja job) yang menunggu balasan lewat saluran mpsc,
// sementara loop kejadian Tauri di utas utama tetap memompa dan
// mengantar handler-nya. Jangan bungkus panggilan ini dengan
// run_on_main_thread.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Manager, Runtime};

const WEBVIEW_LABEL_PREFIX: &str = "google-flow";

fn webview_label(account_id: &str) -> String {
    format!("{WEBVIEW_LABEL_PREFIX}-{account_id}")
}

fn validate_account_id(account_id: &str) -> Result<(), String> {
    if account_id.is_empty()
        || account_id.len() > 128
        || !account_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("invalid account id".to_string());
    }
    Ok(())
}

/// Posisi mouse terakhir per akun (untuk lintasan klik manusiawi).
static LAST_MOUSE: Mutex<Option<HashMap<String, (f64, f64)>>> = Mutex::new(None);

fn last_mouse(account_id: &str) -> (f64, f64) {
    match LAST_MOUSE.lock() {
        Ok(guard) => guard
            .as_ref()
            .and_then(|map| map.get(account_id).copied())
            .unwrap_or((120.0, 120.0)),
        Err(_) => (120.0, 120.0),
    }
}

fn set_last_mouse(account_id: &str, pos: (f64, f64)) {
    if let Ok(mut guard) = LAST_MOUSE.lock() {
        guard
            .get_or_insert_with(HashMap::new)
            .insert(account_id.to_string(), pos);
    }
}

/// Satu panggilan CDP ke WebView akun wry; memulangkan teks JSON
/// hasil panggilannya.
#[cfg(windows)]
pub fn cdp_call<R: Runtime>(
    app: &AppHandle<R>,
    account_id: String,
    method: &str,
    params_json: &str,
) -> Result<String, String> {
    cdp_call_timeout(app, account_id, method, params_json, Duration::from_secs(15))
}

#[cfg(windows)]
fn cdp_call_timeout<R: Runtime>(
    app: &AppHandle<R>,
    account_id: String,
    method: &str,
    params_json: &str,
    timeout: Duration,
) -> Result<String, String> {
    validate_account_id(&account_id)?;
    let webview = app
        .get_webview(&webview_label(&account_id))
        .ok_or_else(|| "webview tidak ditemukan".to_string())?;
    let (sender, receiver) = std::sync::mpsc::sync_channel::<Result<String, String>>(1);
    let handler_sender = sender.clone();
    let method_owned = method.to_string();
    let params_owned = params_json.to_string();
    webview
        .with_webview(move |pw| {
            let result = (|| -> Result<(), String> {
                use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
                use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2;
                use windows_core::PCWSTR;
                let core: ICoreWebView2 = unsafe { pw.controller().CoreWebView2() }
                    .map_err(|e| e.to_string())?;
                let method_wide: Vec<u16> = method_owned
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                let params_wide: Vec<u16> = params_owned
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                let handler =
                    CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                        move |error_code, result| {
                            let mapped = match error_code {
                                Ok(()) => Ok(result),
                                Err(error) => Err(error.to_string()),
                            };
                            let _ = handler_sender.send(mapped);
                            Ok(())
                        },
                    ));
                unsafe {
                    core.CallDevToolsProtocolMethod(
                        PCWSTR::from_raw(method_wide.as_ptr()),
                        PCWSTR::from_raw(params_wide.as_ptr()),
                        &handler,
                    )
                }
                .map_err(|e| e.to_string())?;
                Ok(())
            })();
            if let Err(error) = result {
                // Panggilan gagal diterbitkan — handler tidak akan
                // menyala, jadi kirimkan kegagalannya dari sini.
                // (Balapan dengan handler tidak mungkin: handler
                // hanya menyala sesudah penerbitan berhasil.)
                let _ = sender.send(Err(error));
            }
        })
        .map_err(|e| e.to_string())?;
    receiver
        .recv_timeout(timeout)
        .map_err(|_| "CDP call timed out".to_string())?
}

/// Eval bernilai balik di akun wry: menjalankan skrip lewat
/// Runtime.evaluate (returnByValue) dan memulangkan nilai baliknya
/// sebagai teks JSON — kontrak yang sama seperti
/// clean_webview::eval_value, jadi pencari DOM yang sama bisa
/// dipakai di kedua mesin.
#[cfg(windows)]
pub fn eval_value<R: Runtime>(
    app: &AppHandle<R>,
    account_id: String,
    script: String,
) -> Result<String, String> {
    let params = serde_json::json!({
        "expression": script,
        "returnByValue": true,
    });
    let raw = cdp_call_timeout(
        app,
        account_id,
        "Runtime.evaluate",
        &params.to_string(),
        Duration::from_secs(25),
    )?;
    let parsed: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    if let Some(details) = parsed.get("exceptionDetails") {
        let text = details
            .get("exception")
            .and_then(|e| e.get("description"))
            .and_then(|d| d.as_str())
            .or_else(|| details.get("text").and_then(|t| t.as_str()))
            .unwrap_or("JavaScript exception");
        return Err(format!("eval exception: {text}"));
    }
    let result = parsed
        .get("result")
        .ok_or_else(|| "eval tanpa hasil".to_string())?;
    match result.get("value") {
        Some(value) => Ok(serde_json::to_string(value).map_err(|e| e.to_string())?),
        None => Ok("null".to_string()),
    }
}

/// Klik menyerupai manual di akun wry: lintasan bezier dari posisi
/// terakhir, langkah smoothstep, jeda bervariasi — semua kejadian
/// lewat CDP (isTrusted=true). Port dari clean_webview.
#[cfg(windows)]
pub fn human_click<R: Runtime>(
    app: &AppHandle<R>,
    account_id: String,
    x: f64,
    y: f64,
) -> Result<(), String> {
    human_click_btn(app, account_id, x, y, "left")
}

#[cfg(windows)]
pub fn human_right_click<R: Runtime>(
    app: &AppHandle<R>,
    account_id: String,
    x: f64,
    y: f64,
) -> Result<(), String> {
    human_click_btn(app, account_id, x, y, "right")
}

#[cfg(windows)]
fn human_click_btn<R: Runtime>(
    app: &AppHandle<R>,
    account_id: String,
    tx: f64,
    ty: f64,
    button: &str,
) -> Result<(), String> {
    let (sx, sy) = last_mouse(&account_id);
    let dx = tx - sx;
    let dy = ty - sy;
    let dist = (dx * dx + dy * dy).sqrt();
    let steps = ((dist / 26.0).ceil() as usize).clamp(4, 18);
    let bend = (((jitter() % 200) as f64) / 100.0 - 1.0) * 0.14;
    let cx = (sx + tx) / 2.0 - dy * bend;
    let cy = (sy + ty) / 2.0 + dx * bend;
    let send_mouse = |etype: &str, x: f64, y: f64, pressed: bool| -> Result<(), String> {
        let mut params = serde_json::json!({"type": etype, "x": x, "y": y});
        if pressed {
            params["button"] = serde_json::json!(button);
            params["clickCount"] = serde_json::json!(1);
        }
        cdp_call(app, account_id.clone(), "Input.dispatchMouseEvent", &params.to_string())
            .map(|_| ())
    };
    for i in 1..=steps {
        let t = i as f64 / steps as f64;
        let e = t * t * (3.0 - 2.0 * t);
        let px = (1.0 - e) * (1.0 - e) * sx + 2.0 * (1.0 - e) * e * cx + e * e * tx;
        let py = (1.0 - e) * (1.0 - e) * sy + 2.0 * (1.0 - e) * e * cy + e * e * ty;
        send_mouse("mouseMoved", px, py, false)?;
        std::thread::sleep(Duration::from_millis(7 + jitter() % 9));
    }
    send_mouse("mouseMoved", tx, ty, false)?;
    std::thread::sleep(Duration::from_millis(35 + jitter() % 55));
    send_mouse("mousePressed", tx, ty, true)?;
    std::thread::sleep(Duration::from_millis(45 + jitter() % 65));
    send_mouse("mouseReleased", tx, ty, true)?;
    set_last_mouse(&account_id, (tx, ty));
    Ok(())
}

/// Tempel menyerupai manual di akun wry: clipboard Windows diisi
/// lalu Ctrl+V dikirim sebagai kejadian tombol CDP — halaman
/// menerima kejadian paste asli. Port dari clean_webview.
#[cfg(windows)]
pub fn paste_text<R: Runtime>(
    app: &AppHandle<R>,
    account_id: String,
    text: String,
) -> Result<(), String> {
    set_clipboard_text(&text)?;
    let key = |etype: &str,
               key: &str,
               code: &str,
               vk: i64,
               modifiers: i64|
     -> Result<(), String> {
        let params = serde_json::json!({
            "type": etype,
            "key": key,
            "code": code,
            "windowsVirtualKeyCode": vk,
            "modifiers": modifiers,
        });
        cdp_call(app, account_id.clone(), "Input.dispatchKeyEvent", &params.to_string())
            .map(|_| ())
    };
    key("keyDown", "Control", "ControlLeft", 17, 2)?;
    key("keyDown", "v", "KeyV", 86, 2)?;
    std::thread::sleep(Duration::from_millis(25 + jitter() % 30));
    key("keyUp", "v", "KeyV", 86, 2)?;
    key("keyUp", "Control", "ControlLeft", 17, 0)?;
    Ok(())
}

/// Unggah di akun wry: cari objectId elemen input berkas lewat
/// Runtime.evaluate (tanpa returnByValue supaya hasilnya referensi
/// objek), lalu pasang berkas lewat DOM.setFileInputFiles.
/// Berkas harus sudah ada di PC.
#[cfg(windows)]
pub fn upload_files<R: Runtime>(
    app: &AppHandle<R>,
    account_id: String,
    files: Vec<String>,
    selector: Option<String>,
) -> Result<(), String> {
    for file in &files {
        if !std::path::Path::new(file).is_file() {
            return Err(format!("file tidak ditemukan di PC: {file}"));
        }
    }
    let selector = selector.unwrap_or_else(|| "input[type=file]".to_string());
    let selector_json = serde_json::to_string(&selector).map_err(|e| e.to_string())?;
    let expression = format!("document.querySelector({selector_json})");
    let params = serde_json::json!({
        "expression": expression,
        "returnByValue": false,
    });
    let raw = cdp_call(app, account_id.clone(), "Runtime.evaluate", &params.to_string())?;
    let parsed: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    let object_id = parsed
        .get("result")
        .and_then(|result| result.get("objectId"))
        .and_then(|id| id.as_str())
        .map(|id| id.to_string())
        .ok_or_else(|| {
            format!("elemen file tidak ditemukan untuk selector: {selector}")
        })?;
    let set_params = serde_json::json!({"objectId": object_id, "files": files});
    cdp_call(app, account_id, "DOM.setFileInputFiles", &set_params.to_string())?;
    Ok(())
}

/// Berkas tertunda per akun untuk penjawab dialog berkas
/// (arm_file_chooser). Diambil (remove) oleh handler kejadian
/// supaya tepat satu handler yang menjawab walau registrasi
/// ganda terjadi.
static CHOOSER_FILES: Mutex<Option<HashMap<String, Vec<String>>>> = Mutex::new(None);

/// Siapkan penjawab dialog berkas untuk akun wry: daftarkan
/// penangkap kejadian CDP Page.fileChooserOpened lalu nyalakan
/// Page.setInterceptFileChooserDialog. Sesudah ini, klik yang
/// membuka pemilih berkas TIDAK menampilkan dialog Windows —
/// kejadian ditangkap handler dan dijawab langsung dengan
/// `files` lewat Page.handleFileChooser, lalu pencegatan
/// dimatikan. Ditemukan pada latihan Tahap A (2026-12-04): klik
/// "Upload media" Flow membuka dialog OS yang tertinggal standby;
/// setFileInputFiles saja tidak mencegah dialog itu.
#[cfg(windows)]
pub fn arm_file_chooser<R: Runtime>(
    app: &AppHandle<R>,
    account_id: String,
    files: Vec<String>,
) -> Result<(), String> {
    validate_account_id(&account_id)?;
    for file in &files {
        if !std::path::Path::new(file).is_file() {
            return Err(format!("file tidak ditemukan di PC: {file}"));
        }
    }
    {
        let mut guard = CHOOSER_FILES
            .lock()
            .map_err(|_| "chooser state unavailable")?;
        guard
            .get_or_insert_with(HashMap::new)
            .insert(account_id.clone(), files);
    }
    // Daftarkan penangkap kejadian pada WebView akun ini.
    // Registrasi boleh berulang antar-penyiapan: handler mengambil
    // berkas tertunda secara atomik, jadi hanya handler pertama
    // yang menjawab; sisanya tidak menemukan apa pun dan diam.
    let webview = app
        .get_webview(&webview_label(&account_id))
        .ok_or_else(|| "webview tidak ditemukan".to_string())?;
    let (sender, receiver) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);
    let handler_account = account_id.clone();
    webview
        .with_webview(move |pw| {
            let result = (|| -> Result<(), String> {
                use webview2_com::DevToolsProtocolEventReceivedEventHandler;
                use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2;
                use windows_core::PCWSTR;
                let core: ICoreWebView2 = unsafe { pw.controller().CoreWebView2() }
                    .map_err(|e| e.to_string())?;
                let event_wide: Vec<u16> = "Page.fileChooserOpened"
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                let receiver = unsafe {
                    core.GetDevToolsProtocolEventReceiver(PCWSTR::from_raw(
                        event_wide.as_ptr(),
                    ))
                }
                .map_err(|e| e.to_string())?;
                let core_for_handler = core.clone();
                let account_for_handler = handler_account.clone();
                let handler =
                    DevToolsProtocolEventReceivedEventHandler::create(Box::new(
                        move |_sender, _args| {
                            answer_file_chooser(
                                &core_for_handler,
                                &account_for_handler,
                            );
                            Ok(())
                        },
                    ));
                let mut token = 0i64;
                unsafe {
                    receiver.add_DevToolsProtocolEventReceived(&handler, &mut token)
                }
                .map_err(|e| e.to_string())?;
                Ok(())
            })();
            let _ = sender.send(result);
        })
        .map_err(|e| e.to_string())?;
    receiver
        .recv_timeout(Duration::from_secs(10))
        .map_err(|_| "registrasi file chooser timed out".to_string())??;
    let _ = cdp_call(app, account_id.clone(), "Page.enable", "{}");
    cdp_call(
        app,
        account_id,
        "Page.setInterceptFileChooserDialog",
        "{\"enabled\":true}",
    )?;
    Ok(())
}

/// Jawab satu kejadian fileChooserOpened: ambil berkas tertunda
/// akun ini, terima pemilih berkas dengan berkas itu, matikan
/// pencegatan. Berjalan di utas UI di dalam handler WebView2 —
/// semua panggilan di sini tembak-dan-lupakan (tanpa menunggu),
/// supaya handler tidak pernah memblokir antrean pesan.
#[cfg(windows)]
fn answer_file_chooser(
    core: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2,
    account_id: &str,
) {
    use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
    use windows_core::PCWSTR;
    let files: Vec<String> = match CHOOSER_FILES.lock() {
        Ok(mut guard) => guard
            .as_mut()
            .and_then(|map| map.remove(account_id))
            .unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    if files.is_empty() {
        return;
    }
    let fire = |method: &str, params: &serde_json::Value| {
        let method_wide: Vec<u16> = method
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let params_wide: Vec<u16> = params
            .to_string()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
            |_error_code, _result| Ok(()),
        ));
        let _ = unsafe {
            core.CallDevToolsProtocolMethod(
                PCWSTR::from_raw(method_wide.as_ptr()),
                PCWSTR::from_raw(params_wide.as_ptr()),
                &handler,
            )
        };
    };
    fire(
        "Page.handleFileChooser",
        &serde_json::json!({"action": "accept", "files": files}),
    );
    fire(
        "Page.setInterceptFileChooserDialog",
        &serde_json::json!({"enabled": false}),
    );
}

/// Batalkan penyiapan dialog berkas: buang berkas tertunda dan
/// matikan pencegatan (usaha terbaik).
#[cfg(windows)]
pub fn disarm_file_chooser<R: Runtime>(
    app: &AppHandle<R>,
    account_id: String,
) -> Result<(), String> {
    validate_account_id(&account_id)?;
    if let Ok(mut guard) = CHOOSER_FILES.lock() {
        if let Some(map) = guard.as_mut() {
            map.remove(&account_id);
        }
    }
    let _ = cdp_call(
        app,
        account_id,
        "Page.setInterceptFileChooserDialog",
        "{\"enabled\":false}",
    );
    Ok(())
}

/// Benih acak sederhana dari jam (variasi lintasan/jeda).
#[cfg(windows)]
fn jitter() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0)
}

/// Pasang teks ke clipboard Windows (CF_UNICODETEXT = 13).
/// Port dari clean_webview.
#[cfg(windows)]
fn set_clipboard_text(text: &str) -> Result<(), String> {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    unsafe {
        let mut opened = false;
        for _ in 0..5 {
            if OpenClipboard(None).is_ok() {
                opened = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        if !opened {
            return Err("clipboard sedang dipakai aplikasi lain".to_string());
        }
        let result = (|| -> Result<(), String> {
            EmptyClipboard().map_err(|e| e.to_string())?;
            let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            let hglobal = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2)
                .map_err(|e| e.to_string())?;
            let ptr = GlobalLock(hglobal) as *mut u16;
            if ptr.is_null() {
                return Err("GlobalLock clipboard gagal".to_string());
            }
            std::ptr::copy_nonoverlapping(units.as_ptr(), ptr, units.len());
            let _ = GlobalUnlock(hglobal);
            // Sesudah SetClipboardData sukses, kepemilikan memori
            // pindah ke sistem — jangan dibebaskan.
            SetClipboardData(13, Some(HANDLE(hglobal.0))).map_err(|e| e.to_string())?;
            Ok(())
        })();
        let _ = CloseClipboard();
        result
    }
}

// ---- Stub non-Windows (pola yang sama seperti trusted_click) ----

#[cfg(not(windows))]
pub fn cdp_call<R: Runtime>(
    _app: &AppHandle<R>,
    _account_id: String,
    _method: &str,
    _params_json: &str,
) -> Result<String, String> {
    Err("CDP wry hanya tersedia di Windows".to_string())
}

#[cfg(not(windows))]
pub fn eval_value<R: Runtime>(
    _app: &AppHandle<R>,
    _account_id: String,
    _script: String,
) -> Result<String, String> {
    Err("eval wry hanya tersedia di Windows".to_string())
}

#[cfg(not(windows))]
pub fn human_click<R: Runtime>(
    _app: &AppHandle<R>,
    _account_id: String,
    _x: f64,
    _y: f64,
) -> Result<(), String> {
    Err("klik wry hanya tersedia di Windows".to_string())
}

#[cfg(not(windows))]
pub fn human_right_click<R: Runtime>(
    _app: &AppHandle<R>,
    _account_id: String,
    _x: f64,
    _y: f64,
) -> Result<(), String> {
    Err("klik wry hanya tersedia di Windows".to_string())
}

#[cfg(not(windows))]
pub fn paste_text<R: Runtime>(
    _app: &AppHandle<R>,
    _account_id: String,
    _text: String,
) -> Result<(), String> {
    Err("paste wry hanya tersedia di Windows".to_string())
}

#[cfg(not(windows))]
pub fn upload_files<R: Runtime>(
    _app: &AppHandle<R>,
    _account_id: String,
    _files: Vec<String>,
    _selector: Option<String>,
) -> Result<(), String> {
    Err("upload wry hanya tersedia di Windows".to_string())
}

#[cfg(not(windows))]
pub fn arm_file_chooser<R: Runtime>(
    _app: &AppHandle<R>,
    _account_id: String,
    _files: Vec<String>,
) -> Result<(), String> {
    Err("file chooser wry hanya tersedia di Windows".to_string())
}

#[cfg(not(windows))]
pub fn disarm_file_chooser<R: Runtime>(
    _app: &AppHandle<R>,
    _account_id: String,
) -> Result<(), String> {
    Err("file chooser wry hanya tersedia di Windows".to_string())
}
