use std::{fs, path::PathBuf};
use tauri::{path::BaseDirectory, AppHandle, Manager, Runtime};

fn path<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path()
        .resolve("accounts.json", BaseDirectory::AppLocalData)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn load_accounts<R: Runtime>(app: AppHandle<R>) -> Result<Option<serde_json::Value>, String> {
    let file = path(&app)?;
    if !file.exists() {
        return Ok(None);
    }
    // Jika file korup (misal karena restart paksa), kita kembalikan None agar tidak error
    match fs::read_to_string(&file) {
        Ok(content) => match serde_json::from_str(&content) {
            Ok(json) => Ok(Some(json)),
            Err(_) => Ok(None), // Abaikan kalau korup, biarkan kosong
        },
        Err(_) => Ok(None),
    }
}

#[tauri::command]
pub fn save_accounts<R: Runtime>(
    app: AppHandle<R>,
    accounts: serde_json::Value,
) -> Result<(), String> {
    let file = path(&app)?;
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    
    // ATOMIC WRITE: Tulis ke file "sementara" (.tmp) dulu
    let tmp_file = file.with_extension("tmp");
    fs::write(
        &tmp_file,
        serde_json::to_vec(&accounts).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    
    // Kalau berhasil tulis 100%, baru timpa file aslinya!
    // (Jika komputer mati saat nulis, file asli tetap aman)
    fs::rename(tmp_file, file).map_err(|e| e.to_string())?;
    
    Ok(())
}

// ============================================================
// API helpers (Tahap 1) — skema akun versi Rust.
// Di frontend skema yang sama didefinisikan sebagai StoredAccount
// di src/services/account-store.ts. Command lama di atas tidak diubah.
// ============================================================

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct StoredAccount {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default, rename = "avatarUrl")]
    pub avatar_url: Option<String>,
    pub avatar: String,
    pub favorite: bool,
    pub order: i64,
    #[serde(default)]
    pub url: Option<String>,
    /// Mesin penampil: "clean" = jendela WebView2 bersih (keluarga
    /// Docs/Vids), None/"tauri" = WebView wry bawaan.
    #[serde(default)]
    pub engine: Option<String>,
}

/// Membaca accounts.json yang sama dengan load_accounts, tapi sebagai
/// Vec<StoredAccount>. File tidak ada / korup / format tidak cocok
/// -> Vec kosong (tidak pernah error karena isi file).
pub fn load_accounts_vec<R: Runtime>(app: &AppHandle<R>) -> Result<Vec<StoredAccount>, String> {
    let file = path(app)?;
    if !file.exists() {
        return Ok(Vec::new());
    }
    match fs::read_to_string(&file) {
        Ok(content) => Ok(serde_json::from_str::<Vec<StoredAccount>>(&content).unwrap_or_default()),
        Err(_) => Ok(Vec::new()),
    }
}
