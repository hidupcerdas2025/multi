// ============================================================
// Antrian Job (Tahap 3) — AkariuMulti
//
// Job adalah satu perintah generate untuk Flow: {account_id,
// mode, model, aspect_ratio, prompt, files}. Job disimpan
// sebagai file JSON di AppLocalData/flow-jobs/<id>.json, dan
// file inputnya di AppLocalData/flow-jobs/<id>/input/<nama>.
//
// Worker (start_worker) memproses job "queued" SATU PER SATU
// secara sekuensial (WebView cuma bisa aktif satu akun):
//   1. buka akun job di WebView (jalur main thread, cek lisensi)
//   2. tunggu halaman Flow termuat
//   3. suntik skrip: window.__akariuJob = <parameter job>,
//      diikuti skrip otomasi Flow (timpaan AppLocalData bila ada,
//      kalau tidak versi tertanam di binary — Tahap 5).
//
// CATATAN TAHAP 4/5: skrip Flow (upload -> prompt -> generate ->
// download) membaca window.__akariuJob. Sejak Tahap 5 skrip itu
// ditanam di binary (include_str!) sehingga user tidak perlu
// menyalin file; AppLocalData hanya timpaan darurat.
// ============================================================

use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use tauri::path::BaseDirectory;
use tauri::{AppHandle, Manager, Runtime};

use crate::account_store;
use crate::license_store;
use crate::webview_manager;

const DEFAULT_ACCOUNT_URL: &str = "https://flow.google";

/// Skrip otomasi Flow yang DITANAM di binary (Tahap 5): file
/// flow_script.js di folder src yang sama dengan file ini ikut
/// dikompilasi ke aplikasi, jadi otomasi jalan tanpa user menyalin
/// file apa pun. File flow_script.js di AppLocalData tetap didukung
/// sebagai TIMPAAN (override darurat/pengembangan) — bila ada dan
/// tidak kosong, isinya yang dipakai menggantikan versi tertanam.
const EMBEDDED_FLOW_SCRIPT: &str = include_str!("flow_script.js");

/// Semua tulis file job melewati satu lock global ini agar
/// thread API dan thread worker tidak saling menimpa file.
static JOB_LOCK: Mutex<()> = Mutex::new(());

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Job {
    pub id: String,
    pub account_id: String,
    /// "text_to_image" | "image_to_image" | "text_to_video" |
    /// "frames_to_video" | "assets_to_video" (diterima apa adanya).
    pub mode: String,
    pub model: String,
    pub aspect_ratio: String,
    pub prompt: String,
    /// Pilihan submenu Download yang diunduh skrip ("Ukuran asli" |
    /// "720p Resolusi ditingkatkan" | "270p GIF Animasi").
    /// #[serde(default)] agar file job lama (tanpa field ini) tetap bisa di-load.
    #[serde(default)]
    pub download_resolution: String,
    /// Resolusi generate video ("360p" | "720p"); kosong = ikuti panel.
    #[serde(default)]
    pub resolution: String,
    /// Nama berkas hasil pilihan pengirim (tanpa ekstensi, mis.
    /// nama folder bahan); kosong = nama bawaan driver
    /// (vids-<8 id job>.mp4). Disanitasi di create_job.
    #[serde(default)]
    pub result_name: String,
    /// Durasi video dalam detik (4 | 6 | 8 | 10); 0 = ikuti panel.
    #[serde(default)]
    pub duration: u32,
    /// Jumlah hasil (1–4); 0 = ikuti panel.
    #[serde(default)]
    pub count: u32,
    /// Nama file input (isi file ada di flow-jobs/<id>/input/).
    pub files: Vec<String>,
    /// "queued" | "running" | "done" | "failed" | "cancelled"
    pub status: String,
    /// Keterangan tahap terakhir yang dicapai worker.
    pub stage: String,
    pub error: Option<String>,
    pub created_at: u64,
    pub updated_at: u64,
}

fn validate_job_id(job_id: &str) -> Result<(), String> {
    if job_id.is_empty()
        || job_id.len() > 128
        || !job_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("invalid job id".to_string());
    }
    Ok(())
}

/// Bersihkan nama hasil pilihan pengirim: buang karakter
/// terlarang Windows dan pemisah path, potong 120 karakter.
/// Hasil kosong berarti pemanggil tidak meminta nama khusus.
fn sanitize_result_name(raw: &str) -> String {
    let mut out: String = raw
        .trim()
        .chars()
        .filter(|c| {
            !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
                && !c.is_control()
        })
        .collect();
    while out.ends_with(' ') || out.ends_with('.') {
        out.pop();
    }
    if out.chars().count() > 120 {
        out = out.chars().take(120).collect();
    }
    out.trim().to_string()
}

pub fn jobs_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path()
        .resolve("flow-jobs", BaseDirectory::AppLocalData)
        .map_err(|e| e.to_string())
}

fn job_file<R: Runtime>(app: &AppHandle<R>, job_id: &str) -> Result<PathBuf, String> {
    validate_job_id(job_id)?;
    Ok(jobs_dir(app)?.join(format!("{job_id}.json")))
}

/// Tulis file job TANPA lock — pemanggil wajib memegang JOB_LOCK.
fn write_job_file<R: Runtime>(app: &AppHandle<R>, job: &Job) -> Result<(), String> {
    let file = job_file(app, &job.id)?;
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let payload = serde_json::to_vec_pretty(job).map_err(|e| e.to_string())?;
    std::fs::write(&file, payload).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn save_job<R: Runtime>(app: &AppHandle<R>, job: &Job) -> Result<(), String> {
    let _guard = JOB_LOCK
        .lock()
        .map_err(|_| "job state unavailable".to_string())?;
    write_job_file(app, job)
}

pub fn load_job<R: Runtime>(app: &AppHandle<R>, id: &str) -> Option<Job> {
    let file = job_file(app, id).ok()?;
    let content = std::fs::read_to_string(&file).ok()?;
    serde_json::from_str::<Job>(&content).ok()
}

/// Semua job, urut created_at naik (paling tua dulu).
pub fn list_jobs<R: Runtime>(app: &AppHandle<R>) -> Vec<Job> {
    let dir = match jobs_dir(app) {
        Ok(dir) => dir,
        Err(_) => return Vec::new(),
    };
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(_) => return Vec::new(),
    };
    let mut jobs: Vec<Job> = entries
        .flatten()
        .filter(|entry| {
            entry
                .path()
                .extension()
                .map(|ext| ext == "json")
                .unwrap_or(false)
        })
        .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
        .filter_map(|content| serde_json::from_str::<Job>(&content).ok())
        .collect();
    jobs.sort_by_key(|job| job.created_at);
    jobs
}

pub fn create_job<R: Runtime>(
    app: &AppHandle<R>,
    account_id: String,
    mode: String,
    model: String,
    aspect_ratio: String,
    prompt: String,
    download_resolution: String,
    resolution: String,
    duration: u32,
    count: u32,
    result_name: String,
    files: Vec<(String, Vec<u8>)>,
) -> Result<Job, String> {
    let _guard = JOB_LOCK
        .lock()
        .map_err(|_| "job state unavailable".to_string())?;
    // Gerbang mesin per mode (2026-12-04): job Vids hanya untuk
    // akun bersih dan maks 3 berkas; job Flow tidak boleh masuk
    // akun bersih (kedua mesin tidak bisa bertukar halaman).
    if mode == "vids_clip" {
        if files.len() > 3 {
            return Err("vids_files_max".to_string());
        }
        if account_id != "auto" {
            let accounts = account_store::load_accounts_vec(app)?;
            let account = accounts
                .iter()
                .find(|a| a.id == account_id)
                .ok_or_else(|| "account_not_found".to_string())?;
            let url = account.url.clone().unwrap_or_default();
            if !crate::clean_webview::is_clean_account(app, &account_id, &url) {
                return Err("vids_wrong_account".to_string());
            }
        }
    } else if account_id != "auto" {
        let accounts = account_store::load_accounts_vec(app)?;
        if let Some(account) = accounts.iter().find(|a| a.id == account_id) {
            let url = account.url.clone().unwrap_or_default();
            if crate::clean_webview::is_clean_account(app, &account_id, &url) {
                return Err("flow_wrong_account".to_string());
            }
        }
    }
    let id = uuid::Uuid::new_v4().to_string();
    let dir = jobs_dir(app)?;
    let input_dir = dir.join(&id).join("input");
    let mut names: Vec<String> = Vec::new();
    if !files.is_empty() {
        std::fs::create_dir_all(&input_dir).map_err(|e| e.to_string())?;
        for (name, bytes) in &files {
            // Sanitasi nama file: hanya komponen nama terakhir.
            let safe_name = std::path::Path::new(name)
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|n| !n.is_empty())
                .ok_or_else(|| "invalid file name".to_string())?;
            std::fs::write(input_dir.join(safe_name), bytes).map_err(|e| e.to_string())?;
            names.push(safe_name.to_string());
        }
    }
    let timestamp = now_unix();
    let result_name = sanitize_result_name(&result_name);
    let job = Job {
        id,
        account_id,
        mode,
        model,
        aspect_ratio,
        prompt,
        download_resolution,
        resolution,
        result_name,
        duration,
        count,
        files: names,
        status: "queued".to_string(),
        stage: "queued".to_string(),
        error: None,
        created_at: timestamp,
        updated_at: timestamp,
    };
    write_job_file(app, &job)?;
    Ok(job)
}

/// Hanya job "queued" yang bisa dibatalkan. Job tidak ditemukan
/// -> Err("job_not_found"); status lain -> Err("job_not_cancellable").
pub fn cancel_job<R: Runtime>(app: &AppHandle<R>, id: &str) -> Result<Job, String> {
    let _guard = JOB_LOCK
        .lock()
        .map_err(|_| "job state unavailable".to_string())?;
    let mut job = load_job(app, id).ok_or_else(|| "job_not_found".to_string())?;
    if job.status != "queued" {
        return Err("job_not_cancellable".to_string());
    }
    job.status = "cancelled".to_string();
    job.stage = "cancelled".to_string();
    job.updated_at = now_unix();
    write_job_file(app, &job)?;
    Ok(job)
}

// ============================================================
// Worker
// ============================================================

fn is_licensed(app: &AppHandle) -> bool {
    license_store::get_license_state(app.clone())
        .unwrap_or(None)
        .is_some()
}

/// Buka akun job di WebView lewat main thread — pola channel yang
/// sama persis dengan open_account_on_main_thread di api_server.rs
/// (cek lisensi + verifikasi akun ada dulu).
pub fn open_account_on_main_thread(app: &AppHandle, account_id: &str) -> Result<(), String> {
    if !is_licensed(app) {
        return Err("license_inactive".to_string());
    }
    let accounts = account_store::load_accounts_vec(app)?;
    let account = accounts
        .iter()
        .find(|a| a.id == account_id)
        .ok_or_else(|| "account_not_found".to_string())?;
    let url = account
        .url
        .clone()
        .filter(|u| !u.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_ACCOUNT_URL.to_string());
    let (sender, receiver) = mpsc::sync_channel::<Result<(), String>>(1);
    let operation_app = app.clone();
    let account_id_owned = account_id.to_string();
    app.run_on_main_thread(move || {
        let result = webview_manager::open_default_bounds(&operation_app, account_id_owned, url);
        let _ = sender.send(result);
    })
    .map_err(|e| e.to_string())?;
    receiver
        .recv_timeout(Duration::from_secs(30))
        .map_err(|_| "WebView operation timed out".to_string())?
}

/// Eval skrip di WebView akun lewat main thread (pola channel sama).
fn eval_on_main_thread(app: &AppHandle, account_id: String, script: String) -> Result<(), String> {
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

/// Susun skrip injeksi job: parameter job sebagai window.__akariuJob
/// (files berisi PATH ABSOLUT file input; files_data berisi nama +
/// isi base64 tiap file input, karena skrip Flow yang berjalan di
/// halaman tidak bisa membaca file lokal dari disk), lalu skrip
/// otomasi Flow: dari AppLocalData bila ada (timpaan), kalau tidak
/// versi tertanam di binary (EMBEDDED_FLOW_SCRIPT). Banner bawaan
/// hanya muncul bila keduanya kosong. File input yang gagal dibaca
/// dilewati saja.
fn build_job_script<R: Runtime>(app: &AppHandle<R>, job: &Job) -> Result<String, String> {
    let input_dir = jobs_dir(app)?.join(&job.id).join("input");
    let absolute_files: Vec<String> = job
        .files
        .iter()
        .map(|name| input_dir.join(name).to_string_lossy().to_string())
        .collect();
    let mut files_data: Vec<serde_json::Value> = Vec::new();
    for name in &job.files {
        if let Ok(bytes) = std::fs::read(input_dir.join(name)) {
            files_data.push(serde_json::json!({
                "name": name,
                "base64": base64::engine::general_purpose::STANDARD.encode(bytes),
            }));
        }
    }
    let params = serde_json::json!({
        "id": job.id,
        "account_id": job.account_id,
        "mode": job.mode,
        "model": job.model,
        "aspect_ratio": job.aspect_ratio,
        "prompt": job.prompt,
        "download_resolution": job.download_resolution,
        "resolution": job.resolution,
        "duration": job.duration,
        "count": job.count,
        "files": absolute_files,
        "files_data": files_data,
        // Agar flow_script.js bisa memanggil endpoint klik terpercaya
        // (tombol generate Flow menolak klik JavaScript sintetis).
        "api_base": "http://127.0.0.1:8765",
        "api_token": crate::api_server::read_token(app).unwrap_or_default(),
        // Setelan panel: unduh otomatis hasil (mati = hasil dibiarkan
        // di galeri untuk diunduh manual).
        "auto_download": crate::automation_store::load_settings(app).auto_download,
        // Setelan panel: simpan file log job ke folder hasil.
        "save_job_log": crate::automation_store::load_settings(app).save_job_log,
    });
    let mut script = format!("window.__akariuJob = {params};\n");
    let flow_script_path = app
        .path()
        .resolve("flow_script.js", BaseDirectory::AppLocalData)
        .map_err(|e| e.to_string())?;
    // Timpaan AppLocalData menang bila ada dan tidak kosong; selain
    // itu pakai skrip tertanam. Banner bawaan hanya bila keduanya
    // kosong (tidak terjadi pada build resmi — pengaman saja).
    let override_script = std::fs::read_to_string(&flow_script_path)
        .ok()
        .filter(|c| !c.trim().is_empty());
    let flow_script = override_script
        .unwrap_or_else(|| EMBEDDED_FLOW_SCRIPT.to_string());
    if flow_script.trim().is_empty() {
        let short_id: String = job.id.chars().take(8).collect();
        let label = format!("JOB {short_id} SIAP - {}", job.mode);
        let label_json =
            serde_json::to_string(&label).map_err(|e| e.to_string())?;
        script.push_str(&format!(
            "var d=document.createElement('div');d.textContent={label_json};d.style.cssText='position:fixed;top:0;left:0;right:0;z-index:999999;background:red;color:white;font-size:32px;text-align:center;padding:16px';document.body.appendChild(d);"
        ));
    } else {
        script.push_str(&flow_script);
    }
    Ok(script)
}

fn mark<R: Runtime>(app: &AppHandle<R>, job: &mut Job, status: &str, stage: &str, error: Option<String>) {
    job.status = status.to_string();
    job.stage = stage.to_string();
    job.error = error;
    job.updated_at = now_unix();
    let _ = save_job(app, job);
}

fn process_job(app: &AppHandle, job: &mut Job) {
    // Gerbang lisensi otomasi (2026-11-27): free trial tidak boleh
    // menjalankan job, walau job sempat tercipta sebelum gerbang ini.
    if !crate::license_store::automation_unlocked(app) {
        mark(
            app,
            job,
            "failed",
            "license",
            Some("automation_locked_trial".to_string()),
        );
        return;
    }
    // Mode Vids (2026-12-04): digerakkan driver Rust lewat
    // primitif akun bersih (bukan skrip halaman) — driver membuka
    // akunnya sendiri dan menandai stage vids_* selama berjalan.
    if job.mode == "vids_clip" {
        mark(app, job, "running", "vids_opening", None);
        match crate::vids_driver::run(app, job) {
            Ok(()) => mark(app, job, "done", "page_done", None),
            Err(code) => mark(app, job, "failed", "page_failed", Some(code)),
        }
        return;
    }
    // Cabang driver Flow (Tahap B, 2026-12-04): setelan panel
    // flow_engine = "driver" menjalankan job video lewat
    // flow_driver (primitif CDP tepercaya) alih-alih menyuntik
    // flow_script. Cakupan driver v1: assets_to_video dan
    // text_to_video; mode lain tetap lewat skrip di bawah.
    // Driver membuka akunnya sendiri dan menandai stage flow_*.
    if crate::automation_store::load_settings(app).flow_engine == "driver"
        && (job.mode == "assets_to_video" || job.mode == "text_to_video")
    {
        mark(app, job, "running", "flow_opening", None);
        match crate::flow_driver::run(app, job) {
            Ok(()) => mark(app, job, "done", "page_done", None),
            Err(code) => mark(app, job, "failed", "page_failed", Some(code)),
        }
        return;
    }

    // Tahap 1: buka akun job.
    mark(app, job, "running", "opening_account", None);
    if let Err(error) = open_account_on_main_thread(app, &job.account_id) {
        mark(app, job, "failed", "opening_account", Some(error));
        return;
    }
    // Beri waktu halaman Flow termuat sebelum skrip disuntik.
    std::thread::sleep(Duration::from_secs(3));
    // Potret folder hasil SEBELUM skrip jalan: dasar rename
    // hasil jalur skrip ke job.result_name sesudah page_done.
    let result_snapshot = snapshot_result_names(app);
    // Tahap 2: suntik skrip job.
    job.stage = "injecting_script".to_string();
    job.updated_at = now_unix();
    let _ = save_job(app, job);
    let script = match build_job_script(app, job) {
        Ok(script) => script,
        Err(error) => {
            mark(app, job, "failed", "injecting_script", Some(error));
            return;
        }
    };
    match eval_on_main_thread(app, job.account_id.clone(), script) {
        Ok(()) => mark(app, job, "done", "script_injected", None),
        Err(error) => {
            mark(app, job, "failed", "injecting_script", Some(error));
            return;
        }
    }
    // Mode tunggu tuntas (setelan panel, bawaan aktif): worker TIDAK
    // lanjut ke job/akun berikutnya sampai skrip halaman melaporkan
    // selesai lewat report-complete (stage page_done/page_failed).
    // Unduhan + bacaan panel akun butuh WebView akun itu tampil;
    // berpindah akun lebih dulu membuatnya tersendat (terbukti pada
    // uji sebaran 5 gambar 2026-11-28 malam). Batas 20 menit menjaga
    // antrean tidak terkunci bila skrip mati tanpa melapor.
    if crate::automation_store::load_settings(app).wait_for_completion {
        let deadline = std::time::Instant::now() + Duration::from_secs(20 * 60);
        loop {
            std::thread::sleep(Duration::from_secs(5));
            if let Some(fresh) = load_job(app, &job.id) {
                if fresh.stage == "page_done" || fresh.stage == "page_failed" {
                    *job = fresh;
                    break;
                }
            }
            if std::time::Instant::now() >= deadline {
                eprintln!(
                    "[akariumulti-jobs] wait_for_completion timeout: job {}",
                    job.id
                );
                break;
            }
        }
    }
    // Rename hasil jalur skrip ke nama pilihan pengirim
    // (job.result_name) - skrip halaman tidak bisa mengganti
    // nama berkas di disk. Hanya bila job tuntas (page_done).
    if job.stage == "page_done" {
        rename_script_results(app, job, &result_snapshot);
    }
}

/// Dicatat skrip halaman lewat POST /accounts/{id}/report-complete:
/// stage job menjadi page_done (skrip tuntas) atau page_failed
/// (skrip berhenti karena error). Status API tetap "done" (semantik
/// lama: suntik berhasil); stage inilah penanda tuntas sesungguhnya
/// yang ditunggu worker pada mode tunggu tuntas.
pub fn mark_page_result<R: Runtime>(app: &AppHandle<R>, job_id: &str, ok: bool) -> bool {
    match load_job(app, job_id) {
        Some(mut job) => {
            job.stage = if ok {
                "page_done".to_string()
            } else {
                "page_failed".to_string()
            };
            job.updated_at = now_unix();
            let _ = save_job(app, &job);
            true
        }
        None => false,
    }
}

/// Nama berkas media di folder hasil saat ini - dasar untuk
/// membedakan berkas baru hasil sebuah job dari yang lama.
fn snapshot_result_names<R: Runtime>(app: &AppHandle<R>) -> std::collections::HashSet<String> {
    let dir = crate::automation_store::downloads_dir(app);
    std::fs::read_dir(&dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| is_result_media(&e.path()))
                .map(|e| e.file_name().to_string_lossy().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Ekstensi berkas hasil yang dikenali untuk rename hasil.
fn is_result_media(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|x| x.to_str())
        .map(|x| {
            ["mp4", "png", "jpg", "jpeg", "webp", "gif"]
                .iter()
                .any(|k| x.eq_ignore_ascii_case(k))
        })
        .unwrap_or(false)
}

/// Rename berkas hasil BARU (muncul sesudah potret) di folder
/// hasil ke job.result_name, ekstensi dipertahankan; hasil
/// ke-2 dan seterusnya diberi akhiran -2, -3, ... menurut
/// urutan waktu berkas. Dipakai jalur skrip Flow: skrip
/// halaman tidak bisa mengganti nama berkas di disk, jadi
/// aplikasi melakukannya sesudah stage page_done. Tanpa
/// result_name, tidak ada yang diubah.
fn rename_script_results<R: Runtime>(
    app: &AppHandle<R>,
    job: &Job,
    before: &std::collections::HashSet<String>,
) {
    let custom = job.result_name.trim();
    if custom.is_empty() {
        return;
    }
    let dir = crate::automation_store::downloads_dir(app);
    let mut fresh: Vec<(std::time::SystemTime, std::path::PathBuf)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if before.contains(&name) || !is_result_media(&entry.path()) {
                continue;
            }
            let mtime = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
            fresh.push((mtime, entry.path()));
        }
    }
    fresh.sort_by_key(|(t, _)| *t);
    let mut ordinal = 0usize;
    for (_, path) in fresh {
        ordinal += 1;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_string();
        let stem = if ordinal <= 1 {
            custom.to_string()
        } else {
            format!("{custom}-{ordinal}")
        };
        let make = |stem: &str| {
            if ext.is_empty() {
                dir.join(stem)
            } else {
                dir.join(format!("{stem}.{ext}"))
            }
        };
        let mut target = make(&stem);
        let mut n = 2;
        while target.exists() {
            target = make(&format!("{stem}-{n}"));
            n += 1;
        }
        match std::fs::rename(&path, &target) {
            Ok(()) => eprintln!(
                "[akariumulti-jobs] nama hasil disesuaikan: {}",
                target.file_name().unwrap_or_default().to_string_lossy()
            ),
            Err(e) => eprintln!(
                "[akariumulti-jobs] PERINGATAN: gagal mengganti nama hasil ({e})"
            ),
        }
    }
}

/// Awal hari ini (waktu lokal) sebagai unix detik — batas hitung
/// kuota harian per akun (Tahap 5 bagian 2b-2).
fn start_of_today_unix() -> u64 {
    let today = chrono::Local::now().date_naive();
    match today.and_hms_opt(0, 0, 0) {
        Some(naive) => naive
            .and_local_timezone(chrono::Local)
            .single()
            .map(|dt| dt.timestamp().max(0) as u64)
            .unwrap_or(0),
        None => 0,
    }
}

/// Job yang "mengonsumsi" satu generate: skripnya sudah disuntik
/// ke halaman (atau job sedang berjalan).
fn job_consumed(job: &Job) -> bool {
    job.stage == "script_injected" || job.status == "done" || job.status == "running"
}

/// (jumlah job terpakai hari ini, waktu jalan terakhir) untuk akun.
fn account_usage_today(jobs: &[Job], account_id: &str) -> (u32, u64) {
    let start = start_of_today_unix();
    let mut count = 0u32;
    let mut last = 0u64;
    for job in jobs.iter().filter(|j| j.account_id == account_id) {
        if job_consumed(job) {
            last = last.max(job.updated_at);
            if job.updated_at >= start {
                count += 1;
            }
        }
    }
    (count, last)
}

/// Estimasi biaya kredit sebuah job, HANYA untuk pemilihan akun
/// otomatis (gerbang sesungguhnya tetap bacaan label langsung di
/// flow_script, yang menghentikan job bila biaya > saldo terbaca).
/// None = tarif tidak dikenal -> akun tidak disaring berdasar kredit.
/// Tarif Omni 1.2 Flash terukur live 2026-11-28 (akun gratis):
/// 360p = 1 kredit/dtk, 720p = 3 kredit/dtk. Veo per generation
/// (tabel resmi Google): Lite 10, Fast 20, Quality 100.
fn estimate_job_cost(job: &Job) -> Option<i64> {
    let count = if job.count == 0 { 1 } else { job.count } as i64;
    if !job.mode.contains("video") {
        return Some(0);
    }
    let dur = if job.duration == 0 { 8 } else { job.duration } as i64;
    let model = job.model.to_lowercase();
    let per_gen: i64 = if model.contains("omni 1.2") {
        // Konservatif: selain 360p eksplisit dianggap tarif 720p.
        let rate: i64 = if job.resolution.contains("360") { 1 } else { 3 };
        rate * dur
    } else if model.contains("lite") {
        10
    } else if model.contains("quality") {
        100
    } else if model.contains("fast") {
        20
    } else {
        return None;
    };
    Some(per_gen * count)
}

/// Kandidat akun untuk job berkode "auto", terurut paling layak
/// dulu (pemilihan akun cerdas 2026-11-28). Syarat: akun Flow (url
/// mengandung penanda Flow), tidak terkarantina, pemanasan siap,
/// kuota harian belum penuh. Bila biaya job bisa diestimasi, akun
/// yang sisa kredit TERCATAT-nya kurang dari estimasi disisihkan.
/// Urutan: sisa cukup (terbesar dulu) -> sisa belum diketahui.
fn auto_candidates(
    app: &AppHandle,
    all: &[Job],
    settings: &crate::automation_store::AutomationSettings,
    job: &Job,
) -> Vec<String> {
    let accounts = match account_store::load_accounts_vec(app) {
        Ok(accounts) => accounts,
        Err(_) => return Vec::new(),
    };
    let credits = crate::automation_store::load_credits(app);
    let est = estimate_job_cost(job);
    let mut known_ok: Vec<(i64, String)> = Vec::new();
    let mut unknown: Vec<String> = Vec::new();
    for account in accounts.iter() {
        let url = account.url.clone().unwrap_or_default().to_lowercase();
        if !(url.contains("flow.google") || url.contains("tools/flow")) {
            continue;
        }
        if crate::automation_store::is_quarantined(app, &account.id) {
            continue;
        }
        if let Some(status) = crate::automation_store::warmup_status(app, &account.id) {
            if status != "ready" {
                continue;
            }
        }
        let (used_today, _) = account_usage_today(all, &account.id);
        if settings.daily_cap > 0 && used_today >= settings.daily_cap {
            continue;
        }
        let remaining = credits
            .iter()
            .find(|c| c.account_id == account.id)
            .and_then(|c| c.remaining);
        match (est, remaining) {
            (Some(cost), Some(rem)) => {
                if rem >= cost {
                    known_ok.push((rem, account.id.clone()));
                }
            }
            (None, Some(rem)) => known_ok.push((rem, account.id.clone())),
            (_, None) => unknown.push(account.id.clone()),
        }
    }
    known_ok.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out: Vec<String> = known_ok.into_iter().map(|(_, id)| id).collect();
    out.extend(unknown);
    out
}

/// Kandidat akun untuk job vids_clip berkode "auto": akun
/// bersih yang belum kena pesan batas Vids hari ini dan belum
/// mencapai cap harian Vids, terurut pemakaian hari ini paling
/// sedikit dulu (sisa kuota terbesar).
fn vids_auto_candidates(
    app: &AppHandle,
    settings: &crate::automation_store::AutomationSettings,
) -> Vec<String> {
    let accounts = match account_store::load_accounts_vec(app) {
        Ok(accounts) => accounts,
        Err(_) => return Vec::new(),
    };
    let mut scored: Vec<(u32, String)> = Vec::new();
    for account in accounts.iter() {
        let url = account.url.clone().unwrap_or_default();
        if !crate::clean_webview::is_clean_account(app, &account.id, &url) {
            continue;
        }
        if crate::automation_store::is_quarantined(app, &account.id) {
            continue;
        }
        let (used, limit_hit) = crate::automation_store::vids_usage_today(app, &account.id);
        if limit_hit {
            continue;
        }
        if settings.vids_daily_cap > 0 && used >= settings.vids_daily_cap {
            continue;
        }
        scored.push((used, account.id.clone()));
    }
    scored.sort_by_key(|(used, _)| *used);
    scored.into_iter().map(|(_, id)| id).collect()
}

/// Angka acak dalam [min_s, max_s] dari jam sistem (cukup untuk
/// keperluan jeda; bukan untuk kriptografi).
fn jitter_in(min_s: u64, max_s: u64) -> u64 {
    if max_s <= min_s {
        return min_s;
    }
    let span = max_s - min_s + 1;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    min_s + (nanos % span)
}

/// Titik masuk: dipanggil sekali dari .setup() di lib.rs.
pub fn start_worker(app: AppHandle) {
    std::thread::spawn(move || {
        // Job yang tertinggal "running" saat aplikasi mati/restart
        // tidak akan pernah selesai -> tandai gagal.
        for mut job in list_jobs(&app) {
            if job.status == "running" {
                mark(
                    &app,
                    &mut job,
                    "failed",
                    "interrupted",
                    Some("interrupted_by_restart".to_string()),
                );
            }
        }
        eprintln!("[akariumulti-jobs] worker started");
        loop {
            // Pemilihan job sadar kebijakan (Tahap 5 bagian 2b-2/2b-3):
            // - akun terkarantina -> job gagal cepat (account_quarantined)
            // - kuota harian akun penuh -> job gagal (daily_cap_reached)
            // - jeda acak per akun belum lewat -> job dilewati dulu,
            //   job akun lain boleh jalan (rotasi tetap mengalir).
            // - job "auto": akun dipilihkan saat gilirannya dari
            //   kandidat Flow yang siap dan kreditnya cukup (sisa
            //   terbesar dulu); tanpa kandidat -> no_account_available.
            // Jeda diacak ulang pada tiap pindaian; secara statistik
            // waktu tunggu efektif tetap di dalam rentang setelan.
            let settings = crate::automation_store::load_settings(&app);
            let all = list_jobs(&app);
            let now = now_unix();
            let mut picked: Option<Job> = None;
            for mut job in all
                .iter()
                .filter(|job| job.status == "queued")
                .cloned()
            {
                // Pemilihan akun otomatis (2026-11-28): selesaikan
                // kode "auto" menjadi akun konkret SEBELUM cek
                // kebijakan biasa. Dipilih ulang tiap pindaian karena
                // saldo berubah antar waktu; penugasan disimpan hanya
                // saat job benar-benar terpilih jalan.
                let is_vids = job.mode == "vids_clip";
                let mut auto_resolved = false;
                if is_vids && job.account_id == "auto" {
                    let candidates = vids_auto_candidates(&app, &settings);
                    if candidates.is_empty() {
                        mark(
                            &app,
                            &mut job,
                            "failed",
                            "auto_select",
                            Some("no_account_available".to_string()),
                        );
                        continue;
                    }
                    let mut chosen: Option<String> = None;
                    for cand in candidates.iter() {
                        let (_, last_run) = account_usage_today(&all, cand);
                        if last_run == 0 {
                            chosen = Some(cand.clone());
                            break;
                        }
                        let gap = jitter_in(settings.gap_min_secs, settings.gap_max_secs);
                        if now >= last_run.saturating_add(gap) {
                            chosen = Some(cand.clone());
                            break;
                        }
                    }
                    match chosen {
                        Some(id) => {
                            job.account_id = id;
                            auto_resolved = true;
                        }
                        None => continue,
                    }
                }
                if job.account_id == "auto" && !is_vids {
                    let candidates = auto_candidates(&app, &all, &settings, &job);
                    if candidates.is_empty() {
                        mark(
                            &app,
                            &mut job,
                            "failed",
                            "auto_select",
                            Some("no_account_available".to_string()),
                        );
                        continue;
                    }
                    // Hormati jeda tempo: kandidat pertama yang
                    // jedanya sudah lewat; semua kena jeda -> job
                    // dilewati dulu dan dipilih ulang pindaian depan.
                    let mut chosen: Option<String> = None;
                    for cand in candidates.iter() {
                        let (_, last_run) = account_usage_today(&all, cand);
                        if last_run == 0 {
                            chosen = Some(cand.clone());
                            break;
                        }
                        let gap = jitter_in(settings.gap_min_secs, settings.gap_max_secs);
                        if now >= last_run.saturating_add(gap) {
                            chosen = Some(cand.clone());
                            break;
                        }
                    }
                    match chosen {
                        Some(id) => {
                            job.account_id = id;
                            auto_resolved = true;
                        }
                        None => continue,
                    }
                }
                if crate::automation_store::is_quarantined(&app, &job.account_id) {
                    mark(
                        &app,
                        &mut job,
                        "failed",
                        "quarantined",
                        Some("account_quarantined".to_string()),
                    );
                    continue;
                }
                if let Some(status) =
                    crate::automation_store::warmup_status(&app, &job.account_id)
                {
                    if status != "ready" {
                        mark(
                            &app,
                            &mut job,
                            "failed",
                            "warmup",
                            Some("account_not_ready".to_string()),
                        );
                        continue;
                    }
                }
                let (used_today, last_run) = account_usage_today(&all, &job.account_id);
                if is_vids {
                    let (vids_used, vids_limit) =
                        crate::automation_store::vids_usage_today(&app, &job.account_id);
                    if vids_limit {
                        mark(
                            &app,
                            &mut job,
                            "failed",
                            "vids_daily_limit",
                            Some("vids_daily_limit".to_string()),
                        );
                        continue;
                    }
                    if settings.vids_daily_cap > 0 && vids_used >= settings.vids_daily_cap {
                        mark(
                            &app,
                            &mut job,
                            "failed",
                            "vids_daily_cap",
                            Some("vids_daily_cap_reached".to_string()),
                        );
                        continue;
                    }
                } else if settings.daily_cap > 0 && used_today >= settings.daily_cap {
                    mark(
                        &app,
                        &mut job,
                        "failed",
                        "daily_cap",
                        Some("daily_cap_reached".to_string()),
                    );
                    continue;
                }
                if last_run > 0 {
                    let gap = jitter_in(settings.gap_min_secs, settings.gap_max_secs);
                    if now < last_run.saturating_add(gap) {
                        continue;
                    }
                }
                if auto_resolved {
                    let _ = save_job(&app, &job);
                }
                picked = Some(job);
                break;
            }
            match picked {
                Some(mut job) => process_job(&app, &mut job),
                None => std::thread::sleep(Duration::from_secs(5)),
            }
        }
    });
}
