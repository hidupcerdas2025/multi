// ============================================================
// API Server lokal (Tahap 1) — AkariuMulti
//
// Server HTTP kecil berbasis tiny_http, jalan di thread std
// terpisah, HANYA mendengarkan di 127.0.0.1:8765 (tidak pernah
// 0.0.0.0). Akses dari perangkat lain hanya lewat Tailscale.
//
// Endpoint Tahap 1:
//   GET  /health               -> tanpa token
//   GET  /accounts             -> wajib token
//   POST /accounts/{id}/open   -> wajib token + lisensi aktif
//   POST /accounts/{id}/eval   -> wajib token + lisensi aktif (Tahap 2)
//
// Semua endpoint selain /health wajib header:
//   Authorization: Bearer <token>
// Token dibuat sekali dan disimpan di AppLocalData/api-token.txt
// ============================================================

use std::sync::mpsc;
use std::time::Duration;

use tauri::path::BaseDirectory;
use tauri::{AppHandle, Manager, Runtime};

use crate::account_store;
use crate::license_store;
use crate::webview_manager;

const BIND_ADDR: &str = "127.0.0.1:8765";
const APP_VERSION: &str = "2.4.0";
const DEFAULT_ACCOUNT_URL: &str = "https://flow.google";

type ApiResponse = tiny_http::Response<std::io::Cursor<Vec<u8>>>;

fn json_response(status: u16, body: serde_json::Value) -> ApiResponse {
    let payload = body.to_string().into_bytes();
    let header = tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..])
        .expect("static header must be valid");
    tiny_http::Response::from_data(payload)
        .with_status_code(status)
        .with_header(header)
}

fn error_response(status: u16, error: &str) -> ApiResponse {
    json_response(status, serde_json::json!({ "error": error }))
}

/// Muat token dari AppLocalData/api-token.txt.
/// Jika file belum ada / kosong, buat token uuid baru dan tulis ke file.
fn load_or_create_token<R: Runtime>(app: &AppHandle<R>) -> Result<String, String> {
    let file = app
        .path()
        .resolve("api-token.txt", BaseDirectory::AppLocalData)
        .map_err(|e| e.to_string())?;
    if let Ok(existing) = std::fs::read_to_string(&file) {
        let trimmed = existing.trim().to_string();
        if !trimmed.is_empty() {
            return Ok(trimmed);
        }
    }
    let token = uuid::Uuid::new_v4().to_string();
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&file, &token).map_err(|e| e.to_string())?;
    Ok(token)
}

fn is_licensed(app: &AppHandle) -> bool {
    license_store::get_license_state(app.clone())
        .unwrap_or(None)
        .is_some()
}

fn is_authorized(request: &tiny_http::Request, token: &str) -> bool {
    let expected = format!("Bearer {token}");
    request.headers().iter().any(|header| {
        header.field.as_str().as_bytes().eq_ignore_ascii_case(b"Authorization")
            && header.value.as_str() == expected
    })
}

/// Menjalankan pembukaan WebView di main thread (pola yang sama dengan
/// run_on_ui_thread di lib.rs, tapi versi sinkron untuk thread server ini).
fn open_account_on_main_thread(
    app: &AppHandle,
    account_id: String,
    url: String,
) -> Result<(), String> {
    let (sender, receiver) = mpsc::sync_channel::<Result<(), String>>(1);
    let operation_app = app.clone();
    app.run_on_main_thread(move || {
        let result = webview_manager::open_default_bounds(&operation_app, account_id, url);
        let _ = sender.send(result);
    })
    .map_err(|e| e.to_string())?;
    receiver
        .recv_timeout(Duration::from_secs(30))
        .map_err(|_| "WebView operation timed out".to_string())?
}

/// Menjalankan eval JavaScript di WebView akun pada main thread
/// (pola channel yang sama dengan open_account_on_main_thread).
fn eval_on_main_thread(
    app: &AppHandle,
    account_id: String,
    script: String,
) -> Result<(), String> {
    let (sender, receiver) = mpsc::sync_channel::<Result<(), String>>(1);
    let operation_app = app.clone();
    app.run_on_main_thread(move || {
        let result = webview_manager::eval_js(&operation_app, account_id, script);
        let _ = sender.send(result);
    })
    .map_err(|e| e.to_string())?;
    receiver
        .recv_timeout(Duration::from_secs(30))
        .map_err(|_| "WebView operation timed out".to_string())?
}

fn handle_request(app: &AppHandle, token: &str, request: &mut tiny_http::Request) -> ApiResponse {
    let method = request.method().clone();
    let raw_url = request.url().to_string();
    let path = raw_url.split('?').next().unwrap_or("/").to_string();

    // Body POST dibaca sampai habis agar koneksi tidak menggantung,
    // dan disimpan karena endpoint eval (Tahap 2) membutuhkannya.
    let mut body = String::new();
    if method == tiny_http::Method::Post {
        let _ = request.as_reader().read_to_string(&mut body);
    }

    // Satu-satunya endpoint tanpa token.
    if method == tiny_http::Method::Get && path == "/health" {
        return json_response(
            200,
            serde_json::json!({
                "status": "ok",
                "version": APP_VERSION,
                "active_account": webview_manager::active_account_id(app),
                "licensed": is_licensed(app),
            }),
        );
    }

    if !is_authorized(request, token) {
        return error_response(401, "unauthorized");
    }

    if method == tiny_http::Method::Get && path == "/accounts" {
        return match account_store::load_accounts_vec(app) {
            Ok(accounts) => match serde_json::to_value(&accounts) {
                Ok(value) => json_response(200, serde_json::json!({ "accounts": value })),
                Err(error) => error_response(500, &error.to_string()),
            },
            Err(error) => error_response(500, &error),
        };
    }

    if method == tiny_http::Method::Post
        && path.starts_with("/accounts/")
        && path.ends_with("/open")
    {
        let account_id = path
            .trim_start_matches("/accounts/")
            .trim_end_matches("/open")
            .to_string();
        if account_id.is_empty() || account_id.contains('/') {
            return error_response(404, "account_not_found");
        }
        // Cek lisensi yang sama persis dengan command open_google_flow.
        if !is_licensed(app) {
            return error_response(403, "license_inactive");
        }
        let accounts = match account_store::load_accounts_vec(app) {
            Ok(accounts) => accounts,
            Err(error) => return error_response(500, &error),
        };
        let account = match accounts.iter().find(|a| a.id == account_id) {
            Some(account) => account,
            None => return error_response(404, "account_not_found"),
        };
        let url = account
            .url
            .clone()
            .filter(|u| !u.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_ACCOUNT_URL.to_string());
        return match open_account_on_main_thread(app, account_id.clone(), url) {
            Ok(()) => json_response(
                200,
                serde_json::json!({ "status": "opened", "account_id": account_id }),
            ),
            Err(error) => error_response(500, &error),
        };
    }

    if method == tiny_http::Method::Post
        && path.starts_with("/accounts/")
        && path.ends_with("/eval")
    {
        let account_id = path
            .trim_start_matches("/accounts/")
            .trim_end_matches("/eval")
            .to_string();
        if account_id.is_empty() || account_id.contains('/') {
            return error_response(404, "account_not_found");
        }
        // Cek lisensi yang sama persis dengan endpoint open.
        if !is_licensed(app) {
            return error_response(403, "license_inactive");
        }
        // Body wajib JSON berisi field "script" (string, tidak kosong).
        let parsed: serde_json::Value = match serde_json::from_str(&body) {
            Ok(value) => value,
            Err(_) => return error_response(400, "invalid_json"),
        };
        let script = match parsed.get("script").and_then(|value| value.as_str()) {
            Some(script) if !script.trim().is_empty() => script.to_string(),
            _ => return error_response(400, "script_required"),
        };
        return match eval_on_main_thread(app, account_id.clone(), script) {
            Ok(()) => json_response(
                200,
                serde_json::json!({ "status": "evaluated", "account_id": account_id }),
            ),
            Err(error) => error_response(500, &error),
        };
    }

    error_response(404, "not_found")
}

/// Titik masuk: dipanggil sekali dari .setup() di lib.rs.
pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        let token = match load_or_create_token(&app) {
            Ok(token) => token,
            Err(error) => {
                eprintln!("[akariumulti-api] failed to load/create API token: {error}");
                return;
            }
        };
        let server = match tiny_http::Server::http(BIND_ADDR) {
            Ok(server) => server,
            Err(error) => {
                eprintln!("[akariumulti-api] failed to bind {BIND_ADDR}: {error:?}");
                return;
            }
        };
        eprintln!("[akariumulti-api] listening on http://{BIND_ADDR}");
        for mut request in server.incoming_requests() {
            let response = handle_request(&app, &token, &mut request);
            let _ = request.respond(response);
        }
    });
}
