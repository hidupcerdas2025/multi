use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use tauri::path::BaseDirectory;
use tauri::webview::WebviewBuilder;
use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewUrl};
#[allow(dead_code)]
const GOOGLE_FLOW_URL: &str = "https://flow.google";
const WEBVIEW_LABEL_PREFIX: &str = "google-flow";
const MAX_CACHED_WEBVIEWS: usize = 10;

pub struct WebviewManager {
    active_account_id: Mutex<Option<String>>,
    visible: Mutex<bool>,
    cached_accounts: Mutex<HashMap<String, u64>>,
    usage_counter: Mutex<u64>,
    operation: Mutex<()>,
}

impl Default for WebviewManager {
    fn default() -> Self {
        Self {
            active_account_id: Mutex::new(None),
            visible: Mutex::new(false),
            cached_accounts: Mutex::new(HashMap::new()),
            usage_counter: Mutex::new(0),
            operation: Mutex::new(()),
        }
    }
}

fn webview_label(account_id: &str) -> String {
    format!("{WEBVIEW_LABEL_PREFIX}-{account_id}")
}

fn touch_account(state: &WebviewManager, account_id: &str) -> Result<(), String> {
    let mut counter = state
        .usage_counter
        .lock()
        .map_err(|_| "webview state unavailable")?;
    *counter = counter.wrapping_add(1);
    let mut cached = state
        .cached_accounts
        .lock()
        .map_err(|_| "webview state unavailable")?;
    cached.insert(account_id.to_string(), *counter);
    Ok(())
}

fn validate_account_id(account_id: &str) -> Result<(), String> {
    if account_id.is_empty()
        || account_id.len() > 128
        || !account_id.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '-' || character == '_'
        })
    {
        return Err("invalid account id".to_string());
    }
    Ok(())
}

fn profile_path<R: Runtime>(app: &AppHandle<R>, account_id: &str) -> Result<PathBuf, String> {
    let root = app
        .path()
        .resolve("webview-profiles", BaseDirectory::AppLocalData)
        .map_err(|e| e.to_string())?;
    let profile = root.join(account_id);
    if profile.parent() != Some(root.as_path()) {
        return Err("invalid account profile path".to_string());
    }
    Ok(profile)
}

fn validate_bounds(x: f64, y: f64, width: f64, height: f64) -> Result<(), String> {
    if ![x, y, width, height].iter().all(|value| value.is_finite())
        || x < 0.0
        || y < 0.0
        || width <= 0.0
        || height <= 0.0
    {
        return Err("invalid WebView bounds".to_string());
    }
    Ok(())
}

pub fn open<R: Runtime>(
    app: &AppHandle<R>,
    account_id: String,
    url: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Result<(), String> {
    let state = app.state::<WebviewManager>();
    let operation = state
        .operation
        .lock()
        .map_err(|_| "webview state unavailable")?;
    validate_account_id(&account_id)?;
    validate_bounds(x, y, width, height)?;
    let window = app
        .get_window("main")
        .ok_or_else(|| "main window not found".to_string())?;

    let page_zoom = crate::automation_store::load_settings(app)
        .page_zoom
        .clamp(0.5, 1.5);
    let requested_label = webview_label(&account_id);
    let active_account = state
        .active_account_id
        .lock()
        .map_err(|_| "webview state unavailable")?
        .clone();
    if let Some(active_id) = active_account.as_deref() {
        if active_id != account_id {
            if let Some(webview) = app.get_webview(&webview_label(active_id)) {
                webview.hide().map_err(|e| e.to_string())?;
            }
        }
    }

    if let Some(webview) = app.get_webview(&requested_label) {
        webview
            .set_position(tauri::LogicalPosition::new(x, y))
            .map_err(|e| e.to_string())?;
        webview
            .set_size(tauri::LogicalSize::new(width, height))
            .map_err(|e| e.to_string())?;
        webview.show().map_err(|e| e.to_string())?;
        let _ = webview.set_zoom(page_zoom);
        *state
            .active_account_id
            .lock()
            .map_err(|_| "webview state unavailable")? = Some(account_id.clone());
        *state
            .visible
            .lock()
            .map_err(|_| "webview state unavailable")? = true;
        touch_account(&state, &account_id)?;
        return Ok(());
    }

    {
        let mut cached = state
            .cached_accounts
            .lock()
            .map_err(|_| "webview state unavailable")?;
        if cached.len() >= MAX_CACHED_WEBVIEWS {
            let eviction = cached
                .iter()
                .filter(|(id, _)| Some(id.as_str()) != active_account.as_deref())
                .min_by_key(|(_, last_used)| **last_used)
                .map(|(id, _)| id.clone());
            if let Some(evicted_id) = eviction {
                if let Some(webview) = app.get_webview(&webview_label(&evicted_id)) {
                    webview.close().map_err(|e| e.to_string())?;
                }
                cached.remove(&evicted_id);
            }
        }
    }

    let profile = profile_path(app, &account_id)?;
    let parsed_url = WebviewUrl::External(
        url.parse().map_err(|_| "invalid URL")?,
    );
    // Folder unduhan bersama untuk semua akun (Tahap 2): hasil download
    // dari WebView (mis. video dari Flow) diarahkan ke folder hasil
    // dari setelan otomasi (Tahap 5; bawaan AppLocalData/flow-downloads).
    // Folder dihitung ulang pada SETIAP unduhan agar perubahan
    // setelan langsung berlaku tanpa membuka ulang WebView.
    let download_app = app.clone();
    let builder = WebviewBuilder::new(requested_label, parsed_url)
        .data_directory(profile)
        .on_download(move |_webview, event| {
            match event {
                tauri::webview::DownloadEvent::Requested { destination, .. } => {
                    if let Some(file_name) = destination.file_name().map(|n| n.to_os_string()) {
                        let dir = crate::automation_store::downloads_dir(&download_app);
                        let mut target = dir.join(&file_name);
                        // Jangan timpa berkas yang sudah ada: unduhan
                        // kedua bernama sama GAGAL DIAM-DIAM di WebView2
                        // bila jalur tujuan persis sama (terbukti live
                        // 2026-12-10: toast "telah diunduh" muncul tetapi
                        // berkas tidak pernah mendarat sampai berkas lama
                        // diganti namanya). Beri akhiran (1), (2), ...
                        // seperti Chromium.
                        if target.exists() {
                            let stem = target
                                .file_stem()
                                .map(|s| s.to_string_lossy().to_string())
                                .unwrap_or_default();
                            let ext = target
                                .extension()
                                .map(|e| e.to_string_lossy().to_string())
                                .unwrap_or_default();
                            let mut n = 1u32;
                            loop {
                                let candidate = if ext.is_empty() {
                                    dir.join(format!("{stem} ({n})"))
                                } else {
                                    dir.join(format!("{stem} ({n}).{ext}"))
                                };
                                if !candidate.exists() {
                                    target = candidate;
                                    break;
                                }
                                n += 1;
                            }
                        }
                        *destination = target;
                    }
                    true
                }
                tauri::webview::DownloadEvent::Finished { path, success, .. } => {
                    eprintln!("[akariumulti-download] finished success={success} path={path:?}");
                    true
                }
                _ => true,
            }
        })
        .on_navigation(|url| url.scheme() == "https")
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny);

    let webview = window
        .add_child(
            builder,
            tauri::LogicalPosition::new(x, y),
            tauri::LogicalSize::new(width, height),
        )
        .map_err(|e| e.to_string())?;
    let _ = webview.set_zoom(page_zoom);
    install_auto_download_permission(&webview);

    *state
        .active_account_id
        .lock()
        .map_err(|_| "webview state unavailable")? = Some(account_id.clone());
    *state
        .visible
        .lock()
        .map_err(|_| "webview state unavailable")? = true;
    touch_account(&state, &account_id)?;
    drop(operation);
    Ok(())
}

/// Terapkan zoom setelan ke semua WebView akun yang sedang
/// terbuka (live-apply saat setelan disimpan dari panel) —
/// halaman langsung menyesuaikan tanpa buka ulang akun.
/// Atur zoom satu WebView akun saja (dipakai driver Flow
/// untuk melebarkan layout efektif selama job pada jendela
/// sempit, lalu memulihkan zoom setelan user sesudahnya).
pub fn set_account_zoom<R: Runtime>(app: &AppHandle<R>, account_id: &str, zoom: f64) {
    if let Some(webview) = app.get_webview(&webview_label(account_id)) {
        let _ = webview.set_zoom(zoom);
    }
}

pub fn apply_page_zoom<R: Runtime>(app: &AppHandle<R>, zoom: f64) {
    let state = app.state::<WebviewManager>();
    let ids: Vec<String> = match state.cached_accounts.lock() {
        Ok(guard) => guard.keys().cloned().collect(),
        Err(_) => Vec::new(),
    };
    for id in ids {
        if let Some(webview) = app.get_webview(&webview_label(&id)) {
            let _ = webview.set_zoom(zoom);
        }
    }
}

pub fn close<R: Runtime>(app: &AppHandle<R>, account_id: Option<String>) -> Result<(), String> {
    let state = app.state::<WebviewManager>();
    let operation = state
        .operation
        .lock()
        .map_err(|_| "webview state unavailable")?;
    let active_account = state
        .active_account_id
        .lock()
        .map_err(|_| "webview state unavailable")?
        .clone();
    if let Some(active_id) = active_account {
        if account_id
            .as_deref()
            .map_or(true, |requested_id| requested_id == active_id)
        {
            if let Some(webview) = app.get_webview(&webview_label(&active_id)) {
                webview.hide().map_err(|e| e.to_string())?;
            }
        }
    }
    *state
        .visible
        .lock()
        .map_err(|_| "webview state unavailable")? = false;
    drop(operation);
    Ok(())
}

pub fn resize<R: Runtime>(
    app: &AppHandle<R>,
    account_id: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Result<(), String> {
    validate_bounds(x, y, width, height)?;
    let state = app.state::<WebviewManager>();
    let active_account = state
        .active_account_id
        .lock()
        .map_err(|_| "webview state unavailable")?
        .clone();
    if active_account.as_deref() != Some(account_id.as_str()) {
        return Ok(());
    }
    if let Some(webview) = app.get_webview(&webview_label(&account_id)) {
        webview
            .set_position(tauri::LogicalPosition::new(x, y))
            .map_err(|e| e.to_string())?;
        webview
            .set_size(tauri::LogicalSize::new(width, height))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn remove<R: Runtime>(app: &AppHandle<R>, account_id: String) -> Result<bool, String> {
    validate_account_id(&account_id)?;
    let state = app.state::<WebviewManager>();
    let _operation = state
        .operation
        .lock()
        .map_err(|_| "webview state unavailable")?;
    let label = webview_label(&account_id);

    if let Some(webview) = app.get_webview(&label) {
        webview.close().map_err(|e| e.to_string())?;
    }
    {
        let mut cached = state
            .cached_accounts
            .lock()
            .map_err(|_| "webview state unavailable")?;
        cached.remove(&account_id);
    }
    {
        let mut active = state
            .active_account_id
            .lock()
            .map_err(|_| "webview state unavailable")?;
        if active.as_deref() == Some(account_id.as_str()) {
            *active = None;
            *state
                .visible
                .lock()
                .map_err(|_| "webview state unavailable")? = false;
        }
    }

    let profile = profile_path(app, &account_id)?;
    if !profile.exists() {
        return Ok(true);
    }
    match std::fs::remove_dir_all(&profile) {
        Ok(()) => Ok(true),
        Err(error) => {
            eprintln!("[flowpilot-webview] profile cleanup pending account={account_id}: {error}");
            Ok(false)
        }
    }
}
// FUNGSI UNTUK MEREFRESH HALAMAN
pub fn reload<R: Runtime>(app: &AppHandle<R>, account_id: String) -> Result<(), String> {
    if let Some(webview) = app.get_webview(&webview_label(&account_id)) {
        // Menyuntikkan perintah Javascript untuk me-refresh halaman
        webview.eval("window.location.reload();").map_err(|e| e.to_string())?;
    }
    Ok(())
}

// FUNGSI UNTUK PINDAH KE URL TERTENTU (Tool Generate Masal / kembali ke Flow)
pub fn navigate<R: Runtime>(
    app: &AppHandle<R>,
    account_id: String,
    url: String,
) -> Result<(), String> {
    validate_account_id(&account_id)?;
    let parsed: tauri::Url = url.parse().map_err(|_| "invalid URL".to_string())?;
    // Keamanan: hanya https dan hanya domain Google Flow
    let host_ok = matches!(parsed.host_str(), Some("flow.google") | Some("flow.google.com"));
    if parsed.scheme() != "https" || !host_ok {
        return Err("URL tidak diizinkan".to_string());
    }
    let escaped = parsed.as_str().replace('\\', "\\\\").replace('"', "\\\"");
    if let Some(webview) = app.get_webview(&webview_label(&account_id)) {
        webview
            .eval(&format!("window.location.href = \"{}\";", escaped))
            .map_err(|e| e.to_string())?;
    } else {
        return Err("webview tidak ditemukan".to_string());
    }
    Ok(())
}

// ============================================================
// API helpers (Tahap 1) — dipakai server API lokal.
// Fungsi lama di atas tidak diubah sama sekali.
// ============================================================

pub fn active_account_id<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    let state = app.state::<WebviewManager>();
    let current = state.active_account_id.lock().ok()?.clone();
    current
}

pub fn open_default_bounds<R: Runtime>(
    app: &AppHandle<R>,
    account_id: String,
    url: String,
) -> Result<(), String> {
    let window = app
        .get_window("main")
        .ok_or_else(|| "main window not found".to_string())?;
    // open() menerima piksel LOGIS (dipakai sebagai LogicalPosition /
    // LogicalSize), sedangkan inner_size() adalah piksel FISIK —
    // konversi dulu memakai scale factor jendela.
    let scale_factor = window.scale_factor().map_err(|e| e.to_string())?;
    let size = window
        .inner_size()
        .map_err(|e| e.to_string())?
        .to_logical::<f64>(scale_factor);
    if size.width == 0.0 || size.height == 0.0 {
        return Err("main window has zero size".to_string());
    }
    // Tiru bounds versi GUI: frontend (FlowShell di src/App.tsx)
    // mengirim getBoundingClientRect() elemen .webview-host. Dari
    // layout CSS (src/styles/global.css) pada keadaan normal
    // (bukan full view, jendela > 800px):
    //   x      = padding kiri .app 20 + lebar aside 240 + gap 20 = 280
    //   y      = padding atas .app 20 + tinggi .flow-bar 68      = 88
    //   width  = lebar jendela - x - padding kanan .app 20
    //   height = 100vh - 108 (.webview-host), min 300
    // Pada jendela <= 800px sidebar menyusut (aside 60, padding
    // .app 10): x = 90, y = 78, width = lebar - 100; rumus tinggi
    // .webview-host tidak berubah.
    let (x, y, width) = if size.width > 800.0 {
        (280.0, 88.0, size.width - 300.0)
    } else {
        (90.0, 78.0, size.width - 100.0)
    };
    let height = (size.height - 108.0).max(300.0);
    if width <= 0.0 {
        return Err("main window too small for default WebView bounds".to_string());
    }
    let account_id_for_event = account_id.clone();
    let result = open(app, account_id, url, x, y, width, height);
    if result.is_ok() {
        // Jalur API/worker membuka WebView dengan bounds rumus di atas
        // layar apa pun yang sedang tampil, sehingga halaman tampak
        // melayang menutupi aplikasi. Beri tahu frontend agar berpindah
        // ke layar Flow akun ini (sama seperti klik manual); FlowShell
        // lalu memasang ulang WebView pada bounds layout yang sebenarnya
        // (di bawah toolbar). Kegagalan emit tidak menggagalkan buka.
        let _ = app.emit("akariu-open-account", &account_id_for_event);
    }
    result
}

// ============================================================
// API helpers (Tahap 2) — dipakai server API lokal.
// ============================================================

// FUNGSI UNTUK MENJALANKAN JAVASCRIPT DI HALAMAN WEBVIEW AKUN.
// Eval di Tauri bersifat satu arah: skrip dijalankan, tapi nilai
// baliknya tidak bisa dibaca. Error hanya bila WebView tidak ada
// atau eval gagal dikirim.
pub fn eval_js<R: Runtime>(app: &AppHandle<R>, account_id: String, script: String) -> Result<(), String> {
    validate_account_id(&account_id)?;
    if let Some(webview) = app.get_webview(&webview_label(&account_id)) {
        webview.eval(&script).map_err(|e| e.to_string())
    } else {
        Err("webview tidak ditemukan".to_string())
    }
}

// FUNGSI KLIK TERPERCAYA — mengirim klik mouse lewat protokol
// DevTools WebView2 (CDP Input.dispatchMouseEvent). Klik lewat CDP
// dianggap halaman sebagai klik asli (isTrusted=true), berbeda
// dengan el.click() dari JavaScript yang sintetis dan ditolak
// sebagian tombol Flow (terbukti: tombol generate mode Gambar).
// Koordinat = piksel CSS relatif terhadap viewport halaman
// (samakan dengan getBoundingClientRect di halaman).
#[cfg(windows)]
pub fn trusted_click<R: Runtime>(
    app: &AppHandle<R>,
    account_id: String,
    x: f64,
    y: f64,
) -> Result<(), String> {
    validate_account_id(&account_id)?;
    let webview = app
        .get_webview(&webview_label(&account_id))
        .ok_or_else(|| "webview tidak ditemukan".to_string())?;
    let (sender, receiver) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);
    webview
        .with_webview(move |pw| {
            let result = (|| -> Result<(), String> {
                use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
                use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2;
                use windows_core::PCWSTR;
                let core: ICoreWebView2 = unsafe { pw.controller().CoreWebView2() }
                    .map_err(|e| e.to_string())?;
                // Binding webview2-com 0.38 minta PCWSTR mentah, bukan &str:
                // buat string UTF-16 berakhiran nol dan jaga tetap hidup
                // selama pemanggilan.
                let method_wide: Vec<u16> = "Input.dispatchMouseEvent"
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                for etype in ["mousePressed", "mouseReleased"] {
                    let params = format!(
                        "{{\"type\":\"{etype}\",\"x\":{x},\"y\":{y},\"button\":\"left\",\"clickCount\":1}}"
                    );
                    let params_wide: Vec<u16> = params
                        .encode_utf16()
                        .chain(std::iter::once(0))
                        .collect();
                    let handler = CallDevToolsProtocolMethodCompletedHandler::create(
                        Box::new(|_error_code, _result| Ok(())),
                    );
                    unsafe {
                        core.CallDevToolsProtocolMethod(
                            PCWSTR::from_raw(method_wide.as_ptr()),
                            PCWSTR::from_raw(params_wide.as_ptr()),
                            &handler,
                        )
                    }
                    .map_err(|e| e.to_string())?;
                }
                Ok(())
            })();
            let _ = sender.send(result);
        })
        .map_err(|e| e.to_string())?;
    receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .map_err(|_| "trusted click timed out".to_string())?
}

#[cfg(not(windows))]
pub fn trusted_click<R: Runtime>(
    _app: &AppHandle<R>,
    _account_id: String,
    _x: f64,
    _y: f64,
) -> Result<(), String> {
    Err("trusted_click hanya tersedia di Windows".to_string())
}


/// Izinkan otomatis izin WebView2 "unduhan otomatis ganda"
/// (MULTIPLE_AUTOMATIC_DOWNLOADS) pada WebView akun yang baru
/// dibuat. Tanpa ini, unduhan dari Flow tertahan dialog izin
/// "situs ingin mengunduh banyak berkas" sampai user mengklik
/// Allow manual — terbukti live 2026-12-05: rantai klik unduh
/// yang benar persis tidak menghasilkan berkas sama sekali
/// sebelum dialog itu di-Allow, dan langsung berhasil
/// sesudahnya. Izin per profil memang tersimpan sesudah Allow
/// manual pertama, tetapi pembeli tidak seharusnya menebak
/// itu; izin LAIN tidak disentuh hook ini.
#[cfg(windows)]
fn install_auto_download_permission<R: Runtime>(webview: &tauri::Webview<R>) {
    let _ = webview.with_webview(|pw| {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            ICoreWebView2, COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS,
            COREWEBVIEW2_PERMISSION_STATE_ALLOW,
        };
        use webview2_com::PermissionRequestedEventHandler;
        let core: ICoreWebView2 = match unsafe { pw.controller().CoreWebView2() } {
            Ok(c) => c,
            Err(_) => return,
        };
        let handler = PermissionRequestedEventHandler::create(Box::new(|_sender, args| {
            if let Some(args) = args {
                unsafe {
                    let mut kind = webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_PERMISSION_KIND::default();
                    if args.PermissionKind(&mut kind).is_ok()
                        && kind.0
                            == COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS.0
                    {
                        let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW);
                    }
                }
            }
            Ok(())
        }));
        let mut token = 0i64;
        let _ = unsafe { core.add_PermissionRequested(&handler, &mut token) };
    });
}

#[cfg(not(windows))]
fn install_auto_download_permission<R: Runtime>(_webview: &tauri::Webview<R>) {}
