use std::time::Duration;
use tauri::Manager;

mod account_store;
mod service_store;
mod license_store;
mod webview_manager;
mod clean_webview;
mod wry_cdp;
mod api_server;
mod jobs;
mod vids_driver;
mod flow_driver;
mod automation_store;

async fn run_on_ui_thread<F, T>(app: &tauri::AppHandle, operation: F) -> Result<T, String>
where
    F: FnOnce() -> Result<T, String> + Send + 'static,
    T: Send + 'static,
{
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    app.run_on_main_thread(move || {
        let _ = sender.send(operation());
    })
    .map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        receiver
            .recv_timeout(Duration::from_secs(30))
            .map_err(|_| "WebView operation timed out".to_string())?
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn open_google_flow(
    app: tauri::AppHandle,
    account_id: String,
    url: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Result<(), String> {
    
    // ==============================================================
    // GEMBOK LAPIS KEDUA (HARD-CHECK DI MESIN RUST)
    // Pastikan pengguna benar-benar memiliki lisensi yang sah 
    // sebelum mesin Rust mengizinkan browser WebView terbuka!
    // ==============================================================
    // Gerbang memakai state yang LOLOS pemeriksaan lokal (status
    // terisi, belum kedaluwarsa, validasi terakhir masih segar) —
    // bukan sekadar berkas state ada.
    let has_license = license_store::current_valid_state(app.clone()).is_some();
        
    if !has_license {
        return Err("Akses ditolak: Anda tidak memiliki lisensi yang valid. Silakan beli atau aktivasi lisensi Anda terlebih dahulu.".to_string());
    }

    // AKUN MESIN BERSIH (Tahap 2): WebView wry tidak bisa memuat
    // Google Vids/Docs/Slides (tabrakan nama 'ipc' dengan suntikan
    // wry), jadi akun beregine "clean" (atau ber-URL keluarga Docs)
    // dibuka sebagai jendela anak WebView2 bersih di area yang sama.
    #[cfg(windows)]
    if crate::clean_webview::is_clean_account(&app, &account_id, &url) {
        // Sembunyikan WebView wry yang sedang aktif agar tidak
        // bertumpuk dengan jendela bersih di area yang sama.
        let hide_app = app.clone();
        let _ = run_on_ui_thread(&app, move || {
            webview_manager::close(&hide_app, None)
        })
        .await;
        let scale = app
            .get_webview_window("main")
            .and_then(|w| w.scale_factor().ok())
            .unwrap_or(1.0);
        return crate::clean_webview::open(
            &app, account_id, url, x, y, width, height, scale,
        );
    }
    // Jalur wry: sembunyikan jendela bersih yang sedang tampil.
    #[cfg(windows)]
    crate::clean_webview::hide_active();

    let operation_app = app.clone();
    run_on_ui_thread(&app, move || {
        webview_manager::open(&operation_app, account_id, url, x, y, width, height) 
    })
    .await
}

#[tauri::command]
async fn close_google_flow(
    app: tauri::AppHandle,
    account_id: Option<String>,
) -> Result<(), String> {
    #[cfg(windows)]
    if crate::clean_webview::owns_account(account_id.as_deref()) {
        return crate::clean_webview::close(account_id);
    }
    let operation_app = app.clone();
    run_on_ui_thread(&app, move || {
        webview_manager::close(&operation_app, account_id)
    })
    .await
}
#[tauri::command]
async fn reload_google_flow(
    app: tauri::AppHandle,
    account_id: String,
) -> Result<(), String> {
    #[cfg(windows)]
    if crate::clean_webview::owns_account(Some(&account_id)) {
        return crate::clean_webview::reload(account_id);
    }
    let operation_app = app.clone();
    run_on_ui_thread(&app, move || {
        webview_manager::reload(&operation_app, account_id)
    })
    .await
}
#[tauri::command]
async fn navigate_google_flow(
    app: tauri::AppHandle,
    account_id: String,
    url: String,
) -> Result<(), String> {
    #[cfg(windows)]
    if crate::clean_webview::owns_account(Some(&account_id)) {
        return crate::clean_webview::navigate(account_id, url);
    }
    let operation_app = app.clone();
    run_on_ui_thread(&app, move || {
        webview_manager::navigate(&operation_app, account_id, url)
    })
    .await
}
#[tauri::command]
async fn resize_google_flow(
    app: tauri::AppHandle,
    account_id: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Result<(), String> {
    #[cfg(windows)]
    if crate::clean_webview::owns_account(Some(&account_id)) {
        let scale = app
            .get_webview_window("main")
            .and_then(|w| w.scale_factor().ok())
            .unwrap_or(1.0);
        return crate::clean_webview::set_bounds(account_id, x, y, width, height, scale);
    }
    let operation_app = app.clone();
    run_on_ui_thread(&app, move || {
        webview_manager::resize(&operation_app, account_id, x, y, width, height)
    })
    .await
}

#[tauri::command]
async fn remove_google_flow_account(
    app: tauri::AppHandle,
    account_id: String,
) -> Result<bool, String> {
    #[cfg(windows)]
    if crate::clean_webview::owns_account(Some(&account_id)) {
        let _ = crate::clean_webview::destroy(account_id.clone());
    }
    let operation_app = app.clone();
    run_on_ui_thread(&app, move || {
        webview_manager::remove(&operation_app, account_id)
    })
    .await
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    // Pengecekan IF dihapus agar bebas buka link apapun
    std::process::Command::new("cmd")
        .args(["/C", "start", "", &url])
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn expand_main_window(app: tauri::AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window not found".to_string())?;
    window.set_resizable(true).map_err(|e| e.to_string())?;
    window
        .set_size(tauri::Size::Physical(tauri::PhysicalSize {
            width: 900,
            height: 650,
        }))
        .map_err(|e| e.to_string())?;
    window
        .set_min_size(Some(tauri::Size::Physical(tauri::PhysicalSize {
            width: 800,
            height: 600,
        })))
        .map_err(|e| e.to_string())?;
    window.center().map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(webview_manager::WebviewManager::default())
        .setup(|app| {
            api_server::start(app.handle().clone());
            crate::jobs::start_worker(app.handle().clone());
            // Validasi ulang berkala tiap 6 jam selama aplikasi
            // berjalan: menutup celah lisensi/trial yang
            // diperpanjang dengan tidak pernah menutup aplikasi.
            // Hasil tidak valid menghapus state (perilaku
            // validate_license); kegagalan jaringan diabaikan —
            // gerbang kesegaran 48 jam di license_store yang
            // menjadi penegaknya.
            let license_handle = app.handle().clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_secs(6 * 3600));
                let h = license_handle.clone();
                let _ = tauri::async_runtime::block_on(
                    license_store::validate_license(h),
                );
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            expand_main_window,
            open_external_url,
            open_google_flow,
            close_google_flow,
            resize_google_flow,
            reload_google_flow, 
            navigate_google_flow,
            remove_google_flow_account,
            license_store::get_device_id,
            license_store::get_license_state,
            license_store::activate_license,
            license_store::validate_license,
            license_store::clear_license_state,
            account_store::load_accounts,
            account_store::save_accounts,
            automation_store::load_automation_settings,
            automation_store::save_automation_settings,
            automation_store::get_api_token,
            automation_store::regenerate_api_token,
            automation_store::get_quarantine_list,
            automation_store::release_account_quarantine,
            automation_store::get_warmup_list,
            automation_store::set_account_warmup,
            automation_store::get_credits_list,
            automation_store::get_vids_usage_list,
            automation_store::save_batch_script,
            automation_store::save_vids_batch_script,
            service_store::load_services, // <--- Tambahkan baris ini
            service_store::save_services  // <--- Tambahkan baris ini
        ])
        .run(tauri::generate_context!())
        .expect("error while running VGenMulti");
}
