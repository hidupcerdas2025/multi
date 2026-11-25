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

use std::{fs, path::PathBuf};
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
    // Tempo & batas aman (mitigasi blokir "aktivitas tidak biasa").
    #[serde(default = "default_gap_min")]
    pub gap_min_secs: u64,
    #[serde(default = "default_gap_max")]
    pub gap_max_secs: u64,
    #[serde(default = "default_daily_cap")]
    pub daily_cap: u32,
}

fn default_img_model() -> String {
    "Nano Banana 2.1".to_string()
}
fn default_img_ratio() -> String {
    "9:16".to_string()
}
fn default_vid_model() -> String {
    "Omni 1.1 Flash".to_string()
}
fn default_vid_ratio() -> String {
    "16:9".to_string()
}
fn default_vid_resolution() -> String {
    "360p".to_string()
}
fn default_vid_duration() -> u32 {
    4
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
            gap_min_secs: default_gap_min(),
            gap_max_secs: default_gap_max(),
            daily_cap: default_daily_cap(),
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
