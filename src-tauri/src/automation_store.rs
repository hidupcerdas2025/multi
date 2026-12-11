// ============================================================
// Setelan Otomasi AI (Tahap 5 bagian 2) — AkariuMulti
//
// Satu file JSON di AppLocalData/automation-settings.json berisi
// kebijakan mesin untuk otomasi: folder hasil, default parameter
// job, tempo & batas aman, dan saklar akses Tailscale. Panel UI
// "Otomasi AI" membaca/menulisnya lewat command load/save di
// bawah (pola yang sama dengan account_store). Modul lain
// (webview_manager untuk folder unduhan; nanti jobs/api_server
// untuk default & tempo) membaca nilai efektif lewat
// load_settings — file tidak ada/korup = nilai bawaan.
// ============================================================

use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{path::BaseDirectory, AppHandle, Manager, Runtime};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct AutomationSettings {
    /// Folder tujuan unduhan WebView. Kosong = bawaan
    /// AppLocalData/flow-downloads.
    #[serde(default)]
    pub downloads_dir: String,
    /// Saklar akses API via antarmuka Tailscale. Pada tahap ini
    /// baru disimpan; pengikatan bind menyusul di tahap akses
    /// jarak jauh.
    #[serde(default)]
    pub tailscale_enabled: bool,
    // Default job Gambar (dipakai bila job dari chat tidak menyebut).
    #[serde(default = "default_img_model")]
    pub img_model: String,
    #[serde(default = "default_img_ratio")]
    pub img_ratio: String,
    #[serde(default = "default_one")]
    pub img_count: u32,
    /// Resolusi unduhan gambar: "1K" atau "2K" (2K = Flow
    /// meningkatkan resolusi dulu, lalu mengunduh).
    #[serde(default = "default_img_download_resolution")]
    pub img_download_resolution: String,
    // Default job Video.
    #[serde(default = "default_vid_model")]
    pub vid_model: String,
    #[serde(default = "default_vid_ratio")]
    pub vid_ratio: String,
    #[serde(default = "default_vid_resolution")]
    pub vid_resolution: String,
    #[serde(default = "default_vid_duration")]
    pub vid_duration: u32,
    #[serde(default = "default_one")]
    pub vid_count: u32,
    /// Resolusi unduhan video: "" = ukuran asli hasil generate;
    /// selain itu "270p"/"360p"/"720p"/"1080p" (1080p hanya
    /// muncul di akun Pro; 720p dari video 360p adalah upscale).
    #[serde(default)]
    pub vid_download_resolution: String,
    // Default job Google Vids (mode vids_clip, 2026-12-04): model
    // selalu Omni; kolom job yang kosong diisi dari sini.
    #[serde(default = "default_vids_duration")]
    pub vids_duration: u32,
    #[serde(default = "default_vids_ratio")]
    pub vids_ratio: String,
    #[serde(default = "default_vids_resolution")]
    pub vids_resolution: String,
    /// Batas generate Vids per akun per hari (penghitung di
    /// automation-vids.json). Bawaan 10 sesuai rancangan vids_clip;
    /// deteksi pesan batas Vids tetap berjaga di luar angka ini.
    #[serde(default = "default_daily_cap")]
    pub vids_daily_cap: u32,
    /// Zoom halaman akun (preferensi tampilan user, 0.5-1.5;
    /// bawaan 1.0 = 100%): diterapkan ke semua WebView akun
    /// (Flow lewat set_zoom Tauri, akun bersih lewat ZoomFactor
    /// WebView2) setiap akun dibuka. Driver Vids boleh
    /// menurunkan sementara selama job, lalu memulihkan ke
    /// nilai ini — bukan ke 100%.
    #[serde(default = "default_page_zoom")]
    pub page_zoom: f64,
    /// Mesin eksekusi job Flow mode video: "script" (bawaan,
    /// flow_script tersuntik seperti biasa) atau "driver"
    /// (flow_driver Rust di atas primitif CDP akun wry —
    /// klik/paste/upload tepercaya, eval hanya membaca).
    /// Diperkenalkan Tahap B driver Flow 2026-12-04; bawaan
    /// tetap skrip sampai uji hidup Tahap C lulus.
    #[serde(default = "default_flow_engine")]
    pub flow_engine: String,
    // Tempo & batas aman (mitigasi blokir "aktivitas tidak biasa").
    #[serde(default = "default_gap_min")]
    pub gap_min_secs: u64,
    #[serde(default = "default_gap_max")]
    pub gap_max_secs: u64,
    #[serde(default = "default_daily_cap")]
    pub daily_cap: u32,
    /// Mode tunggu tuntas (2026-11-28): worker tidak lanjut ke job
    /// berikutnya sampai skrip halaman job berjalan melaporkan
    /// selesai (unduh + bacaan akhir tuntas). Bawaan AKTIF — memindah
    /// akun sebelum unduh selesai membuat unduhan WebView latar
    /// tersendat (terbukti pada uji sebaran 5 gambar 2026-11-28).
    #[serde(default = "default_true")]
    pub wait_for_completion: bool,
    /// Unduh hasil otomatis oleh skrip halaman. MATI = hasil
    /// dibiarkan di galeri Flow untuk diunduh manual; job dianggap
    /// selesai saat generate tuntas. Bawaan AKTIF.
    #[serde(default = "default_true")]
    pub auto_download: bool,
    /// Simpan file log tiap job (akariu-log-<id>.txt) ke folder
    /// hasil lewat unduhan halaman. Bawaan AKTIF — log adalah bahan
    /// diagnostik utama; matikan hanya bila folder hasil ingin bersih
    /// dari log (job tanpa log tidak bisa ditelusuri bila bermasalah).
    #[serde(default = "default_true")]
    pub save_job_log: bool,
}

fn default_true() -> bool {
    true
}

fn default_img_model() -> String {
    "Nano Banana 3".to_string()
}
fn default_img_ratio() -> String {
    "9:16".to_string()
}
fn default_vid_model() -> String {
    "Omni 1.2 Flash".to_string()
}
fn default_vid_ratio() -> String {
    "16:9".to_string()
}
fn default_vid_resolution() -> String {
    "360p".to_string()
}
fn default_vid_duration() -> u32 {
    8
}
fn default_vids_duration() -> u32 {
    10
}
fn default_vids_ratio() -> String {
    "9:16".to_string()
}
fn default_vids_resolution() -> String {
    "720p".to_string()
}
fn default_img_download_resolution() -> String {
    "1K".to_string()
}
fn default_one() -> u32 {
    1
}
fn default_gap_min() -> u64 {
    180
}
fn default_gap_max() -> u64 {
    480
}
fn default_daily_cap() -> u32 {
    10
}

fn default_page_zoom() -> f64 {
    1.0
}

fn default_flow_engine() -> String {
    "script".to_string()
}

impl Default for AutomationSettings {
    fn default() -> Self {
        Self {
            downloads_dir: String::new(),
            tailscale_enabled: false,
            img_model: default_img_model(),
            img_ratio: default_img_ratio(),
            img_count: default_one(),
            img_download_resolution: default_img_download_resolution(),
            vid_model: default_vid_model(),
            vid_ratio: default_vid_ratio(),
            vid_resolution: default_vid_resolution(),
            vid_duration: default_vid_duration(),
            vid_count: default_one(),
            vid_download_resolution: String::new(),
            vids_duration: default_vids_duration(),
            vids_ratio: default_vids_ratio(),
            vids_resolution: default_vids_resolution(),
            vids_daily_cap: default_daily_cap(),
            page_zoom: default_page_zoom(),
            flow_engine: default_flow_engine(),
            gap_min_secs: default_gap_min(),
            gap_max_secs: default_gap_max(),
            daily_cap: default_daily_cap(),
            wait_for_completion: true,
            auto_download: true,
            save_job_log: true,
        }
    }
}

fn path<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path()
        .resolve("automation-settings.json", BaseDirectory::AppLocalData)
        .map_err(|e| e.to_string())
}

/// Nilai efektif setelan otomasi: isi file bila ada dan sah,
/// nilai bawaan bila tidak. Tidak pernah error karena isi file.
pub fn load_settings<R: Runtime>(app: &AppHandle<R>) -> AutomationSettings {
    let Ok(file) = path(app) else {
        return AutomationSettings::default();
    };
    match fs::read_to_string(&file) {
        Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
        Err(_) => AutomationSettings::default(),
    }
}

/// Folder unduhan efektif: dari setelan bila diisi, kalau tidak
/// AppLocalData/flow-downloads. Folder dibuat bila belum ada;
/// bila folder setelan tidak bisa dibuat, jatuh ke bawaan.
pub fn downloads_dir<R: Runtime>(app: &AppHandle<R>) -> PathBuf {
    let settings = load_settings(app);
    let custom = settings.downloads_dir.trim();
    if !custom.is_empty() {
        let dir = PathBuf::from(custom);
        if fs::create_dir_all(&dir).is_ok() {
            return dir;
        }
    }
    let fallback = app
        .path()
        .resolve("flow-downloads", BaseDirectory::AppLocalData)
        .unwrap_or_else(|_| PathBuf::from("flow-downloads"));
    let _ = fs::create_dir_all(&fallback);
    fallback
}

#[tauri::command]
pub fn load_automation_settings<R: Runtime>(
    app: AppHandle<R>,
) -> Result<AutomationSettings, String> {
    Ok(load_settings(&app))
}

#[tauri::command]
pub fn save_automation_settings<R: Runtime>(
    app: AppHandle<R>,
    settings: AutomationSettings,
) -> Result<(), String> {
    let file = path(&app)?;
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    // Tulis atomik seperti account_store: file .tmp dulu, lalu rename.
    let tmp_file = file.with_extension("tmp");
    fs::write(
        &tmp_file,
        serde_json::to_vec(&settings).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    fs::rename(tmp_file, file).map_err(|e| e.to_string())?;
    // Live-apply zoom: halaman akun yang sedang terbuka langsung
    // menyesuaikan dengan angka baru tanpa buka ulang
    // (permintaan user 2026-12-04).
    let zoom = settings.page_zoom.clamp(0.5, 1.5);
    crate::webview_manager::apply_page_zoom(&app, zoom);
    crate::clean_webview::apply_zoom_to_open(zoom);
    Ok(())
}

/// Token API saat ini (untuk ditampilkan/disalin di panel UI).
#[tauri::command]
pub fn get_api_token<R: Runtime>(app: AppHandle<R>) -> Result<String, String> {
    crate::api_server::read_token(&app)
        .ok_or_else(|| "token API belum tersedia".to_string())
}

/// Buat token API baru dan tulis ke api-token.txt. Server API
/// membaca ulang token dari file pada setiap request, jadi token
/// baru berlaku seketika tanpa restart; token lama langsung mati.
#[tauri::command]
pub fn regenerate_api_token<R: Runtime>(app: AppHandle<R>) -> Result<String, String> {
    let file = app
        .path()
        .resolve("api-token.txt", BaseDirectory::AppLocalData)
        .map_err(|e| e.to_string())?;
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let token = uuid::Uuid::new_v4().to_string();
    fs::write(&file, &token).map_err(|e| e.to_string())?;
    Ok(token)
}

// ============================================================
// Karantina akun (Tahap 5 bagian 2b-3)
//
// Akun yang terdeteksi diperingatkan Flow (skrip melapor lewat
// POST /accounts/{id}/report-warning) dicatat di
// AppLocalData/automation-quarantine.json. Worker jobs menolak
// menjalankan job untuk akun terkarantina (gagal cepat dengan
// error "account_quarantined") sampai user melepasnya dari panel.
// ============================================================

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct QuarantineEntry {
    pub account_id: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub at: u64,
}

fn quarantine_path<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path()
        .resolve("automation-quarantine.json", BaseDirectory::AppLocalData)
        .map_err(|e| e.to_string())
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Daftar akun terkarantina; file tidak ada/korup = daftar kosong.
pub fn load_quarantine<R: Runtime>(app: &AppHandle<R>) -> Vec<QuarantineEntry> {
    let Ok(file) = quarantine_path(app) else {
        return Vec::new();
    };
    match fs::read_to_string(&file) {
        Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

fn save_quarantine<R: Runtime>(
    app: &AppHandle<R>,
    entries: &[QuarantineEntry],
) -> Result<(), String> {
    let file = quarantine_path(app)?;
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp_file = file.with_extension("tmp");
    fs::write(
        &tmp_file,
        serde_json::to_vec(entries).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    fs::rename(tmp_file, file).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn is_quarantined<R: Runtime>(app: &AppHandle<R>, account_id: &str) -> bool {
    load_quarantine(app)
        .iter()
        .any(|entry| entry.account_id == account_id)
}

/// Catat akun sebagai terkarantina (menimpa catatan lama akun itu).
pub fn quarantine_account<R: Runtime>(
    app: &AppHandle<R>,
    account_id: &str,
    reason: &str,
    detail: &str,
) {
    let mut entries = load_quarantine(app);
    entries.retain(|entry| entry.account_id != account_id);
    entries.push(QuarantineEntry {
        account_id: account_id.to_string(),
        reason: reason.to_string(),
        detail: detail.to_string(),
        at: now_unix(),
    });
    let _ = save_quarantine(app, &entries);
}

/// Lepas karantina satu akun. True bila memang tadinya terkarantina.
pub fn release_quarantine<R: Runtime>(app: &AppHandle<R>, account_id: &str) -> bool {
    let mut entries = load_quarantine(app);
    let before = entries.len();
    entries.retain(|entry| entry.account_id != account_id);
    if entries.len() == before {
        return false;
    }
    let _ = save_quarantine(app, &entries);
    true
}

#[tauri::command]
pub fn get_quarantine_list<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Vec<QuarantineEntry>, String> {
    Ok(load_quarantine(&app))
}

#[tauri::command]
pub fn release_account_quarantine<R: Runtime>(
    app: AppHandle<R>,
    account_id: String,
) -> Result<bool, String> {
    Ok(release_quarantine(&app, &account_id))
}

// ============================================================
// Status pemanasan akun Flow (paket UI 2026-11-27)
//
// Akun Flow baru tidak boleh langsung dipakai otomasi: akun yang
// aktivitas pertamanya otomasi terbukti kena peringatan
// "aktivitas yang tidak biasa" (2026-11-26). Status per akun
// disimpan di AppLocalData/automation-warmup.json:
// "new" | "warming" | "cooldown". Akun TANPA catatan dianggap
// "ready" (siap) — akun lama yang sudah terpercaya tidak berubah
// perilakunya. Menandai "ready" menghapus catatan akun itu.
// Worker jobs menolak job untuk akun berstatus bukan ready
// (gagal cepat "account_not_ready") sampai user menandainya
// Ready dari halaman Google Flow Accounts.
// ============================================================

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct WarmupEntry {
    pub account_id: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub at: u64,
}

fn warmup_path<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path()
        .resolve("automation-warmup.json", BaseDirectory::AppLocalData)
        .map_err(|e| e.to_string())
}

/// Daftar status pemanasan; file tidak ada/korup = daftar kosong.
pub fn load_warmup<R: Runtime>(app: &AppHandle<R>) -> Vec<WarmupEntry> {
    let Ok(file) = warmup_path(app) else {
        return Vec::new();
    };
    match fs::read_to_string(&file) {
        Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

fn save_warmup<R: Runtime>(app: &AppHandle<R>, entries: &[WarmupEntry]) -> Result<(), String> {
    let file = warmup_path(app)?;
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp_file = file.with_extension("tmp");
    fs::write(
        &tmp_file,
        serde_json::to_vec(entries).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    fs::rename(tmp_file, file).map_err(|e| e.to_string())?;
    Ok(())
}

/// Status pemanasan satu akun; None = tidak tercatat = siap.
pub fn warmup_status<R: Runtime>(app: &AppHandle<R>, account_id: &str) -> Option<String> {
    load_warmup(app)
        .into_iter()
        .find(|entry| entry.account_id == account_id)
        .map(|entry| entry.status)
}

/// Tetapkan status pemanasan. "ready" menghapus catatan (akun
/// kembali ke bawaan siap); status lain menimpa/menambah catatan.
pub fn set_warmup<R: Runtime>(
    app: &AppHandle<R>,
    account_id: &str,
    status: &str,
) -> Result<(), String> {
    if !matches!(status, "new" | "warming" | "cooldown" | "ready") {
        return Err(format!("status pemanasan tidak dikenal: {status}"));
    }
    let mut entries = load_warmup(app);
    entries.retain(|entry| entry.account_id != account_id);
    if status != "ready" {
        entries.push(WarmupEntry {
            account_id: account_id.to_string(),
            status: status.to_string(),
            at: now_unix(),
        });
    }
    save_warmup(app, &entries)
}

#[tauri::command]
pub fn get_warmup_list<R: Runtime>(app: AppHandle<R>) -> Result<Vec<WarmupEntry>, String> {
    Ok(load_warmup(&app))
}

#[tauri::command]
pub fn set_account_warmup<R: Runtime>(
    app: AppHandle<R>,
    account_id: String,
    status: String,
) -> Result<(), String> {
    set_warmup(&app, &account_id, &status)
}

// ============================================================
// Kredit Flow per akun (fitur baca kredit 2026-11-28)
//
// flow_script v2.17 membaca biaya per generate (label
// flow-credit-cost-label) dan saldo sisa (panel akun Flow) lalu
// melapor lewat POST /accounts/{id}/report-credits. Catatan
// terakhir per akun disimpan di AppLocalData/automation-credits.json
// dan ditampilkan panel Otomasi AI di samping hitungan job harian.
// remaining/last_cost None = belum pernah terbaca untuk akun itu.
// ============================================================

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct CreditEntry {
    pub account_id: String,
    #[serde(default)]
    pub remaining: Option<i64>,
    #[serde(default)]
    pub last_cost: Option<i64>,
    #[serde(default)]
    pub refresh: String,
    #[serde(default)]
    pub at: u64,
}

fn credits_path<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path()
        .resolve("automation-credits.json", BaseDirectory::AppLocalData)
        .map_err(|e| e.to_string())
}

/// Daftar catatan kredit; file tidak ada/korup = daftar kosong.
pub fn load_credits<R: Runtime>(app: &AppHandle<R>) -> Vec<CreditEntry> {
    let Ok(file) = credits_path(app) else {
        return Vec::new();
    };
    match fs::read_to_string(&file) {
        Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

fn save_credits<R: Runtime>(app: &AppHandle<R>, entries: &[CreditEntry]) -> Result<(), String> {
    let file = credits_path(app)?;
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp_file = file.with_extension("tmp");
    fs::write(
        &tmp_file,
        serde_json::to_vec(entries).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    fs::rename(tmp_file, file).map_err(|e| e.to_string())?;
    Ok(())
}

/// Catat laporan kredit dari flow_script. Field yang None/kosong
/// TIDAK menimpa nilai lama (laporan akhir job hanya membawa saldo,
/// laporan awal membawa biaya + saldo), jadi gabungan dua laporan
/// membentuk catatan lengkap terakhir.
pub fn record_credits<R: Runtime>(
    app: &AppHandle<R>,
    account_id: &str,
    remaining: Option<i64>,
    last_cost: Option<i64>,
    refresh: &str,
) -> Result<(), String> {
    let mut entries = load_credits(app);
    let mut entry = entries
        .iter()
        .find(|e| e.account_id == account_id)
        .cloned()
        .unwrap_or(CreditEntry {
            account_id: account_id.to_string(),
            remaining: None,
            last_cost: None,
            refresh: String::new(),
            at: 0,
        });
    if remaining.is_some() {
        entry.remaining = remaining;
    }
    if last_cost.is_some() {
        entry.last_cost = last_cost;
    }
    if !refresh.is_empty() {
        entry.refresh = refresh.to_string();
    }
    entry.at = now_unix();
    entries.retain(|e| e.account_id != account_id);
    entries.push(entry);
    save_credits(app, &entries)
}

#[tauri::command]
pub fn get_credits_list<R: Runtime>(app: AppHandle<R>) -> Result<Vec<CreditEntry>, String> {
    Ok(load_credits(&app))
}

// ============================================================
// Pemakaian Google Vids per akun (mode vids_clip, 2026-12-04)
//
// Vids tidak menampilkan kredit; kuota asli Google adalah
// DETIK PER BULAN (gratis 60 dtk, AI Pro 500 dtk; reset
// tanggal 1 — halaman resmi Google, dicek 2026-12-07).
// Setiap klik "Buat" yang benar-benar memulai generate
// dicatat driver di AppLocalData/automation-vids.json:
// {account_id, date (YYYY-MM-DD lokal), count, limit_hit}.
// Worker menolak job vids_clip baru untuk akun yang
// count-nya mencapai setelan vids_daily_cap (batas laju
// harian panel, bukan kuota Google), dan driver berhenti
// dengan "vids_daily_limit" (menandai limit_hit) bila
// halaman Vids sendiri menampilkan pesan batasnya.
// PENTING: limit_hit berlaku SEBULAN PENUH — akun yang
// kena batas tidak dipilih lagi sampai bulan berganti,
// karena kuota Google tidak pulih sebelum tanggal 1
// (terbukti 2026-12-06: tanda yang kedaluwarsa harian
// membuat picker memilih lagi akun yang masih limit).
// ============================================================

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct VidsUsageEntry {
    pub account_id: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub count: u32,
    #[serde(default)]
    pub limit_hit: bool,
    #[serde(default)]
    pub at: u64,
}

fn vids_usage_path<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path()
        .resolve("automation-vids.json", BaseDirectory::AppLocalData)
        .map_err(|e| e.to_string())
}

fn today_local() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// Daftar pemakaian Vids; file tidak ada/korup = daftar kosong.
pub fn load_vids_usage<R: Runtime>(app: &AppHandle<R>) -> Vec<VidsUsageEntry> {
    let Ok(file) = vids_usage_path(app) else {
        return Vec::new();
    };
    match fs::read_to_string(&file) {
        Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

fn save_vids_usage<R: Runtime>(
    app: &AppHandle<R>,
    entries: &[VidsUsageEntry],
) -> Result<(), String> {
    let file = vids_usage_path(app)?;
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp_file = file.with_extension("tmp");
    fs::write(
        &tmp_file,
        serde_json::to_vec(entries).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    fs::rename(tmp_file, file).map_err(|e| e.to_string())?;
    Ok(())
}

/// (jumlah generate hari ini, apakah akun sedang kena batas
/// kuota Vids bulan ini) untuk satu akun. Hitungan tetap
/// harian (untuk batas laju panel), tetapi limit_hit dicari
/// di SELURUH entri bulan berjalan: kuota Google bulanan,
/// jadi tanda batas tidak boleh kedaluwarsa tengah bulan.
pub fn vids_usage_today<R: Runtime>(app: &AppHandle<R>, account_id: &str) -> (u32, bool) {
    let today = today_local();
    let month = &today[..7];
    let entries = load_vids_usage(app);
    let count = entries
        .iter()
        .find(|e| e.account_id == account_id && e.date == today)
        .map(|e| e.count)
        .unwrap_or(0);
    let limit_hit = entries
        .iter()
        .any(|e| e.account_id == account_id && e.limit_hit && e.date.starts_with(month));
    (count, limit_hit)
}

/// Catat satu generate Vids yang benar-benar dimulai (klik Buat
/// terkonfirmasi berjalan). Mengembalikan hitungan hari ini.
pub fn record_vids_generate<R: Runtime>(app: &AppHandle<R>, account_id: &str) -> u32 {
    let today = today_local();
    let mut entries = load_vids_usage(app);
    let mut entry = entries
        .iter()
        .find(|e| e.account_id == account_id && e.date == today)
        .cloned()
        .unwrap_or(VidsUsageEntry {
            account_id: account_id.to_string(),
            date: today,
            count: 0,
            limit_hit: false,
            at: 0,
        });
    entry.count += 1;
    entry.at = now_unix();
    let count = entry.count;
    entries.retain(|e| !(e.account_id == account_id && e.date == entry.date));
    entries.push(entry);
    let _ = save_vids_usage(app, &entries);
    count
}

/// Tandai akun kena pesan batas Vids: job vids_clip
/// berikutnya untuk akun ini ditolak worker sampai bulan
/// berganti (kuota Google reset tanggal 1).
pub fn mark_vids_limit<R: Runtime>(app: &AppHandle<R>, account_id: &str) {
    let today = today_local();
    let mut entries = load_vids_usage(app);
    let mut entry = entries
        .iter()
        .find(|e| e.account_id == account_id && e.date == today)
        .cloned()
        .unwrap_or(VidsUsageEntry {
            account_id: account_id.to_string(),
            date: today.clone(),
            count: 0,
            limit_hit: false,
            at: 0,
        });
    entry.limit_hit = true;
    entry.at = now_unix();
    entries.retain(|e| !(e.account_id == account_id && e.date == today));
    entries.push(entry);
    let _ = save_vids_usage(app, &entries);
}

#[tauri::command]
pub fn get_vids_usage_list<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Vec<VidsUsageEntry>, String> {
    Ok(load_vids_usage(&app))
}

/// Skrip pengirim batch Kirim-BatchAssets.ps1, tertanam di aplikasi
/// (src/batch_script.ps1) supaya pembeli bisa mengunduhnya dari
/// halaman Panduan. Isi skrip generik: token dibaca dari AppLocalData
/// mesin pembeli sendiri dan akun dipilih otomatis oleh server.
#[tauri::command]
pub fn save_batch_script(path: String) -> Result<(), String> {
    std::fs::write(&path, include_str!("batch_script.ps1")).map_err(|e| e.to_string())
}

/// Skrip pengirim batch Kirim-BatchVids.ps1 (mode vids_clip),
/// pasangan save_batch_script untuk mesin Google Vids.
#[tauri::command]
pub fn save_vids_batch_script(path: String) -> Result<(), String> {
    std::fs::write(&path, include_str!("batch_vids_script.ps1")).map_err(|e| e.to_string())
}

/// Skrip batch Python siap pakai (batch-flow.py), tertanam di
/// aplikasi supaya pembeli bisa mengunduhnya dari halaman
/// Panduan. Satu berkas, satu perintah, dipakai terus-terusan:
/// pembeli mengisi blok SETELAN sekali (token, folder bahan,
/// folder hasil, nama akun rotasi persis seperti di aplikasi),
/// lalu menjalankannya; rotasi akun, lewati akun kehabisan
/// kredit, resume segmen selesai, dan aturan berhenti tertanam.
#[tauri::command]
pub fn save_batch_flow_script(path: String) -> Result<(), String> {
    std::fs::write(&path, include_str!("batch_flow_script.py")).map_err(|e| e.to_string())
}

/// Peluncur klik-dua-kali (JALANKAN.bat) pasangan batch-flow.py.
#[tauri::command]
pub fn save_batch_flow_launcher(path: String) -> Result<(), String> {
    std::fs::write(&path, include_str!("batch_flow_launcher.bat")).map_err(|e| e.to_string())
}
