use keyring::Entry;
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};
use tauri::{path::BaseDirectory, AppHandle, Manager, Runtime};

// URL Robot "Satpam" Supabase Anda!
const API_VALIDATE: &str = "https://zajcmfjcopgocxfkzlzw.supabase.co/functions/v1/license-api";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LicenseState {
    pub plan: String,
    pub status: String,
    pub expires_at: Option<String>,
    pub lifetime: bool,
    pub last_validated_at: String,
    pub device_id: String,
}

fn path<R: Runtime>(a: &AppHandle<R>) -> Result<PathBuf, String> {
    a.path()
        .resolve("license-state.json", BaseDirectory::AppLocalData)
        .map_err(|e| e.to_string())
}

fn read<R: Runtime>(a: &AppHandle<R>) -> Result<Option<LicenseState>, String> {
    let p = path(a)?;
    if !p.exists() {
        return Ok(None);
    };
    serde_json::from_str(&fs::read_to_string(p).map_err(|e| e.to_string())?)
        .map(Some)
        .map_err(|e| e.to_string())
}

fn write<R: Runtime>(a: &AppHandle<R>, s: &LicenseState) -> Result<(), String> {
    let p = path(a)?;
    if let Some(d) = p.parent() {
        fs::create_dir_all(d).map_err(|e| e.to_string())?
    };
    fs::write(p, serde_json::to_vec(s).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

fn entry() -> Result<Entry, String> {
    Entry::new("AkariuMulti", "license-key").map_err(|e| e.to_string())
}

// BACA HARDWARE ID
fn device<R: Runtime>(a: &AppHandle<R>) -> Result<String, String> {
    if let Some(s) = read(a)? {
        if !s.device_id.is_empty() {
            return Ok(s.device_id);
        }
    };
    let id = machine_uid::get().unwrap_or_else(|_| uuid::Uuid::new_v4().to_string());
    write(
        a,
        &LicenseState {
            device_id: id.clone(),
            ..Default::default()
        },
    )?;
    Ok(id)
}

#[tauri::command]
pub fn get_device_id<R: Runtime>(a: AppHandle<R>) -> Result<String, String> {
    device(&a)
}

#[tauri::command]
pub fn get_license_state<R: Runtime>(a: AppHandle<R>) -> Result<Option<LicenseState>, String> {
    read(&a)
}

/// Batas umur validasi terakhir yang masih dipercaya gerbang lokal.
/// Lewat ini state dianggap basi: gerbang menolak sampai ada
/// validasi server yang berhasil lagi. 48 jam memberi ruang bagi
/// pengguna sah yang sedang luring, tetapi menutup celah
/// "aplikasi tidak pernah ditutup / validasi dicegah" yang dulu
/// bisa memperpanjang trial tanpa batas.
pub const MAX_VALIDATION_AGE_HOURS: i64 = 48;

fn parse_time_utc(t: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    if let Ok(d) = chrono::DateTime::parse_from_rfc3339(t) {
        return Some(d.with_timezone(&chrono::Utc));
    }
    // Cadangan: format tanggal saja dianggap berlaku sampai akhir hari.
    chrono::NaiveDate::parse_from_str(t, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.and_hms_opt(23, 59, 59))
        .map(|n| chrono::DateTime::from_naive_utc_and_offset(n, chrono::Utc))
}

/// State lisensi yang LOLOS pemeriksaan lokal — inilah yang dipakai
/// semua gerbang Rust (buka WebView, server API, worker jobs,
/// automation_unlocked), bukan sekadar keberadaan berkas state.
/// Syarat: status terisi dan bukan status mati (berkas state
/// awalan yang hanya berisi device_id tertolak), belum
/// kedaluwarsa, dan umur validasi terakhir masih dalam batas
/// segar. State hasil suntingan manual tetap gugur begitu
/// validasi berkala berikutnya berhasil menghubungi server dan
/// menimpa/menghapusnya.
pub fn current_valid_state<R: Runtime>(a: AppHandle<R>) -> Option<LicenseState> {
    let s = read(&a).ok().flatten()?;
    let status = s.status.trim();
    if status.is_empty()
        || ["INACTIVE", "EXPIRED", "REVOKED", "SUSPENDED", "INVALID"]
            .iter()
            .any(|bad| status.eq_ignore_ascii_case(bad))
    {
        return None;
    }
    let now = chrono::Utc::now();
    if !s.lifetime {
        let exp = parse_time_utc(s.expires_at.as_deref()?)?;
        if exp <= now {
            return None;
        }
    }
    let last = parse_time_utc(&s.last_validated_at)?;
    if now.signed_duration_since(last).num_hours() > MAX_VALIDATION_AGE_HOURS {
        return None;
    }
    Some(s)
}

// TANYA KE SATPAM SUPABASE
async fn call_validate<R: Runtime>(
    a: &AppHandle<R>,
    key: &str,
) -> Result<serde_json::Value, String> {
    let hwid = device(a)?;
    let client = reqwest::Client::new();
    
    // Kirim Lisensi dan Hardware ID ke Supabase
    let body = serde_json::json!({
        "license_key": key,
        "hardware_id": hwid
    });

    let res = client
        .post(API_VALIDATE)
        .header("Content-Type", "application/json")
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Koneksi gagal: {}", e))?;

    let json: serde_json::Value = res
        .json()
        .await
        .map_err(|e| format!("Respon server error: {}", e))?;
        
    Ok(json)
}

#[tauri::command]
pub async fn activate_license<R: Runtime>(
    a: AppHandle<R>,
    license_key: String,
) -> Result<LicenseState, String> {
    let key = license_key.trim().to_uppercase();
    if key.is_empty() {
        return Err("Lisensi kosong".into());
    };

    let json = call_validate(&a, &key).await?;
    let valid = json["valid"].as_bool().unwrap_or(false);
    
    if !valid {
        let err_msg = json["message"].as_str().unwrap_or("Lisensi tidak valid.");
        return Err(err_msg.to_string());
    }

    let expiry = json["expires_at"].as_str().map(|s| s.to_string());
    let status = json["status"].as_str().unwrap_or("ACTIVE").to_string();
    let plan = json["plan"].as_str().unwrap_or("Premium").to_string();

    let state = LicenseState {
        plan,
        status,
        expires_at: expiry.clone(),
        lifetime: expiry.is_none(),
        last_validated_at: chrono::Utc::now().to_rfc3339(),
        device_id: device(&a)?,
    };

    entry()?.set_password(&key).map_err(|e| e.to_string())?;
    write(&a, &state)?;
    
    Ok(state)
}

#[tauri::command]
pub async fn validate_license<R: Runtime>(a: AppHandle<R>) -> Result<LicenseState, String> {
    let key = entry()?
        .get_password()
        .map_err(|_| "Tidak ada lisensi tersimpan".to_string())?;
        
    let json = call_validate(&a, &key).await?;
    let valid = json["valid"].as_bool().unwrap_or(false);
    
    if !valid {
        let err_msg = json["message"].as_str().unwrap_or("Lisensi tidak valid.");
        let _ = clear_license_state(a.clone());
        return Err(err_msg.to_string());
    }

    let expiry = json["expires_at"].as_str().map(|s| s.to_string());
    let status = json["status"].as_str().unwrap_or("ACTIVE").to_string();
    let plan = json["plan"].as_str().unwrap_or("Premium").to_string();

    let state = LicenseState {
        plan,
        status,
        expires_at: expiry.clone(),
        lifetime: expiry.is_none(),
        last_validated_at: chrono::Utc::now().to_rfc3339(),
        device_id: device(&a)?,
    };
    
    write(&a, &state)?;
    Ok(state)
}

#[tauri::command]
pub fn clear_license_state<R: Runtime>(a: AppHandle<R>) -> Result<(), String> {
    let _ = entry()?.delete_credential();
    let p = path(&a)?;
    if p.exists() {
        fs::remove_file(p).map_err(|e| e.to_string())?
    };
    Ok(())
}

/// Gerbang Otomasi AI (2026-11-27): terbuka untuk lisensi berbayar
/// ("1 Bulan", "1 Tahun", "Lifetime", "Premium"); tertutup untuk
/// free trial — webhook Lynk/Supabase menulis plan "Trial 5 Hari"
/// untuk produk gratis — dan bila tidak ada lisensi tersimpan.
/// Ditegakkan di server API dan worker jobs; UI mencerminkannya.
pub fn automation_unlocked<R: Runtime>(a: &AppHandle<R>) -> bool {
    let Some(state) = current_valid_state(a.clone()) else {
        return false;
    };
    if state.plan.trim().is_empty() {
        return false;
    }
    !state.plan.to_lowercase().contains("trial")
}
