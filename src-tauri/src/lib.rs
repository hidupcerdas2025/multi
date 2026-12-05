use std::time::Duration;
use tauri::Manager;

mod account_store;
mod service_store;
mod license_store;
mod webview_manager;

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
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            // Validasi ulang berkala tiap 6 jam selama aplikasi
            // berjalan: menutup celah trial yang diperpanjang
            // dengan tidak pernah menutup aplikasi. Hasil tidak
            // valid menghapus state (perilaku validate_license);
            // kegagalan jaringan diabaikan — gerbang kesegaran
            // 48 jam di license_store yang menjadi penegaknya.
            let handle = app.handle().clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_secs(6 * 3600));
                let h = handle.clone();
                let _ = tauri::async_runtime::block_on(
                    license_store::validate_license(h),
                );
            });
            Ok(())
        })
        .manage(webview_manager::WebviewManager::default())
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
            service_store::load_services, // <--- Tambahkan baris ini
            service_store::save_services  // <--- Tambahkan baris ini
        ])
        .run(tauri::generate_context!())
        .expect("error while running VGenMulti");
}
