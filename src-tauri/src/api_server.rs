// ============================================================
// API Server lokal (Tahap 1) — AkariuMulti
//
// Server HTTP kecil berbasis tiny_http, jalan di thread std
// terpisah. Bawaan: HANYA mendengarkan di 127.0.0.1:8765. Bila
// toggle Tailscale di panel Otomasi AI aktif (tailscale_enabled),
// server mendengarkan di semua antarmuka (0.0.0.0:8765) agar bisa
// dijangkau lewat jaringan Tailscale pemilik; token tetap wajib
// di semua endpoint selain /health pada kedua mode. Perubahan
// toggle berlaku sesudah aplikasi dimulai ulang.
//
// Endpoint Tahap 1:
//   GET  /health               -> tanpa token
//   GET  /accounts             -> wajib token
//   POST /accounts/{id}/open   -> wajib token + lisensi aktif
//   POST /accounts/{id}/eval   -> wajib token + lisensi aktif (Tahap 2)
//   POST /accounts/{id}/click  -> wajib token + lisensi aktif (klik terpercaya via CDP)
//   POST /jobs                 -> wajib token + lisensi aktif (Tahap 3)
//   GET  /jobs                 -> wajib token (Tahap 3)
//   GET  /jobs/{id}            -> wajib token (Tahap 3)
//   POST /jobs/{id}/cancel     -> wajib token + lisensi aktif (Tahap 3)
//
// Semua endpoint selain /health wajib header:
//   Authorization: Bearer <token>
// Token dibuat sekali dan disimpan di AppLocalData/api-token.txt
// ============================================================

use std::sync::mpsc;
use std::time::Duration;

use tauri::path::BaseDirectory;
use tauri::{AppHandle, Manager, Runtime};

use base64::Engine as _;

use crate::account_store;
use crate::jobs;
use crate::license_store;
use crate::webview_manager;

const BIND_ADDR: &str = "127.0.0.1:8765";
const BIND_ADDR_ALL: &str = "0.0.0.0:8765";
const APP_VERSION: &str = "2.4.0";
const DEFAULT_ACCOUNT_URL: &str = "https://flow.google";

type ApiResponse = tiny_http::Response<std::io::Cursor<Vec<u8>>>;

fn json_response(status: u16, body: serde_json::Value) -> ApiResponse {
    let payload = body.to_string().into_bytes();
    let header = tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..])
        .expect("static header must be valid");
    // CORS: flow_script.js berjalan di origin https://flow.google.com dan
    // perlu memanggil API ini (endpoint klik terpercaya). Tanpa header ini
    // browser memblokir fetch dari halaman.
    let cors_origin = tiny_http::Header::from_bytes(
        &b"Access-Control-Allow-Origin"[..],
        &b"*"[..],
    )
    .expect("static header must be valid");
    let cors_headers = tiny_http::Header::from_bytes(
        &b"Access-Control-Allow-Headers"[..],
        &b"Authorization, Content-Type"[..],
    )
    .expect("static header must be valid");
    tiny_http::Response::from_data(payload)
        .with_status_code(status)
        .with_header(header)
        .with_header(cors_origin)
        .with_header(cors_headers)
}

/// Jawaban untuk preflight CORS (OPTIONS) dari fetch halaman web.
fn cors_preflight_response() -> ApiResponse {
    let mut response =
        tiny_http::Response::from_data(Vec::<u8>::new()).with_status_code(204);
    for (name, value) in [
        ("Access-Control-Allow-Origin", "*"),
        ("Access-Control-Allow-Methods", "GET, POST, OPTIONS"),
        ("Access-Control-Allow-Headers", "Authorization, Content-Type"),
        ("Access-Control-Allow-Private-Network", "true"),
        ("Access-Control-Max-Age", "600"),
    ] {
        if let Ok(header) =
            tiny_http::Header::from_bytes(name.as_bytes(), value.as_bytes())
        {
            response.add_header(header);
        }
    }
    response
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

/// Baca token API yang sudah ada (tanpa membuat baru). Dipakai jobs.rs
/// untuk menyisipkan token ke window.__akariuJob, agar flow_script.js
/// di dalam halaman bisa memanggil endpoint klik terpercaya.
pub fn read_token<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    let file = app
        .path()
        .resolve("api-token.txt", BaseDirectory::AppLocalData)
        .ok()?;
    let text = std::fs::read_to_string(&file).ok()?;
    let trimmed = text.trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

fn is_licensed(app: &AppHandle) -> bool {
    license_store::get_license_state(app.clone())
        .unwrap_or(None)
        .is_some()
}

fn automation_unlocked(app: &AppHandle) -> bool {
    license_store::automation_unlocked(app)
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

/// Menjalankan klik terpercaya (CDP) di WebView akun pada main thread.
fn click_on_main_thread(
    app: &AppHandle,
    account_id: String,
    x: f64,
    y: f64,
) -> Result<(), String> {
    let (sender, receiver) = mpsc::sync_channel::<Result<(), String>>(1);
    let operation_app = app.clone();
    app.run_on_main_thread(move || {
        let result = webview_manager::trusted_click(&operation_app, account_id, x, y);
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

    // Preflight CORS dari fetch halaman web — tanpa token (browser tidak
    // mengirim Authorization pada preflight).
    if method == tiny_http::Method::Options {
        return cors_preflight_response();
    }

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
                "automation_unlocked": automation_unlocked(app),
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
        if !automation_unlocked(app) {
            return error_response(403, "automation_locked_trial");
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
        if !automation_unlocked(app) {
            return error_response(403, "automation_locked_trial");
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

    if method == tiny_http::Method::Post
        && path.starts_with("/accounts/")
        && path.ends_with("/click")
    {
        let account_id = path
            .trim_start_matches("/accounts/")
            .trim_end_matches("/click")
            .to_string();
        if account_id.is_empty() || account_id.contains('/') {
            return error_response(404, "account_not_found");
        }
        // Cek lisensi yang sama persis dengan endpoint open/eval.
        if !is_licensed(app) {
            return error_response(403, "license_inactive");
        }
        if !automation_unlocked(app) {
            return error_response(403, "automation_locked_trial");
        }
        // Body wajib JSON berisi x dan y (angka, piksel CSS viewport).
        let parsed: serde_json::Value = match serde_json::from_str(&body) {
            Ok(value) => value,
            Err(_) => return error_response(400, "invalid_json"),
        };
        let x = parsed.get("x").and_then(|value| value.as_f64());
        let y = parsed.get("y").and_then(|value| value.as_f64());
        let (x, y) = match (x, y) {
            (Some(x), Some(y)) => (x, y),
            _ => return error_response(400, "click_invalid"),
        };
        return match click_on_main_thread(app, account_id.clone(), x, y) {
            Ok(()) => json_response(
                200,
                serde_json::json!({ "status": "clicked", "account_id": account_id }),
            ),
            Err(error) => error_response(500, &error),
        };
    }

    // Laporan peringatan akun dari flow_script.js (Tahap 5 bagian
    // 2b-3): skrip mendeteksi teks peringatan Flow sesudah generate
    // dan melapor ke sini; akun langsung dikarantina agar job
    // berikutnya untuk akun itu ditolak worker sampai user melepas.
    if method == tiny_http::Method::Post
        && path.starts_with("/accounts/")
        && path.ends_with("/report-warning")
    {
        let account_id = path
            .trim_start_matches("/accounts/")
            .trim_end_matches("/report-warning")
            .to_string();
        if account_id.is_empty() || account_id.contains('/') {
            return error_response(404, "account_not_found");
        }
        if !is_licensed(app) {
            return error_response(403, "license_inactive");
        }
        if !automation_unlocked(app) {
            return error_response(403, "automation_locked_trial");
        }
        let parsed: serde_json::Value =
            serde_json::from_str(&body).unwrap_or(serde_json::json!({}));
        let reason = parsed
            .get("reason")
            .and_then(|value| value.as_str())
            .unwrap_or("account_warned")
            .to_string();
        let detail = parsed
            .get("detail")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        crate::automation_store::quarantine_account(app, &account_id, &reason, &detail);
        eprintln!("[akariumulti-api] account {account_id} quarantined: {reason} {detail}");
        return json_response(
            200,
            serde_json::json!({ "status": "quarantined", "account_id": account_id }),
        );
    }

    // Laporan kredit dari flow_script.js v2.17 (fitur baca kredit
    // 2026-11-28): skrip membaca biaya per generate dari label
    // flow-credit-cost-label dan saldo dari panel akun Flow, lalu
    // melapor ke sini. Body: { job_id, cost, balance, refresh } —
    // field null/kosong tidak menimpa catatan lama (laporan akhir
    // job hanya membawa saldo terbaru).
    if method == tiny_http::Method::Post
        && path.starts_with("/accounts/")
        && path.ends_with("/report-credits")
    {
        let account_id = path
            .trim_start_matches("/accounts/")
            .trim_end_matches("/report-credits")
            .to_string();
        if account_id.is_empty() || account_id.contains('/') {
            return error_response(404, "account_not_found");
        }
        if !is_licensed(app) {
            return error_response(403, "license_inactive");
        }
        if !automation_unlocked(app) {
            return error_response(403, "automation_locked_trial");
        }
        let parsed: serde_json::Value =
            serde_json::from_str(&body).unwrap_or(serde_json::json!({}));
        let remaining = parsed.get("balance").and_then(|value| value.as_i64());
        let last_cost = parsed.get("cost").and_then(|value| value.as_i64());
        let refresh = parsed
            .get("refresh")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        return match crate::automation_store::record_credits(
            app,
            &account_id,
            remaining,
            last_cost,
            &refresh,
        ) {
            Ok(()) => {
                eprintln!(
                    "[akariumulti-api] credits {account_id}: sisa={remaining:?} biaya={last_cost:?} refresh={refresh}"
                );
                json_response(
                    200,
                    serde_json::json!({ "status": "recorded", "account_id": account_id }),
                )
            }
            Err(error) => error_response(500, &error),
        };
    }

    if method == tiny_http::Method::Post
        && path.starts_with("/accounts/")
        && path.ends_with("/report-complete")
    {
        // Sinyal selesai dari skrip halaman (flow_script v2.18):
        // menandai stage job page_done/page_failed. Worker pada mode
        // tunggu tuntas (setelan panel) menunggu tanda ini sebelum
        // membuka akun/job berikutnya.
        if !is_licensed(app) {
            return error_response(403, "license_inactive");
        }
        if !automation_unlocked(app) {
            return error_response(403, "automation_locked_trial");
        }
        let parsed: serde_json::Value = match serde_json::from_str(&body) {
            Ok(value) => value,
            Err(_) => return error_response(400, "invalid_json"),
        };
        let job_id = parsed
            .get("job_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let ok = parsed.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
        if job_id.is_empty() {
            return error_response(400, "job_invalid");
        }
        if jobs::mark_page_result(app, &job_id, ok) {
            return json_response(200, serde_json::json!({ "ok": true }));
        }
        return error_response(404, "job_not_found");
    }

    // Daftar catatan kredit terakhir per akun (fitur baca kredit).
    if method == tiny_http::Method::Get && path == "/credits" {
        let entries: Vec<serde_json::Value> = crate::automation_store::load_credits(app)
            .iter()
            .map(|entry| {
                serde_json::json!({
                    "account_id": entry.account_id,
                    "remaining": entry.remaining,
                    "last_cost": entry.last_cost,
                    "refresh": entry.refresh,
                    "at": entry.at,
                })
            })
            .collect();
        return json_response(200, serde_json::json!({ "credits": entries }));
    }

    // ---- Tahap 3: antrian job ----

    if method == tiny_http::Method::Post && path == "/jobs" {
        // Cek lisensi yang sama persis dengan endpoint open/eval.
        if !is_licensed(app) {
            return error_response(403, "license_inactive");
        }
        if !automation_unlocked(app) {
            return error_response(403, "automation_locked_trial");
        }
        let parsed: serde_json::Value = match serde_json::from_str(&body) {
            Ok(value) => value,
            Err(_) => return error_response(400, "invalid_json"),
        };
        let field = |key: &str| {
            parsed
                .get(key)
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string()
        };
        let mut account_id = field("account_id");
        // account_id kosong atau "auto" = pemilihan akun otomatis
        // oleh worker (2026-11-28): akun Flow dipilih saat giliran
        // job jalan, berdasar kesiapan (karantina/pemanasan/kuota)
        // dan sisa kredit tercatat — agen mana pun cukup tidak
        // menyebut akun untuk mendapat pemilihan cerdas ini.
        if account_id.trim().is_empty() || account_id.trim().eq_ignore_ascii_case("auto") {
            account_id = "auto".to_string();
        }
        let mode = field("mode");
        let mut model = field("model");
        let mut aspect_ratio = field("aspect_ratio");
        let prompt = field("prompt");
        let mut download_resolution = field("download_resolution");
        let mut resolution = field("resolution");
        let mut duration = parsed
            .get("duration")
            .and_then(|value| value.as_u64())
            .unwrap_or(0) as u32;
        let mut count = parsed
            .get("count")
            .and_then(|value| value.as_u64())
            .unwrap_or(0) as u32;
        if mode.trim().is_empty() || prompt.trim().is_empty() {
            return error_response(400, "job_invalid");
        }
        // Default dari setelan otomasi (Tahap 5 bagian 2b-1): kolom
        // yang tidak disebut job diisi dari panel "Otomasi AI" sesuai
        // mode (gambar/video). Nilai yang disebut job selalu menang.
        {
            let settings = crate::automation_store::load_settings(app);
            let is_video = mode.contains("video");
            if model.trim().is_empty() {
                model = if is_video {
                    settings.vid_model.clone()
                } else {
                    settings.img_model.clone()
                };
            }
            if aspect_ratio.trim().is_empty() {
                aspect_ratio = if is_video {
                    settings.vid_ratio.clone()
                } else {
                    settings.img_ratio.clone()
                };
            }
            if download_resolution.trim().is_empty() {
                download_resolution = if is_video {
                    settings.vid_download_resolution.clone()
                } else {
                    settings.img_download_resolution.clone()
                };
            }
            if is_video && resolution.trim().is_empty() {
                resolution = settings.vid_resolution.clone();
            }
            if is_video && duration == 0 {
                duration = settings.vid_duration;
            }
            if count == 0 {
                count = if is_video {
                    settings.vid_count
                } else {
                    settings.img_count
                };
            }
        }
        let accounts = match account_store::load_accounts_vec(app) {
            Ok(accounts) => accounts,
            Err(error) => return error_response(500, &error),
        };
        if account_id != "auto" && !accounts.iter().any(|a| a.id == account_id) {
            return error_response(404, "account_not_found");
        }
        let mut files: Vec<(String, Vec<u8>)> = Vec::new();
        if let Some(items) = parsed.get("files").and_then(|value| value.as_array()) {
            for item in items {
                let raw_name = item
                    .get("name")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                let safe_name = match std::path::Path::new(raw_name)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .filter(|name| !name.is_empty())
                {
                    Some(name) => name.to_string(),
                    None => return error_response(400, "job_invalid"),
                };
                let data_base64 = item
                    .get("data_base64")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                let bytes = match base64::engine::general_purpose::STANDARD.decode(data_base64) {
                    Ok(bytes) => bytes,
                    Err(_) => return error_response(400, "invalid_base64"),
                };
                files.push((safe_name, bytes));
            }
        }
        return match jobs::create_job(app, account_id, mode, model, aspect_ratio, prompt, download_resolution, resolution, duration, count, files) {
            Ok(job) => json_response(
                201,
                serde_json::json!({ "job_id": job.id, "status": "queued" }),
            ),
            Err(error) => error_response(500, &error),
        };
    }

    if method == tiny_http::Method::Get && path == "/jobs" {
        let summaries: Vec<serde_json::Value> = jobs::list_jobs(app)
            .iter()
            .map(|job| {
                serde_json::json!({
                    "id": job.id,
                    "account_id": job.account_id,
                    "mode": job.mode,
                    "status": job.status,
                    "stage": job.stage,
                    "created_at": job.created_at,
                })
            })
            .collect();
        return json_response(200, serde_json::json!({ "jobs": summaries }));
    }

    if method == tiny_http::Method::Post
        && path.starts_with("/jobs/")
        && path.ends_with("/cancel")
    {
        let job_id = path
            .trim_start_matches("/jobs/")
            .trim_end_matches("/cancel")
            .to_string();
        if job_id.is_empty() || job_id.contains('/') {
            return error_response(404, "job_not_found");
        }
        if !is_licensed(app) {
            return error_response(403, "license_inactive");
        }
        if !automation_unlocked(app) {
            return error_response(403, "automation_locked_trial");
        }
        return match jobs::cancel_job(app, &job_id) {
            Ok(job) => json_response(
                200,
                serde_json::json!({ "status": "cancelled", "job_id": job.id }),
            ),
            Err(error) if error == "job_not_found" => error_response(404, "job_not_found"),
            Err(_) => error_response(409, "job_not_cancellable"),
        };
    }

    if method == tiny_http::Method::Get && path.starts_with("/jobs/") {
        let job_id = path.trim_start_matches("/jobs/").to_string();
        if job_id.is_empty() || job_id.contains('/') {
            return error_response(404, "job_not_found");
        }
        return match jobs::load_job(app, &job_id) {
            Some(job) => match serde_json::to_value(&job) {
                Ok(value) => json_response(200, value),
                Err(error) => error_response(500, &error.to_string()),
            },
            None => error_response(404, "job_not_found"),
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
        // Mode Tailscale dibaca sekali saat mulai dari setelan panel:
        // aktif = dengarkan di semua antarmuka agar alamat Tailscale
        // mesin ini bisa menjangkau API (token tetap wajib).
        let tailscale_on = crate::automation_store::load_settings(&app).tailscale_enabled;
        let bind_addr = if tailscale_on { BIND_ADDR_ALL } else { BIND_ADDR };
        let server = match tiny_http::Server::http(bind_addr) {
            Ok(server) => server,
            Err(error) => {
                eprintln!("[akariumulti-api] failed to bind {bind_addr}: {error:?}");
                return;
            }
        };
        eprintln!("[akariumulti-api] listening on http://{bind_addr} (tailscale={tailscale_on})");
        for mut request in server.incoming_requests() {
            // Token dibaca ulang dari file pada setiap request agar
            // regenerasi token dari panel UI (automation_store)
            // berlaku seketika tanpa restart aplikasi.
            let current_token = read_token(&app).unwrap_or_else(|| token.clone());
            let response = handle_request(&app, &current_token, &mut request);
            let _ = request.respond(response);
        }
    });
}
