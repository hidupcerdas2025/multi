// ============================================================
// Driver Google Vids (mode job "vids_clip") — AkariuMulti
//
// Berbeda dengan job Flow (skrip JS disuntik ke halaman), job
// Vids digerakkan worker dari sisi Rust memakai primitif akun
// bersih Tahap 3 (eval bernilai balik, klik menyerupai manual,
// paste clipboard asli, upload CDP) — halaman Vids tidak perlu
// disuntik apa pun. Seluruh langkah ditambatkan ke pemetaan DOM
// terverifikasi 2026-12-03/04 (berkas studi DOM Vids):
//
//   - sheet panel tertutup = semua elemen panel ber-rect 0x0;
//     buka dulu lewat tombol toolbar "Buat klip video AI".
//   - tombol generate = aria-label "Buat" dengan textContent
//     KOSONG di kanan bawah panel; elemen aria-label "Buat" lain
//     adalah TAB dan mengkliknya tidak melakukan apa-apa.
//   - slider durasi = input range Material yang kotaknya ikut
//     bergeser mengikuti thumb; klik tepi = ∓1 dtk, rect wajib
//     dibaca ulang tiap langkah, lalu verifikasi ringkasan
//     "Setelan pembuatan: Omni, <res>, <aspek>, <N> detik".
//   - sinyal progres = 1 progressbar + teks "Wujudkan visi Anda"
//     + persen + tombol "Batal"; sinyal selesai = progressbar
//     hilang + tombol "Sisipkan" / lencana "720p • 0:03" muncul.
//   - ukuran adegan diatur dari LAYAR SAMBUTAN proyek baru:
//     klik pilihan rasio ("Potret"/"Lanskap") SEBELUM kartu
//     "Buat video AI"; pilihan berlaku saat masuk editor dan
//     diverifikasi lewat menuitemradio "Potret 9:16" dsb.
//     (aria-checked) — terbukti live 2026-12-04 sore, tanpa
//     perlu menu hover "Ukuran video".
//   - kuota Vids berbasis DETIK: durasi maks yang bisa dipilih
//     = sisa kuota bulan itu; melampaui sisa ditolak halaman
//     dengan tooltip "Melebihi sisa kuota Anda" (teksnya ada
//     di DOM). Akun gratis 60 dtk/BULAN, reset tanggal 1
//     (halaman resmi Google, dicek 2026-12-07); Google AI
//     Pro 500 dtk/bulan.
//   - klip hasil generate TERIKAT SESI: ekspor harus di sesi
//     yang sama dengan generate; driver memang satu sesi.
//   - aria-label kolom prompt berganti sesudah ada bahan
//     ("Deskripsikan video Anda..." -> "Tentukan cara Anda...").
//
// Kode error job: vids_not_logged_in, vids_page_load_failed,
// vids_panel_not_found, vids_upload_failed, vids_prompt_failed,
// vids_settings_mismatch, vids_resolution_unavailable,
// vids_prompt_not_accepted, vids_daily_limit,
// vids_policy_rejected, vids_generation_failed,
// vids_generation_timeout,
// vids_insert_failed, vids_export_failed.
// ============================================================

use std::collections::HashSet;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tauri::AppHandle;

use crate::account_store;
use crate::automation_store;
use crate::clean_webview;
use crate::jobs::{self, Job};

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn now_hms() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

fn sleep(secs: u64) {
    std::thread::sleep(Duration::from_secs(secs));
}

/// Konteks satu job Vids: akun, parameter efektif, dan log
/// langkah yang diakhiri ke folder hasil (akariu-log-<id>.txt).
struct Ctx {
    account_id: String,
    log: Vec<String>,
}

impl Ctx {
    fn log(&mut self, message: &str) {
        let line = format!("[{}] {}", now_hms(), message);
        eprintln!("[akariumulti-vids] {line}");
        self.log.push(line);
    }

    /// Eval skrip dan uraikan hasilnya. ExecuteScript mengembalikan
    /// nilai JS sebagai teks JSON; skrip driver selalu mengembalikan
    /// JSON.stringify(...), jadi hasilnya string JSON di dalam
    /// string JSON — uraikan dua lapis bila perlu.
    fn eval(&self, script: &str) -> Result<serde_json::Value, String> {
        let raw = clean_webview::eval_value(self.account_id.clone(), script.to_string())?;
        let first: serde_json::Value =
            serde_json::from_str(&raw).unwrap_or(serde_json::Value::Null);
        if let Some(inner_text) = first.as_str() {
            if let Ok(inner) = serde_json::from_str::<serde_json::Value>(inner_text) {
                return Ok(inner);
            }
        }
        Ok(first)
    }

    fn eval_ok(&self, script: &str) -> bool {
        self.eval(script).is_ok()
    }

    /// Klik menyerupai manual; kegagalan dipetakan ke kode error
    /// langkah yang sedang berjalan.
    fn click(&mut self, x: f64, y: f64, what: &str, err: &str) -> Result<(), String> {
        self.log(&format!("klik {what} di ({x:.0},{y:.0})"));
        clean_webview::human_click(self.account_id.clone(), x, y)
            .map_err(|e| format!("{err}: {e}"))
    }

    /// Tunggu kondisi eval sampai benar atau batas waktu habis.
    /// Mengembalikan true bila kondisi tercapai.
    fn wait_for(
        &mut self,
        script: &str,
        timeout_secs: u64,
        poll_secs: u64,
    ) -> bool {
        let deadline = Instant::now() + Duration::from_secs(timeout_secs);
        loop {
            if let Ok(value) = self.eval(script) {
                if value.as_bool() == Some(true)
                    || value.get("ok").and_then(|v| v.as_bool()) == Some(true)
                {
                    return true;
                }
            }
            if Instant::now() >= deadline {
                return false;
            }
            sleep(poll_secs);
        }
    }
}

/// Ambil titik tengah {x, y} dari hasil eval pencari elemen.
/// Pusat elemen yang benar-benar terlihat selalu x>0 dan y>0;
/// titik (0,0) berarti elemen tersembunyi (rect 0x0) — tolak
/// sebagai pengaman untuk semua pencari (kasus menu Download
/// run 4).
fn point(value: &serde_json::Value) -> Option<(f64, f64)> {
    if value.get("found").and_then(|v| v.as_bool()) == Some(false) {
        return None;
    }
    let x = value.get("x")?.as_f64()?;
    let y = value.get("y")?.as_f64()?;
    if x <= 0.0 || y <= 0.0 {
        return None;
    }
    Some((x, y))
}

/// Pencari tombol generik: aria-label diawali `prefix` ATAU teks
/// persis `text`, hanya yang rect-nya nyata (bukan 0x0 sheet
/// tertutup). Mengembalikan {found, x, y, disabled}.
fn find_button_script(aria_prefix: &str, text_exact: &str) -> String {
    format!(
        r#"(()=>{{const els=[...document.querySelectorAll('button,[role=menuitem],[role=menuitemradio],[role=option]')];const el=els.find(e=>{{const al=e.getAttribute('aria-label')||'';const t=(e.textContent||'').trim();const match={prefix_js}||{text_js};if(!match)return false;const r=e.getBoundingClientRect();return r.width>0&&r.height>0;}});if(!el)return JSON.stringify({{found:false}});const r=el.getBoundingClientRect();return JSON.stringify({{found:true,x:r.x+r.width/2,y:r.y+r.height/2,disabled:!!(el.disabled||el.getAttribute('aria-disabled')==='true'),label:(el.getAttribute('aria-label')||el.textContent||'').trim().slice(0,60)}});}})()"#,
        prefix_js = if aria_prefix.is_empty() {
            "false".to_string()
        } else {
            format!("al.includes({0})||t.includes({0})", serde_json::json!(aria_prefix))
        },
        text_js = if text_exact.is_empty() {
            "false".to_string()
        } else {
            format!("t==={}", serde_json::json!(text_exact))
        },
    )
}

/// Skrip pencari kolom prompt (dua kemungkinan aria-label).
const FIND_PROMPT_FIELD: &str = r#"(()=>{const f=[...document.querySelectorAll('[aria-label^="Deskripsikan video"],[aria-label^="Tentukan cara"]')].find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0;});if(!f)return JSON.stringify({found:false});const r=f.getBoundingClientRect();return JSON.stringify({found:true,x:r.x+r.width*0.25,y:r.y+r.height-14,text:f.textContent||''});})()"#;

fn set_stage(app: &AppHandle, job: &mut Job, stage: &str) {
    job.stage = stage.to_string();
    job.updated_at = now_unix();
    let _ = jobs::save_job(app, job);
}

/// Simpan log job ke folder hasil (pola nama sama seperti log
/// job Flow: akariu-log-<8 id>.txt).
fn flush_log(app: &AppHandle, job: &Job, ctx: &Ctx) {
    if !automation_store::load_settings(app).save_job_log {
        return;
    }
    let dir = automation_store::downloads_dir(app);
    let short: String = job.id.chars().take(8).collect();
    let path = dir.join(format!("akariu-log-{short}.txt"));
    let body = ctx.log.join("\n") + "\n";
    let _ = std::fs::write(path, body);
}

/// Titik masuk driver: dipanggil process_job untuk job
/// vids_clip. Ok(()) = klip jadi dan MP4 terunduh ke folder
/// hasil; Err(kode) = gagal dengan kode error vids_*.
pub fn run(app: &AppHandle, job: &mut Job) -> Result<(), String> {
    let settings = automation_store::load_settings(app);
    let mut ctx = Ctx {
        account_id: job.account_id.clone(),
        log: Vec::new(),
    };
    let result = run_steps(app, job, &settings, &mut ctx);
    // Zoom selalu dipulihkan ke setelan user (page_zoom),
    // berhasil maupun gagal — bukan ke 100%.
    let base_zoom = settings.page_zoom.clamp(0.5, 1.5);
    if clean_webview::set_zoom(job.account_id.clone(), base_zoom).is_ok() {
        ctx.log("zoom dipulihkan ke setelan user");
    }
    if let Err(code) = &result {
        ctx.log(&format!("GAGAL: {code}"));
    } else {
        ctx.log("SELESAI: klip terunduh ke folder hasil");
    }
    flush_log(app, job, &ctx);
    result
}

/// Kecilkan isi halaman (zoom out) bila viewport terlalu
/// sempit untuk editor Vids — meniru Ctrl+- manual: periksa
/// lebar viewport lebih dulu, turunkan zoom bertahap sampai
/// lebar efektif >= 1100px atau zoom mencapai 50%. Di lebar
/// 576px (aplikasi setengah layar) panel Buat menutupi
/// panggung dan tombol "Ukuran video" tidak tampil — zoom
/// 50-60% membuat semuanya terlihat tanpa mengubah ukuran
/// jendela aplikasi. Zoom dipulihkan di run(). Khusus Vids
/// (keputusan user 2026-12-04) — jangan dipakai untuk Flow.
fn fit_zoom(ctx: &mut Ctx, base_zoom: f64) {
    let read_width = |ctx: &mut Ctx| -> f64 {
        ctx.eval("(()=>JSON.stringify({ok:true,w:window.innerWidth}))()")
            .ok()
            .and_then(|v| v.get("w").and_then(|w| w.as_f64()))
            .unwrap_or(0.0)
    };
    let mut w = read_width(ctx);
    if w <= 0.0 || w >= 1100.0 {
        return;
    }
    let mut zoom = base_zoom;
    while w < 1100.0 && zoom > 0.5 {
        zoom = (zoom - 0.1).max(0.5);
        if clean_webview::set_zoom(ctx.account_id.clone(), zoom).is_err() {
            return;
        }
        sleep(1);
        w = read_width(ctx);
    }
    ctx.log(&format!(
        "viewport sempit ({w:.0}px efektif) — zoom diturunkan ke {:.0}%",
        zoom * 100.0
    ));
}

fn run_steps(
    app: &AppHandle,
    job: &mut Job,
    settings: &automation_store::AutomationSettings,
    ctx: &mut Ctx,
) -> Result<(), String> {
    // Parameter efektif job.
    let duration: u32 = if (3..=15).contains(&job.duration) {
        job.duration
    } else {
        settings.vids_duration.clamp(3, 15)
    };
    let aspect_word = if job.aspect_ratio.trim() == "16:9" {
        "Lanskap"
    } else {
        "Potret"
    };
    let resolution = if job.resolution.trim() == "1080p" {
        "1080p"
    } else {
        "720p"
    };
    ctx.log(&format!(
        "job {} akun {} durasi {} aspek {} resolusi {} berkas {}",
        job.id,
        job.account_id,
        duration,
        aspect_word,
        resolution,
        job.files.len()
    ));

    set_stage(app, job, "vids_opening");
    open_account(app, job, ctx)?;
    fit_zoom(ctx, settings.page_zoom.clamp(0.5, 1.5));

    set_stage(app, job, "vids_new_project");
    new_project(ctx, aspect_word)?;

    set_stage(app, job, "vids_panel");
    open_panel(ctx)?;

    if !job.files.is_empty() {
        set_stage(app, job, "vids_upload");
        upload_files(app, job, ctx)?;
    }

    set_stage(app, job, "vids_prompt");
    fill_prompt(job, ctx)?;

    set_stage(app, job, "vids_settings");
    apply_settings(app, duration, aspect_word, resolution, ctx)?;

    set_stage(app, job, "vids_generating");
    start_generation(app, ctx)?;
    wait_generation(app, ctx)?;

    set_stage(app, job, "vids_insert");
    insert_clip(ctx)?;

    // Ukuran adegan sudah dipasang + diverifikasi di
    // new_project lewat pilihan rasio layar sambutan, jadi
    // klip masuk ke adegan yang rasionya sama — tidak ada
    // langkah perbaikan orientasi sesudah sisipkan.

    set_stage(app, job, "vids_export");
    export_mp4(app, job, ctx)?;
    Ok(())
}

/// Buka akun bersih pada bounds bawaan (rumus yang sama dengan
/// endpoint /open API) lalu tunggu halamannya menjawab eval.
fn open_account(app: &AppHandle, job: &Job, ctx: &mut Ctx) -> Result<(), String> {
    let accounts = account_store::load_accounts_vec(app)?;
    let account = accounts
        .iter()
        .find(|a| a.id == job.account_id)
        .ok_or_else(|| "account_not_found".to_string())?;
    let url = account
        .url
        .clone()
        .filter(|u| !u.trim().is_empty())
        .unwrap_or_else(|| "https://vids.google.com".to_string());
    crate::api_server::open_clean_default_bounds(app, job.account_id.clone(), url)
        .map_err(|e| format!("vids_page_load_failed: {e}"))?;
    ctx.log("akun bersih dibuka, menunggu halaman menjawab");
    let deadline = Instant::now() + Duration::from_secs(45);
    loop {
        if ctx.eval_ok("document.title") {
            break;
        }
        if Instant::now() >= deadline {
            return Err("vids_page_load_failed".to_string());
        }
        sleep(2);
    }
    sleep(3);
    // Halaman error keluarga Docs ("Memuat masalah"): bersihkan
    // service worker + cache lalu muat ulang sekali (resep studi).
    let body = ctx
        .eval("document.body ? document.body.innerText.slice(0, 200) : ''")
        .ok()
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_default();
    if body.contains("Memuat masalah") {
        ctx.log("halaman 'Memuat masalah' — membersihkan SW/cache dan memuat ulang");
        let _ = ctx.eval(
            "(async()=>{try{const regs=await navigator.serviceWorker.getRegistrations();for(const r of regs)await r.unregister();}catch(e){} try{const keys=await caches.keys();for(const k of keys)await caches.delete(k);}catch(e){} return 'cleaned';})()",
        );
        let _ = clean_webview::reload(ctx.account_id.clone());
        sleep(6);
    }
    let href = ctx
        .eval("location.href")
        .ok()
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_default();
    if href.contains("accounts.google.com") {
        return Err("vids_not_logged_in".to_string());
    }
    ctx.log(&format!("halaman aktif: {href}"));
    Ok(())
}

/// Buat proyek baru dari beranda Vids (keputusan rancangan:
/// proyek baru per job). Bila akun terbuka di editor proyek
/// lama, kembali dulu ke beranda. Di layar sambutan, pilihan
/// rasio job diklik SEBELUM kartu "Buat video AI" — pilihan
/// itu mengatur ukuran adegan proyek (terbukti live
/// 2026-12-04) dan diverifikasi dari radio menu File.
fn new_project(ctx: &mut Ctx, aspect_word: &str) -> Result<(), String> {
    let href = ctx
        .eval("location.href")
        .ok()
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_default();
    if href.contains("/videos/d/") {
        ctx.log("akun terbuka di editor lama — kembali ke beranda Vids");
        clean_webview::navigate(ctx.account_id.clone(), "https://vids.google.com/".to_string())
            .map_err(|e| format!("vids_page_load_failed: {e}"))?;
        sleep(5);
    }
    // Cari templat "Video kosong" di beranda.
    let find_kosong = r#"(()=>{const els=[...document.querySelectorAll('div,button,a,[role=button]')].filter(e=>(e.textContent||'').trim()==='Video kosong');const vis=els.map(e=>({e,r:e.getBoundingClientRect()})).filter(o=>o.r.width>0&&o.r.height>0);if(!vis.length)return JSON.stringify({found:false});vis.sort((a,b)=>(a.r.width*a.r.height)-(b.r.width*b.r.height));const r=vis[0].r;return JSON.stringify({found:true,x:r.x+r.width/2,y:r.y+r.height/2});})()"#;
    let mut target: Option<(f64, f64)> = None;
    let deadline = Instant::now() + Duration::from_secs(40);
    while Instant::now() < deadline {
        if let Ok(value) = ctx.eval(find_kosong) {
            if let Some(p) = point(&value) {
                target = Some(p);
                break;
            }
        }
        // Beranda bisa saja menampilkan tombol masuk (belum login).
        let body = ctx
            .eval("document.body ? document.body.innerText.slice(0, 300) : ''")
            .ok()
            .and_then(|v| v.as_str().map(|s| s.to_string()))
            .unwrap_or_default();
        if body.contains("Memuat masalah") {
            return Err("vids_page_load_failed".to_string());
        }
        sleep(3);
    }
    let (x, y) = target.ok_or_else(|| {
        // Tidak menemukan "Video kosong": bila halaman justru
        // sudah editor kosong, lanjut; selain itu gagal muat.
        "vids_page_load_failed".to_string()
    })?;
    ctx.click(x, y, "templat Video kosong", "vids_page_load_failed")?;
    // Tunggu editor: URL /videos/d/ + toolbar klip AI hadir.
    let ready = ctx.wait_for(
        "(()=>{const ok=location.href.includes('/videos/d/')&&[...document.querySelectorAll('button')].some(e=>(e.getAttribute('aria-label')||'').includes('Buat klip video AI'));return JSON.stringify({ok});})()",
        45,
        3,
    );
    if !ready {
        return Err("vids_page_load_failed".to_string());
    }
    ctx.log("proyek baru terbuka di editor");
    sleep(2);
    // Layar sambutan: klik pilihan rasio job dulu, baru kartu
    // "Buat video AI". Bacaan radio sebelum masuk editor masih
    // nilai lama (pilihan belum teraplikasi) — urutan ini yang
    // terbukti; verifikasi dilakukan sesudah masuk.
    let card_script = r#"(()=>{const els=[...document.querySelectorAll('div,button,a,[role=button]')].filter(e=>(e.textContent||'').trim()==='Buat video AI');const vis=els.map(e=>({e,r:e.getBoundingClientRect()})).filter(o=>o.r.width>0&&o.r.height>0);if(!vis.length)return JSON.stringify({found:false});vis.sort((a,b)=>(a.r.width*a.r.height)-(b.r.width*b.r.height));const r=vis[0].r;return JSON.stringify({found:true,x:r.x+r.width/2,y:r.y+r.height/2});})()"#;
    if let Ok(card) = ctx.eval(card_script) {
        if let Some((cx, cy)) = point(&card) {
            let ratio_script = format!(
                r#"(()=>{{const els=[...document.querySelectorAll('div,button,a,[role=button],[role=radio]')].filter(e=>(e.textContent||'').trim()==={});const vis=els.map(e=>({{e,r:e.getBoundingClientRect()}})).filter(o=>o.r.width>0&&o.r.height>0);if(!vis.length)return JSON.stringify({{found:false}});vis.sort((a,b)=>(a.r.width*a.r.height)-(b.r.width*b.r.height));const r=vis[0].r;return JSON.stringify({{found:true,x:r.x+r.width/2,y:r.y+r.height/2}});}})()"#,
                serde_json::json!(aspect_word)
            );
            if let Ok(ratio) = ctx.eval(&ratio_script) {
                if let Some((rx, ry)) = point(&ratio) {
                    ctx.click(rx, ry, "pilihan rasio layar sambutan", "vids_settings_mismatch")?;
                    sleep(1);
                }
            }
            ctx.click(cx, cy, "kartu Buat video AI", "vids_panel_not_found")?;
            sleep(3);
        }
    }
    // Verifikasi ukuran adegan dari radio menu (tersembunyi di
    // DOM, terbaca tanpa membuka menu): "Potret 9:16" /
    // "Lanskap 16:9" harus aria-checked=true.
    let scene_label = if aspect_word == "Potret" {
        "Potret 9:16"
    } else {
        "Lanskap 16:9"
    };
    let scene_script = format!(
        r#"(()=>{{const el=[...document.querySelectorAll('[role=menuitemradio]')].find(e=>(e.textContent||'').trim()==={});return JSON.stringify({{ok:!!el&&el.getAttribute('aria-checked')==='true'}});}})()"#,
        serde_json::json!(scene_label)
    );
    if !ctx.wait_for(&scene_script, 12, 2) {
        ctx.log(&format!(
            "ukuran adegan tidak terverifikasi sebagai {scene_label}"
        ));
        return Err("vids_settings_mismatch".to_string());
    }
    ctx.log(&format!("ukuran adegan terverifikasi: {scene_label}"));
    Ok(())
}

/// Pastikan sheet panel Buat terbuka dengan geometri nyata.
fn open_panel(ctx: &mut Ctx) -> Result<(), String> {
    if ctx.eval(FIND_PROMPT_FIELD).ok().and_then(|v| point(&v)).is_some() {
        ctx.log("panel Buat sudah terbuka");
        return Ok(());
    }
    // Layar sambutan proyek baru ("Halo, ... Ayo mulai
    // berkreasi"): tombol toolbar TIDAK berfungsi sebelum kartu
    // "Buat video AI" diklik (terbukti Tahap C 2026-12-04 — job
    // pertama gagal vids_panel_not_found gara-gara ini). Kartu
    // adalah DIV dengan teks persis "Buat video AI".
    let card = ctx.eval(
        r#"(()=>{const els=[...document.querySelectorAll('div,button,a,[role=button]')].filter(e=>(e.textContent||'').trim()==='Buat video AI');const vis=els.map(e=>({e,r:e.getBoundingClientRect()})).filter(o=>o.r.width>0&&o.r.height>0);if(!vis.length)return JSON.stringify({found:false});vis.sort((a,b)=>(a.r.width*a.r.height)-(b.r.width*b.r.height));const r=vis[0].r;return JSON.stringify({found:true,x:r.x+r.width/2,y:r.y+r.height/2});})()"#,
    );
    if let Ok(value) = card {
        if let Some((x, y)) = point(&value) {
            ctx.click(x, y, "kartu Buat video AI", "vids_panel_not_found")?;
            sleep(3);
            if ctx.eval(FIND_PROMPT_FIELD).ok().and_then(|v| point(&v)).is_some() {
                ctx.log("panel Buat terbuka lewat kartu Buat video AI");
                return Ok(());
            }
        }
    }
    // Sheet tertutup: klik tombol toolbar "Buat klip video AI".
    let toolbar = ctx
        .eval(&find_button_script("Buat klip video AI", ""))
        .map_err(|e| format!("vids_panel_not_found: {e}"))?;
    if let Some((x, y)) = point(&toolbar) {
        ctx.click(x, y, "toolbar Buat klip video AI", "vids_panel_not_found")?;
        sleep(3);
    }
    if ctx.eval(FIND_PROMPT_FIELD).ok().and_then(|v| point(&v)).is_some() {
        ctx.log("panel Buat terbuka lewat toolbar");
        return Ok(());
    }
    // Formulir masih tertutup sebagai galeri inspirasi: "Luaskan".
    let expand = ctx
        .eval(&find_button_script("Luaskan", "Luaskan"))
        .unwrap_or(serde_json::Value::Null);
    if let Some((x, y)) = point(&expand) {
        ctx.click(x, y, "Luaskan formulir", "vids_panel_not_found")?;
        sleep(2);
    }
    if ctx.eval(FIND_PROMPT_FIELD).ok().and_then(|v| point(&v)).is_some() {
        ctx.log("panel Buat terbuka lewat Luaskan");
        return Ok(());
    }
    Err("vids_panel_not_found".to_string())
}

/// Pasang berkas satu per satu (disiplin picker Flow): klik
/// tambah bahan -> tunggu input file -> upload -> verifikasi
/// penghitung "N/3 dipilih" naik.
/// Dimensi piksel berkas gambar dari header berkas (JPEG/PNG),
/// tanpa dependensi tambahan. None bila format tidak dikenal —
/// verifikasi chip berkas itu jatuh ke mode jumlah saja.
fn image_dimensions(path: &std::path::Path) -> Option<(u32, u32)> {
    let data = std::fs::read(path).ok()?;
    if data.len() > 24 && data.starts_with(b"\x89PNG\r\n\x1a\n") {
        // IHDR: lebar/tinggi u32 big-endian pada offset 16/20.
        let w = u32::from_be_bytes(data[16..20].try_into().ok()?);
        let h = u32::from_be_bytes(data[20..24].try_into().ok()?);
        return Some((w, h));
    }
    if data.len() > 4 && data[0] == 0xFF && data[1] == 0xD8 {
        // JPEG: telusuri segmen sampai penanda SOF0/1/2 (FF C0-C2);
        // sesudah penanda + panjang segmen + presisi: tinggi lalu
        // lebar, u16 big-endian.
        let mut i = 2usize;
        while i + 9 < data.len() {
            if data[i] != 0xFF {
                i += 1;
                continue;
            }
            let marker = data[i + 1];
            if (0xC0..=0xC2).contains(&marker) {
                let h =
                    u16::from_be_bytes(data[i + 5..i + 7].try_into().ok()?) as u32;
                let w =
                    u16::from_be_bytes(data[i + 7..i + 9].try_into().ok()?) as u32;
                return Some((w, h));
            }
            if marker == 0x01 || (0xD0..=0xD9).contains(&marker) {
                i += 2;
                continue;
            }
            let len =
                u16::from_be_bytes(data[i + 2..i + 4].try_into().ok()?) as usize;
            if len < 2 {
                return None;
            }
            i += 2 + len;
        }
    }
    None
}

/// Skrip pembaca chip bahan di kolom prompt: daftar dimensi
/// natural <img> chip, urut sesuai urutan tempel, plus penghitung
/// sheet sebagai konteks. Chip adalah kebenaran dasar tempelan —
/// tetap ada sesudah sheet tertutup.
const CHIP_PROBE: &str = r#"(()=>{const f=document.querySelector('[aria-label^="Deskripsikan video"],[aria-label^="Tentukan cara"]');const chips=f?[...f.querySelectorAll('img')].map(i=>i.naturalWidth+'x'+i.naturalHeight):[];const t=document.body.innerText||'';const m=t.match(/(\d)\/3 dipilih/);return JSON.stringify({chips:chips,counter:m?parseInt(m[1]):0});})()"#;

/// Baca daftar dimensi chip bahan saat ini (urut tempel).
fn read_chips(ctx: &mut Ctx) -> Vec<String> {
    if let Ok(value) = ctx.eval(CHIP_PROBE) {
        if let Some(items) = value.get("chips").and_then(|v| v.as_array()) {
            return items
                .iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect();
        }
    }
    Vec::new()
}

/// Hasil tunggu chip: Pending = belum menempel (unggah ulang
/// layak dicoba); Fatal = ketidakcocokan identitas yang stabil
/// (unggah ulang tidak memperbaiki — job harus gagal sebelum
/// membakar kuota generate).
enum WaitChip {
    Pending(String),
    Fatal(String),
}

/// Tunggu chip ke-`want` menempel dengan identitas benar: jumlah
/// chip == want dan dimensi chip terakhir == dimensi berkas yang
/// baru diunggah (bila terbaca). Kecocokan maupun ketidakcocokan
/// wajib STABIL di dua bacaan berurutan — penghitung sheet
/// terbukti mendahului chip +/-1 dtk (gladi live 2026-12-05),
/// dan chip bisa sesaat tampil sebelum gambarnya selesai dimuat
/// ("0x0" = masih memuat, dianggap Pending).
fn wait_chip(
    ctx: &mut Ctx,
    want: usize,
    expected: Option<(u32, u32)>,
    timeout_secs: u64,
) -> Result<(), WaitChip> {
    let want_dim = expected.map(|(w, h)| format!("{w}x{h}"));
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    let mut last_state: Vec<String> = Vec::new();
    loop {
        let chips = read_chips(ctx);
        if chips.len() == want {
            let last = chips.last().cloned().unwrap_or_default();
            let loading = last == "0x0";
            let matches = !loading
                && match &want_dim {
                    Some(w) => &last == w,
                    None => true,
                };
            if matches {
                // Uji kestabilan sebelum menyatakan terpasang.
                sleep(2);
                if read_chips(ctx) == chips {
                    return Ok(());
                }
            } else if !loading && chips == last_state {
                // Dimensi stabil yang salah = gambar lain yang
                // menempel; unggah ulang tidak akan menolong.
                return Err(WaitChip::Fatal(format!(
                    "chip {want} berdimensi {last}, diharapkan {}",
                    want_dim.clone().unwrap_or_default()
                )));
            }
        } else if chips.len() > want && chips == last_state {
            return Err(WaitChip::Fatal(format!(
                "chip berlebih: {} terpasang, diharapkan {want}",
                chips.len()
            )));
        }
        last_state = chips.clone();
        if Instant::now() >= deadline {
            return Err(WaitChip::Pending(format!(
                "chip {want} belum menempel (terbaca: {})",
                chips.join(", ")
            )));
        }
        sleep(1);
    }
}

fn upload_files(app: &AppHandle, job: &Job, ctx: &mut Ctx) -> Result<(), String> {
    let input_dir = jobs::jobs_dir(app)?.join(&job.id).join("input");
    if job.files.is_empty() {
        return Ok(());
    }
    // Buka sheet bahan SEKALI: klik tombol tambah bisa tertelan
    // animasi sheet (terbukti Tahap C — klik pertama driver gagal,
    // klik manual sesudah panel diam berhasil), jadi coba sampai
    // 3x. Sesudah sheet terbuka, input file TETAP di DOM untuk
    // semua berkas berikutnya (terbukti: penghitung naik 1/3 ->
    // 2/3 -> 3/3 tanpa klik ulang).
    let input_probe =
        "(()=>JSON.stringify({ok:document.querySelectorAll('input[type=file]').length>0}))()";
    let mut opened = ctx.wait_for(input_probe, 2, 1);
    let mut attempt = 0;
    while !opened && attempt < 3 {
        attempt += 1;
        let add = ctx
            .eval(&find_button_script("Tambahkan avatar atau bahan", ""))
            .map_err(|e| format!("vids_upload_failed: {e}"))?;
        let (x, y) = point(&add).ok_or_else(|| "vids_upload_failed".to_string())?;
        ctx.click(x, y, "Tambahkan avatar atau bahan", "vids_upload_failed")?;
        sleep(1);
        if !ctx.wait_for(input_probe, 2, 1) {
            // Di sebagian akun klik itu membuka menu ubin: pilih Upload.
            let tile = ctx
                .eval(&find_button_script("", "Upload"))
                .unwrap_or(serde_json::Value::Null);
            if let Some((tx, ty)) = point(&tile) {
                ctx.click(tx, ty, "ubin Upload", "vids_upload_failed")?;
                sleep(1);
            }
        }
        opened = ctx.wait_for(input_probe, 6, 1);
        if !opened {
            ctx.log(&format!("input file belum muncul (percobaan {attempt}/3)"));
        }
    }
    if !opened {
        return Err("vids_upload_failed".to_string());
    }
    // Dimensi piksel tiap berkas masukan (dari header berkas di
    // disk): sidik jari untuk memverifikasi IDENTITAS chip yang
    // menempel, bukan sekadar jumlahnya.
    let expected_dims: Vec<Option<(u32, u32)>> = job
        .files
        .iter()
        .map(|name| image_dimensions(&input_dir.join(name)))
        .collect();
    for (index, name) in job.files.iter().enumerate() {
        let path = input_dir.join(name);
        let path_str = path.to_string_lossy().to_string();
        let want = index + 1;
        let expected = expected_dims[index];
        if expected.is_none() {
            ctx.log(&format!(
                "dimensi {name} tidak terbaca - verifikasi berkas {want} berdasar jumlah chip saja"
            ));
        }
        // Unggah + verifikasi identitas sebagai satu kesatuan
        // yang dicoba ulang sampai 3x: setFileInputFiles bisa
        // "berhasil" di atas node input sesaat yang sedang diganti
        // React sesudah berkas sebelumnya menempel (terbukti
        // Tahap C run 3). Verifikasi membaca CHIP di kolom prompt
        // (jumlah + dimensi natural chip terakhir): penghitung
        // sheet terbukti muncul +/-1 dtk SEBELUM chip final dan
        // tidak membuktikan gambar mana yang menempel - kegagalan
        // Premium_3/Premium_4 2026-12-05 (urutan salah, satu
        // hilang, satu ganda) lolos dari verifikasi hitung lama.
        // Ketidakcocokan identitas yang stabil = gagal permanen:
        // unggah ulang tidak memperbaikinya, dan generate dengan
        // bahan salah hanya membakar kuota.
        let mut attached = false;
        for attempt in 1..=3 {
            clean_webview::upload_files(
                ctx.account_id.clone(),
                vec![path_str.clone()],
                None,
            )
            .map_err(|e| format!("vids_upload_failed: {e}"))?;
            ctx.log(&format!(
                "berkas {want} dikirim (percobaan {attempt}), menunggu verifikasi"
            ));
            match wait_chip(ctx, want, expected, 12) {
                Ok(()) => {
                    attached = true;
                    break;
                }
                Err(WaitChip::Fatal(why)) => {
                    ctx.log(&format!(
                        "verifikasi berkas {want} gagal permanen: {why}"
                    ));
                    return Err("vids_upload_failed".to_string());
                }
                Err(WaitChip::Pending(why)) => {
                    ctx.log(&format!(
                        "berkas {want} percobaan {attempt}: {why}"
                    ));
                }
            }
            if attempt < 3 && !ctx.wait_for(input_probe, 2, 1) {
                // Sheet tertutup sebelum berkas menempel - buka lagi.
                if let Ok(add) = ctx.eval(&find_button_script(
                    "Tambahkan avatar atau bahan",
                    "",
                )) {
                    if let Some((x, y)) = point(&add) {
                        let _ = ctx.click(
                            x,
                            y,
                            "Tambahkan avatar atau bahan",
                            "vids_upload_failed",
                        );
                        sleep(2);
                    }
                }
            }
        }
        if !attached {
            return Err("vids_upload_failed".to_string());
        }
        ctx.log(&format!(
            "bahan {want} terverifikasi terpasang (identitas cocok)"
        ));
    }
    // Gerbang akhir: seluruh susunan chip harus persis urutan
    // berkas job - menangkap kesalahan yang lolos pemeriksaan per
    // berkas (mis. pertukaran antarberkas).
    let chips = read_chips(ctx);
    if chips.len() != job.files.len() {
        ctx.log(&format!(
            "gerbang akhir gagal: {} chip terpasang, diharapkan {}",
            chips.len(),
            job.files.len()
        ));
        return Err("vids_upload_failed".to_string());
    }
    for (i, dims) in expected_dims.iter().enumerate() {
        if let Some((w, h)) = dims {
            let want_dim = format!("{w}x{h}");
            if chips.get(i).map(|s| s.as_str()) != Some(want_dim.as_str()) {
                ctx.log(&format!(
                    "gerbang akhir gagal: chip {} berdimensi {}, diharapkan {}",
                    i + 1,
                    chips.get(i).cloned().unwrap_or_default(),
                    want_dim
                ));
                return Err("vids_upload_failed".to_string());
            }
        }
    }
    Ok(())
}

/// Normalisasi teks untuk verifikasi prompt: buang karakter
/// lebar-nol bawaan editor, buang label chip bahan (Gambar1..9),
/// dan rapikan semua rentang spasi/baris menjadi satu spasi.
fn normalize_prompt_text(s: &str) -> String {
    let mut t = s.replace(['\u{200b}', '\u{200c}', '\u{200d}', '\u{feff}'], "");
    for n in 1..=9 {
        t = t.replace(&format!("Gambar{n}"), " ");
    }
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Klik kolom prompt, tempel prompt lewat clipboard asli, lalu
/// verifikasi isi kolom memuat awal dan akhir teks prompt.
fn fill_prompt(job: &Job, ctx: &mut Ctx) -> Result<(), String> {
    let field = ctx
        .eval(FIND_PROMPT_FIELD)
        .map_err(|e| format!("vids_prompt_failed: {e}"))?;
    let (x, y) = point(&field).ok_or_else(|| "vids_prompt_failed".to_string())?;
    ctx.click(x, y, "kolom prompt", "vids_prompt_failed")?;
    sleep(1);
    clean_webview::paste_text(ctx.account_id.clone(), job.prompt.clone())
        .map_err(|e| format!("vids_prompt_failed: {e}"))?;
    sleep(1);
    let after = ctx
        .eval(FIND_PROMPT_FIELD)
        .map_err(|e| format!("vids_prompt_failed: {e}"))?;
    let text = after
        .get("text")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let prompt = job.prompt.trim();
    // Verifikasi sadar-chip: chip bahan (Gambar1..9) bisa menyisip di
    // batas teks dan editor menyisipkan karakter lebar-nol serta
    // memecah baris di sekitar chip, jadi teks mentah kolom TIDAK
    // pernah sama persis dengan prompt. Normalkan kedua sisi —
    // buang karakter lebar-nol, buang label chip, rapikan spasi —
    // lalu uji awal/akhir dari prompt yang SUDAH dinormalkan.
    // (Kasus legging (5), 2026-12-05: prompt utuh di kolom tetapi
    // susunan [Gambar1, Gambar2, TEKS, Gambar3] menolak 4 job.)
    let norm_text = normalize_prompt_text(&text);
    let norm_prompt = normalize_prompt_text(prompt);
    let head: String = norm_prompt.chars().take(24).collect();
    let tail: String = norm_prompt
        .chars()
        .rev()
        .take(24)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    if !norm_text.contains(&head) || (!tail.is_empty() && !norm_text.contains(&tail)) {
        ctx.log(&format!(
            "isi kolom sesudah tempel tidak cocok (awal ternormalkan: {}...)",
            norm_text.chars().take(40).collect::<String>()
        ));
        return Err("vids_prompt_failed".to_string());
    }
    ctx.log("prompt tertempel dan terverifikasi");
    Ok(())
}

/// Baca ringkasan setelan dari aria-label tombolnya:
/// "Setelan pembuatan: Omni, 720p, Potret, 10 detik".
fn read_summary(ctx: &mut Ctx) -> Result<String, String> {
    let value = ctx.eval(
        r#"(()=>{const b=[...document.querySelectorAll('button')].find(e=>(e.getAttribute('aria-label')||'').startsWith('Setelan pembuatan'));return b?b.getAttribute('aria-label'):'';})()"#,
    )?;
    Ok(value.as_str().unwrap_or("").to_string())
}

fn summary_matches(summary: &str, duration: u32, aspect_word: &str, resolution: &str) -> bool {
    let aspect_ok = summary.contains(aspect_word)
        || (aspect_word == "Potret" && summary.contains("Portrait"))
        || (aspect_word == "Lanskap" && summary.contains("Landscape"));
    let dur_ok = summary.contains(&format!("{duration} detik"))
        || summary.contains(&format!("{duration} seconds"))
        || summary.contains(&format!("{duration} second"));
    aspect_ok && dur_ok && summary.contains(resolution)
}

/// Terapkan durasi/aspek/resolusi lewat popup "Setelan
/// pembuatan", lalu baca balik ringasannya sebagai verifikasi.
fn apply_settings(
    app: &AppHandle,
    duration: u32,
    aspect_word: &str,
    resolution: &str,
    ctx: &mut Ctx,
) -> Result<(), String> {
    let before = read_summary(ctx).unwrap_or_default();
    ctx.log(&format!("setelan awal: {before}"));
    if summary_matches(&before, duration, aspect_word, resolution) {
        ctx.log("setelan sudah sesuai job — popup tidak dibuka");
        return Ok(());
    }
    let btn = ctx
        .eval(&find_button_script("Setelan pembuatan", ""))
        .map_err(|e| format!("vids_settings_mismatch: {e}"))?;
    let (x, y) = point(&btn).ok_or_else(|| "vids_settings_mismatch".to_string())?;
    ctx.click(x, y, "Setelan pembuatan", "vids_settings_mismatch")?;
    sleep(1);

    // --- Durasi: klik tepi slider selangkah demi selangkah. ---
    // Pencari terbukti live 2026-12-04: input[type=range] polos
    // (selektor role/aria-label tidak mengenai elemen ini).
    let slider_probe = r#"(()=>{const s=document.querySelector('input[type=range]');if(!s)return JSON.stringify({found:false});const r=s.getBoundingClientRect();let v=parseInt(s.value);if(isNaN(v)){const m=(s.getAttribute('aria-valuetext')||'').match(/\d+/);v=m?parseInt(m[0]):0;}return JSON.stringify({found:true,v:v,x:r.x,w:r.width,y:r.y+r.height/2});})()"#;
    let mut current: Option<u32> = None;
    for _ in 0..20 {
        let probe = ctx
            .eval(slider_probe)
            .map_err(|e| format!("vids_settings_mismatch: {e}"))?;
        if probe.get("found").and_then(|v| v.as_bool()) != Some(true) {
            return Err("vids_settings_mismatch".to_string());
        }
        let value = probe.get("v").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        current = Some(value);
        if value == duration {
            break;
        }
        let sx = probe.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let sw = probe.get("w").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let sy = probe.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let click_x = if value > duration { sx + 3.0 } else { sx + sw - 3.0 };
        ctx.click(click_x, sy, "tepi slider durasi", "vids_settings_mismatch")?;
        std::thread::sleep(Duration::from_millis(350));
    }
    if current != Some(duration) {
        // Slider menolak naik bisa berarti sisa kuota detik
        // akun tidak cukup untuk durasi job: halaman menaruh
        // teks tooltip "Melebihi sisa kuota Anda" di DOM
        // (tertangkap live 2026-12-04). Bedakan dari kegagalan
        // setelan biasa agar job berhenti sebagai kena batas.
        let quota = ctx.eval(
            r#"(()=>{const els=document.querySelectorAll('[role=tooltip],[title],[aria-label]');for(const e of els){const s=((e.getAttribute&&e.getAttribute('title'))||'')+' '+((e.getAttribute&&e.getAttribute('aria-label'))||'')+' '+(e.textContent||'');if(s.includes('Melebihi sisa kuota'))return JSON.stringify({ok:true});}return JSON.stringify({ok:false});})()"#,
        );
        if let Ok(value) = quota {
            if value.get("ok").and_then(|v| v.as_bool()) == Some(true) {
                ctx.log("tooltip kuota terlihat: Melebihi sisa kuota Anda");
                automation_store::mark_vids_limit(app, &ctx.account_id);
                return Err("vids_daily_limit".to_string());
            }
        }
        return Err("vids_settings_mismatch".to_string());
    }
    ctx.log(&format!("slider durasi terpasang {duration} dtk"));

    // --- Aspek: radio bernama persis "Potret"/"Lanskap". ---
    // Radio aspek TIDAK ber-aria-label (nama di textContent) —
    // pencari teks persis ini yang terbukti live 2026-12-04.
    let aspect_script = format!(
        r#"(()=>{{const word={};const els=[...document.querySelectorAll('[role=radio],label')];const el=els.find(e=>(e.textContent||'').trim()===word&&e.getBoundingClientRect().width>0);if(!el)return JSON.stringify({{found:false}});const r=el.getBoundingClientRect();const inp=el.querySelector('input[type=radio]');return JSON.stringify({{found:true,x:r.x+r.width/2,y:r.y+r.height/2,checked:el.getAttribute('aria-checked')==='true'||(inp?inp.checked:false)}});}})()"#,
        serde_json::json!(aspect_word)
    );
    let aspect = ctx
        .eval(&aspect_script)
        .map_err(|e| format!("vids_settings_mismatch: {e}"))?;
    if point(&aspect).is_none() {
        return Err("vids_settings_mismatch".to_string());
    }
    if aspect.get("checked").and_then(|v| v.as_bool()) != Some(true) {
        let (ax, ay) = point(&aspect).unwrap();
        ctx.click(ax, ay, "radio aspek", "vids_settings_mismatch")?;
        sleep(1);
    }

    // --- Resolusi: hanya bila ringkasan belum memuat target. ---
    if !before.contains(resolution) {
        let dropdown = ctx
            .eval(&find_button_script("Resolusi", ""))
            .unwrap_or(serde_json::Value::Null);
        if let Some((dx, dy)) = point(&dropdown) {
            ctx.click(dx, dy, "dropdown Resolusi", "vids_settings_mismatch")?;
            sleep(1);
            let item_script = format!(
                r#"(()=>{{const items=[...document.querySelectorAll('[role=menuitemradio],[role=option],[role=menuitem]')];const el=items.find(e=>(e.textContent||'').trim()==={});if(!el)return JSON.stringify({{found:false}});const r=el.getBoundingClientRect();return JSON.stringify({{found:true,x:r.x+r.width/2,y:r.y+r.height/2,disabled:el.getAttribute('aria-disabled')==='true'||el.getAttribute('aria-checked')==='true'}});}})()"#,
                serde_json::json!(resolution)
            );
            let item = ctx
                .eval(&item_script)
                .map_err(|e| format!("vids_settings_mismatch: {e}"))?;
            if point(&item).is_none() {
                return Err("vids_settings_mismatch".to_string());
            }
            // Item terpilih sudah membawa aria-checked — finder di
            // atas menandainya "disabled" semu; bedakan: bila teks
            // target tidak bisa diklik karena disabled sungguhan,
            // eval lanjutan di bawah yang memutuskan.
            let disabled = ctx
                .eval(&format!(
                    r#"(()=>{{const items=[...document.querySelectorAll('[role=menuitemradio],[role=option],[role=menuitem]')];const el=items.find(e=>(e.textContent||'').trim()==={});if(!el)return 'missing';if(el.getAttribute('aria-disabled')==='true')return 'disabled';if(el.getAttribute('aria-checked')==='true')return 'checked';return 'enabled';}})()"#,
                    serde_json::json!(resolution)
                ))
                .ok()
                .and_then(|v| v.as_str().map(|s| s.to_string()))
                .unwrap_or_default();
            match disabled.as_str() {
                "disabled" => {
                    // Tutup popup sebelum gagal agar panel bersih.
                    let _ = ctx.eval(&find_button_script("Setelan pembuatan", ""));
                    return Err("vids_resolution_unavailable".to_string());
                }
                "checked" => {
                    ctx.log("resolusi target sudah terpilih");
                }
                _ => {
                    let (ix, iy) = point(&item).unwrap();
                    ctx.click(ix, iy, "item resolusi", "vids_settings_mismatch")?;
                    sleep(1);
                }
            }
        }
    }

    // Tutup popup, baca balik ringkasan.
    let btn2 = ctx
        .eval(&find_button_script("Setelan pembuatan", ""))
        .map_err(|e| format!("vids_settings_mismatch: {e}"))?;
    if let Some((x2, y2)) = point(&btn2) {
        ctx.click(x2, y2, "tutup Setelan pembuatan", "vids_settings_mismatch")?;
        sleep(1);
    }
    let after = read_summary(ctx).unwrap_or_default();
    ctx.log(&format!("setelan sesudah: {after}"));
    if !summary_matches(&after, duration, aspect_word, resolution) {
        return Err("vids_settings_mismatch".to_string());
    }
    Ok(())
}

/// Pesan penolakan kebijakan di halaman Vids (ID/EN):
/// generate tidak akan pernah mulai/selesai bila pesan ini
/// tampil, jadi job harus berhenti cepat sebagai
/// vids_policy_rejected — BUKAN menunggu timeout (terbukti
/// 2026-12-06: satu job menunggu 10 menit penuh lalu gugur
/// sebagai vids_generation_timeout padahal pesan penolakan
/// tampil sejak awal). Penolakan adalah masalah ISI prompt,
/// bukan akun: tidak ada penanda akun yang dicatat.
fn policy_rejection(ctx: &mut Ctx) -> Option<String> {
    let probe = r#"(()=>{const body=(document.body.innerText||'').toLowerCase();const hit=['melanggar persyaratan','melanggar kebijakan','violate our policies','violates our policies','violate our terms','appears to violate'].find(p=>body.includes(p));return JSON.stringify({hit:hit||null});})()"#;
    let value = ctx.eval(probe).ok()?;
    value
        .get("hit")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

/// Klik tombol generate yang benar (aria-label "Buat",
/// textContent kosong, kanan bawah panel) dan pastikan progres
/// benar-benar mulai; di titik inilah generate tercatat.
fn start_generation(app: &AppHandle, ctx: &mut Ctx) -> Result<(), String> {
    let finder = r#"(()=>{const comp=document.querySelector('[role=complementary]');const scope=comp||document;const els=[...scope.querySelectorAll('button')].filter(e=>(e.getAttribute('aria-label')||'')==='Buat');const vis=els.map(e=>({e,r:e.getBoundingClientRect()})).filter(o=>o.r.width>0&&o.r.height>0);const icon=vis.find(o=>(o.e.textContent||'').trim()==='');const pick=icon||vis[vis.length-1];if(!pick)return JSON.stringify({found:false});const r=pick.r;return JSON.stringify({found:true,x:r.x+r.width/2,y:r.y+r.height/2,disabled:!!(pick.e.disabled||pick.e.getAttribute('aria-disabled')==='true')});})()"#;
    let btn = ctx
        .eval(finder)
        .map_err(|e| format!("vids_generation_failed: {e}"))?;
    let (x, y) = point(&btn).ok_or_else(|| "vids_generation_failed".to_string())?;
    if btn.get("disabled").and_then(|v| v.as_bool()) == Some(true) {
        return Err("vids_prompt_not_accepted".to_string());
    }
    ctx.click(x, y, "tombol Buat (generate)", "vids_generation_failed")?;
    // Progres harus terlihat (progressbar / teks wujudkan visi).
    let progress_script = "(()=>{const bars=document.querySelectorAll('[role=progressbar]').length;const t=document.body.innerText||'';return JSON.stringify({ok:bars>0||t.includes('Wujudkan visi')});})()";
    let mut started = ctx.wait_for(progress_script, 8, 1);
    if !started {
        if let Some(phrase) = policy_rejection(ctx) {
            ctx.log(&format!("pesan penolakan kebijakan terlihat: {phrase}"));
            return Err("vids_policy_rejected".to_string());
        }
        // Klik pertama kadang tertelan (pola terlihat berulang di
        // sesi manual 2026-12-04: slider, radio, dan Buat sendiri
        // masing-masing pernah butuh klik kedua) — cari tombolnya
        // lagi dan klik sekali lagi sebelum menyerah.
        ctx.log("progres belum tampak — klik Buat sekali lagi");
        if let Ok(btn2) = ctx.eval(finder) {
            if let Some((x2, y2)) = point(&btn2) {
                let _ = ctx.click(x2, y2, "tombol Buat (generate, ulang)", "vids_generation_failed");
            }
        }
        started = ctx.wait_for(progress_script, 20, 2);
    }
    if !started {
        if let Some(phrase) = policy_rejection(ctx) {
            ctx.log(&format!("pesan penolakan kebijakan terlihat: {phrase}"));
            return Err("vids_policy_rejected".to_string());
        }
        return Err("vids_generation_failed".to_string());
    }
    let count = automation_store::record_vids_generate(app, &ctx.account_id);
    ctx.log(&format!("generate dimulai (catatan hari ini: {count})"));
    Ok(())
}

/// Tunggu generate selesai: progressbar hilang + Sisipkan /
/// lencana hasil muncul. Pesan batas dan error halaman dipetakan
/// ke kode errornya.
fn wait_generation(app: &AppHandle, ctx: &mut Ctx) -> Result<(), String> {
    let snapshot = r#"(()=>{const comp=document.querySelector('[role=complementary]');const t=comp?(comp.innerText||''):'';const btns=[...document.querySelectorAll('button')].map(b=>(b.textContent||'').trim());const body=document.body.innerText||'';const limit=['mencapai batas','telah mencapai batas','batas pembuatan','melebihi sisa kuota','daily limit','reached your limit','too many videos'].find(p=>body.toLowerCase().includes(p));const err=['Terjadi error','Tidak dapat membuat','Gagal membuat'].find(p=>body.includes(p));const rej=['melanggar persyaratan','melanggar kebijakan','violate our policies','violates our policies','violate our terms','appears to violate'].find(p=>body.toLowerCase().includes(p));return JSON.stringify({bars:document.querySelectorAll('[role=progressbar]').length,sisipkan:btns.includes('Sisipkan'),badge:/\d+p • \d+:\d+/.test(t),batal:btns.includes('Batal'),limit:limit||null,err:err||null,rej:rej||null});})()"#;
    let deadline = Instant::now() + Duration::from_secs(10 * 60);
    loop {
        let value = ctx
            .eval(snapshot)
            .map_err(|e| format!("vids_generation_failed: {e}"))?;
        if let Some(rej) = value.get("rej").and_then(|v| v.as_str()) {
            ctx.log(&format!("pesan penolakan kebijakan terlihat: {rej}"));
            return Err("vids_policy_rejected".to_string());
        }
        if let Some(limit) = value.get("limit").and_then(|v| v.as_str()) {
            ctx.log(&format!("pesan batas Vids terlihat: {limit}"));
            automation_store::mark_vids_limit(app, &ctx.account_id);
            return Err("vids_daily_limit".to_string());
        }
        if let Some(err) = value.get("err").and_then(|v| v.as_str()) {
            ctx.log(&format!("error halaman saat generate: {err}"));
            return Err("vids_generation_failed".to_string());
        }
        let bars = value.get("bars").and_then(|v| v.as_u64()).unwrap_or(0);
        let done = bars == 0
            && (value.get("sisipkan").and_then(|v| v.as_bool()) == Some(true)
                || value.get("badge").and_then(|v| v.as_bool()) == Some(true));
        if done {
            ctx.log("generate selesai (Sisipkan/lencana hasil terlihat)");
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err("vids_generation_timeout".to_string());
        }
        sleep(10);
    }
}

/// Sisipkan klip ke timeline bila tombolnya ada, lalu pastikan
/// timeline memuat klip video.
fn insert_clip(ctx: &mut Ctx) -> Result<(), String> {
    // Pencari khusus panel: di tata letak lebar tombolnya
    // ber-aria-label "Sisipkan video"; di tata letak sempit
    // aria-label KOSONG dan teksnya persis "Sisipkan" (terbukti
    // Tahap C). Menu atas "Sisipkan" tidak boleh tertukar.
    let finder = r#"(()=>{const c=[...document.querySelectorAll('[role=complementary]')].find(e=>e.getBoundingClientRect().width>0);const scope=c||document;const bs=[...scope.querySelectorAll('button')];const b=bs.find(e=>(e.getAttribute('aria-label')||'').startsWith('Sisipkan video'))||bs.find(e=>(e.textContent||'').trim()==='Sisipkan');if(!b)return JSON.stringify({found:false});const r=b.getBoundingClientRect();return JSON.stringify({found:true,x:r.x+r.width/2,y:r.y+r.height/2});})()"#;
    let btn = ctx.eval(finder).unwrap_or(serde_json::Value::Null);
    if let Some((x, y)) = point(&btn) {
        ctx.click(x, y, "Sisipkan", "vids_insert_failed")?;
        sleep(3);
    } else {
        ctx.log("tombol Sisipkan tidak ada — klip diduga sudah di timeline");
    }
    // Verifikasi: adegan tidak lagi kosong. (Elemen <video>
    // pratinjau di panel tidak cukup — ia ada bahkan sebelum
    // klip disisipkan.)
    let has_clip = ctx.wait_for(
        "(()=>{const t=document.body.innerText||'';return JSON.stringify({ok:!t.includes('tidak memiliki objek')&&!t.includes('has no objects')});})()",
        15,
        2,
    );
    if !has_clip {
        return Err("vids_insert_failed".to_string());
    }
    ctx.log("klip terverifikasi ada di timeline");
    Ok(())
}

/// Nama batang (tanpa ekstensi) untuk berkas hasil job ini:
/// "vids-" + nama pilihan pengirim (job.result_name, mis.
/// nama folder bahan dari skrip batch) atau bawaan
/// vids-<8 id job>. Prefiks "vids-" membedakan hasil Vids
/// dari hasil Flow di folder hasil yang sama (keputusan
/// user 2026-12-06); nama yang sudah berprefiks "vids-"
/// tidak digandakan.
fn result_stem(job: &Job) -> String {
    let custom = job.result_name.trim();
    if custom.is_empty() {
        let short: String = job.id.chars().take(8).collect();
        format!("vids-{short}")
    } else if custom.to_lowercase().starts_with("vids-") {
        custom.to_string()
    } else {
        format!("vids-{custom}")
    }
}

/// Ekspor MP4: jalur normal (File -> Download -> Video MP4),
/// dan bila jalur normal gagal, penyelamatan aliran (rescue)
/// sebagai cadangan - lihat rescue_export.
fn export_mp4(app: &AppHandle, job: &Job, ctx: &mut Ctx) -> Result<(), String> {
    let stem = result_stem(job);
    // Catat URL pratinjau + bersihkan catatan resource SEBELUM
    // klik ekspor: rescue memakainya untuk membedakan URL
    // render ekspor (baru, bukan pratinjau) dari aliran
    // pratinjau itu sendiri.
    let preview_url = ctx
        .eval(r#"(()=>{const v=document.querySelector('video');return JSON.stringify({url:v?(v.currentSrc||v.src||''):''});})()"#)
        .ok()
        .and_then(|v| {
            v.get("url")
                .and_then(|u| u.as_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_default();
    let _ = ctx.eval(
        "(()=>{performance.clearResourceTimings();return JSON.stringify({ok:true});})()",
    );
    match export_mp4_normal(app, job, ctx, &stem) {
        Ok(()) => Ok(()),
        Err(e) => {
            ctx.log("ekspor normal gagal - mencoba penyelamatan aliran (rescue)");
            match rescue_export(app, ctx, &stem, &preview_url) {
                Ok(()) => Ok(()),
                Err(_) => Err(e),
            }
        }
    }
}

/// Jalur ekspor normal: File -> Download -> Video MP4 (.mp4),
/// tunggu berkas baru mendarat di folder hasil dan ukurannya
/// stabil, lalu ganti namanya menjadi <stem>.mp4.
fn export_mp4_normal(app: &AppHandle, job: &Job, ctx: &mut Ctx, stem: &str) -> Result<(), String> {
    let dir = automation_store::downloads_dir(app);
    let before: HashSet<String> = std::fs::read_dir(&dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| {
                    e.path()
                        .extension()
                        .map(|ext| ext.eq_ignore_ascii_case("mp4"))
                        .unwrap_or(false)
                })
                .map(|e| e.file_name().to_string_lossy().to_string())
                .collect()
        })
        .unwrap_or_default();

    let file_btn = ctx
        .eval(&find_button_script("", "File"))
        .unwrap_or(serde_json::Value::Null);
    let (fx, fy) = point(&file_btn).ok_or_else(|| "vids_export_failed".to_string())?;
    ctx.click(fx, fy, "menu File", "vids_export_failed")?;
    sleep(1);
    // Pencari menu WAJIB menyaring rect nyata (width>0):
    // item menu juga ada di DOM saat menu tertutup dengan
    // rect 0x0 di (0,0) — tanpa saringan, klik mendarat di
    // (0,0) dan ekspor gagal (terbukti run 4, log 2026-12-04:
    // "klik menu Download di (0,0)"). Versi tersaring ini yang
    // terbukti di ekspor manual sesi yang sama.
    let dl = ctx
        .eval(
            r#"(()=>{const items=[...document.querySelectorAll('[role=menuitem]')];const el=items.find(e=>(e.textContent||'').trim().startsWith('Download')&&e.getBoundingClientRect().width>0);if(!el)return JSON.stringify({found:false});const r=el.getBoundingClientRect();return JSON.stringify({found:true,x:r.x+r.width/2,y:r.y+r.height/2});})()"#,
        )
        .unwrap_or(serde_json::Value::Null);
    let (dx, dy) = point(&dl).ok_or_else(|| "vids_export_failed".to_string())?;
    ctx.click(dx, dy, "menu Download", "vids_export_failed")?;
    sleep(1);
    let mp4 = ctx.eval(
        r#"(()=>{const items=[...document.querySelectorAll('[role=menuitem]')];const el=items.find(e=>(e.textContent||'').includes('Video MP4')&&e.getBoundingClientRect().width>0);if(!el)return JSON.stringify({found:false});const r=el.getBoundingClientRect();return JSON.stringify({found:true,x:r.x+r.width/2,y:r.y+r.height/2});})()"#,
    )
    .unwrap_or(serde_json::Value::Null);
    let (mx, my) = point(&mp4).ok_or_else(|| "vids_export_failed".to_string())?;
    ctx.click(mx, my, "Video MP4 (.mp4)", "vids_export_failed")?;
    ctx.log("ekspor MP4 diminta, menunggu berkas di folder hasil");

    let deadline = Instant::now() + Duration::from_secs(3 * 60);
    let mut candidate: Option<(PathBufLike, u64)> = None;
    loop {
        // Berkas MP4 baru yang belum ada sebelum ekspor.
        let mut found: Option<(std::path::PathBuf, u64)> = None;
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let is_mp4 = path
                    .extension()
                    .map(|ext| ext.eq_ignore_ascii_case("mp4"))
                    .unwrap_or(false);
                if !is_mp4 {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().to_string();
                if before.contains(&name) {
                    continue;
                }
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                found = Some((path, size));
                break;
            }
        }
        if let Some((path, size)) = found {
            match &candidate {
                Some((prev_path, prev_size)) if *prev_path == path && *prev_size == size && size > 0 => {
                    // Ukuran stabil dua pindaian berurutan: unduhan tuntas.
                    let mut target = dir.join(format!("{stem}.mp4"));
                    let mut n = 2;
                    while target.exists() {
                        target = dir.join(format!("{stem}-{n}.mp4"));
                        n += 1;
                    }
                    match std::fs::rename(&path, &target) {
                        Ok(()) => {
                            ctx.log(&format!(
                                "berkas hasil: {} ({} byte)",
                                target.file_name().unwrap_or_default().to_string_lossy(),
                                size
                            ));
                            return Ok(());
                        }
                        Err(e) => {
                            ctx.log(&format!(
                                "PERINGATAN: gagal mengganti nama hasil ({e}); berkas asli tetap di folder hasil"
                            ));
                            return Ok(());
                        }
                    }
                }
                _ => {
                    candidate = Some((path, size));
                }
            }
        }
        if Instant::now() >= deadline {
            return Err("vids_export_failed".to_string());
        }
        sleep(3);
    }
}

/// Penanda tipe agar petunjuk kandidat terbaca jelas.
type PathBufLike = std::path::PathBuf;

/// Skrip rescue: pilih URL media di halaman (render ekspor
/// bila ada entri resource BARU selain URL pratinjau, selain
/// itu aliran pratinjau elemen video), ambil berkasnya via
/// fetch di halaman, lalu unduh sebagai blob lewat klik
/// jangkar <a download>. __PREV__/__NAME__ diganti dari Rust.
const RESCUE_START: &str = r#"(()=>{const prev=__PREV__;const res=performance.getEntriesByType('resource').filter(e=>/videoplayback|\.mp4(\?|$)/.test(e.name)).map(e=>e.name);const render=res.filter(u=>u!==prev).pop();const v=document.querySelector('video');const el=v?(v.currentSrc||v.src||''):'';const url=render||el;if(!url)return JSON.stringify({ok:false});const kind=render?'render':'pratinjau';window.__rdl={state:'fetch',kind:kind};fetch(url,{credentials:'include'}).then(r=>r.blob()).then(b=>{const a=document.createElement('a');a.href=URL.createObjectURL(b);a.download=__NAME__;document.body.appendChild(a);a.click();window.__rdl={state:'klik',kind:kind,size:b.size};}).catch(e=>{window.__rdl={state:'gagal',err:String(e).slice(0,60)};});return JSON.stringify({ok:true,kind:kind});})()"#;

/// Penyelamatan ekspor (Tahap E; seluruh mekanismenya terbukti
/// manual 2026-12-05): ekspor normal gagal -> ambil berkas
/// video dari DALAM halaman. URL bertanda tangan menolak akses
/// dari luar browser (403), tetapi fetch dari halaman berhasil
/// utuh; klik jangkar blob membuat handler unduhan WebView
/// bersih menyimpannya ke folder hasil dengan nama sasaran.
/// Yang terselamatkan bisa berupa render ekspor (bila URL-nya
/// sempat muncul) atau encode pratinjau (resolusi sama,
/// bitrate lebih ringan) - jenisnya ditulis ke log job.
fn rescue_export(
    app: &AppHandle,
    ctx: &mut Ctx,
    stem: &str,
    preview_url: &str,
) -> Result<(), String> {
    let dir = automation_store::downloads_dir(app);
    let mut file_name = format!("{stem}.mp4");
    let mut n = 2;
    while dir.join(&file_name).exists() {
        file_name = format!("{stem}-{n}.mp4");
        n += 1;
    }
    let start_script = RESCUE_START
        .replace("__PREV__", &serde_json::json!(preview_url).to_string())
        .replace("__NAME__", &serde_json::json!(file_name).to_string());
    let started = ctx.eval(&start_script).unwrap_or(serde_json::Value::Null);
    if started.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        ctx.log("rescue: tidak ada URL media di halaman");
        return Err("vids_export_failed".to_string());
    }
    let kind = started
        .get("kind")
        .and_then(|v| v.as_str())
        .unwrap_or("pratinjau")
        .to_string();
    ctx.log(&format!("rescue: mengambil berkas ({kind}) dari halaman"));
    // Tunggu fetch di halaman selesai dan klik unduh terjadi.
    let deadline_fetch = Instant::now() + Duration::from_secs(90);
    let mut clicked = false;
    loop {
        let st = ctx
            .eval("(()=>{const r=window.__rdl||{};return JSON.stringify({state:r.state||''});})()")
            .unwrap_or(serde_json::Value::Null);
        let state = st.get("state").and_then(|v| v.as_str()).unwrap_or("");
        if state == "klik" {
            clicked = true;
            break;
        }
        if state == "gagal" || Instant::now() >= deadline_fetch {
            break;
        }
        sleep(2);
    }
    if !clicked {
        ctx.log("rescue: fetch di halaman gagal / tidak selesai");
        return Err("vids_export_failed".to_string());
    }
    // Tunggu berkas mendarat di folder hasil, ukuran stabil.
    let target = dir.join(&file_name);
    let deadline = Instant::now() + Duration::from_secs(90);
    let mut last_size: u64 = 0;
    loop {
        let size = std::fs::metadata(&target).map(|m| m.len()).unwrap_or(0);
        if size > 0 && size == last_size {
            ctx.log(&format!(
                "berkas hasil (RESCUE {kind}): {file_name} ({size} byte)"
            ));
            return Ok(());
        }
        last_size = size;
        if Instant::now() >= deadline {
            ctx.log("rescue: berkas tidak mendarat di folder hasil");
            return Err("vids_export_failed".to_string());
        }
        sleep(3);
    }
}
