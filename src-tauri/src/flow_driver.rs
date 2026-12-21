// ============================================================
// Driver Flow (mode job video: "assets_to_video" dan
// "text_to_video") — AkariuMulti, Tahap B (2026-12-04).
//
// Port flow_script.js (v2.27) ke driver Rust di atas primitif
// CDP akun wry (Tahap A, wry_cdp): eval bernilai balik, klik
// bezier menyerupai manual, paste clipboard asli, upload CDP.
// Alasan port (keputusan user 2026-12-04): klik/paste skrip
// halaman bersifat sintetis (isTrusted=false) dan diduga ikut
// memicu peringatan "aktivitas tidak biasa"; driver membuat
// semua AKSI lewat peristiwa tepercaya CDP, dan eval hanya
// MEMBACA keadaan halaman (mencari elemen, membaca teks/teks
// kredit/judul kartu) — tidak mengklik, tidak mengubah nilai.
//
// Dua pengecualian yang dinyatakan terang-terangan:
//   1. Penjaga dialog berkas (installFileDialogGuard versi
//      skrip): satu-satunya suntikan perilaku — menahan dialog
//      file OS saat tombol "Upload media" diklik, supaya input
//      berkas bisa dipasangi lewat CDP. Terbukti live
//      2026-12-04 malam (resep guard + /upload di halaman
//      segar); pencegatan Page.fileChooserOpened TIDAK bekerja
//      di WebView2 dan kodenya sudah dihapus.
//   2. scrollIntoView/gulir galeri di dalam eval baca: setara
//      gulir manual, diperlukan agar elemen yang akan diklik
//      benar-benar berada di dalam viewport (klik CDP tidak
//      bisa mencapai elemen di luar viewport).
//
// Disiplin yang dipertahankan persis dari flow_script v2.27:
// gerbang komposer (chip asing = berhenti; chip cocok persis
// = pakai ulang), picker seleksi-tunggal (satu berkas per
// siklus, Telusuri aset, identitas aset = src /asb/<id>,
// verifikasi chip baru per berkas), baca biaya + saldo sebelum
// generate + gerbang insufficient_credits, potret judul galeri
// yang stabil sebelum generate, target unduh = judul baru
// (dibatasi count job, maks 2 percobaan per kartu, item menu
// harus yang BARU muncul dan teksnya persis "Download"),
// deteksi peringatan akun di titik-titik yang sama, mode
// UJIUPLOAD (berhenti sesudah tempel terverifikasi).
//
// Perbaikan khas driver: keberhasilan unduh diverifikasi dari
// folder hasil (berkas baru yang ukurannya stabil), bukan
// sekadar klik menu terkirim seperti di skrip.
//
// Cakupan Tahap B: assets_to_video + text_to_video. Mode lain
// (frames_to_video, mode gambar) tetap lewat flow_script —
// process_job memilih driver hanya untuk dua mode ini.
// frames menyusul memakai modul upload yang sama (penempatan
// slot Awal/Akhir berbeda, pengantaran berkasnya sama).
//
// Kode error job: flow_page_load_failed, flow_settings_failed,
// insufficient_credits, flow_composer_dirty, flow_upload_failed,
// flow_prompt_failed, flow_generate_failed, flow_no_result,
// flow_download_failed, account_warned.
// ============================================================

use std::collections::HashSet;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tauri::AppHandle;

use crate::automation_store;
use crate::jobs::{self, Job};
use crate::wry_cdp;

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

fn sleep_ms(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

/// Tidur acak pendek (meniru jsleep skrip): tempo mikro di
/// antara klik setelan supaya tidak metronom.
fn jsleep(min_ms: u64, max_ms: u64) {
    let span = max_ms.saturating_sub(min_ms).max(1);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    sleep_ms(min_ms + nanos % span);
}

/// Konteks satu job Flow: pegangan aplikasi, akun, dan log
/// langkah (diakhiri ke folder hasil sebagai akariu-log-<id>.txt,
/// pola yang sama dengan driver Vids).
struct Ctx {
    app: AppHandle,
    account_id: String,
    log: Vec<String>,
}

impl Ctx {
    fn log(&mut self, message: &str) {
        let line = format!("[{}] {}", now_hms(), message);
        eprintln!("[akariumulti-flow] {line}");
        self.log.push(line);
    }

    /// Eval baca bernilai balik (wry_cdp). Skrip selalu
    /// mengembalikan JSON.stringify(...); uraikan dua lapis
    /// seperti Ctx driver Vids.
    fn eval(&self, script: &str) -> Result<serde_json::Value, String> {
        let raw = wry_cdp::eval_value(&self.app, self.account_id.clone(), script.to_string())?;
        let first: serde_json::Value =
            serde_json::from_str(&raw).unwrap_or(serde_json::Value::Null);
        if let Some(inner_text) = first.as_str() {
            if let Ok(inner) = serde_json::from_str::<serde_json::Value>(inner_text) {
                return Ok(inner);
            }
        }
        Ok(first)
    }

    /// Klik bezier menyerupai manual pada titik hasil eval.
    fn click_pt(&mut self, value: &serde_json::Value, what: &str, err: &str) -> Result<(), String> {
        let (x, y) = point(value).ok_or_else(|| format!("{err}: titik {what} tidak terbaca"))?;
        self.click(x, y, what, err)
    }

    fn click(&mut self, x: f64, y: f64, what: &str, err: &str) -> Result<(), String> {
        self.log(&format!("klik {what} di ({x:.0},{y:.0})"));
        wry_cdp::human_click(&self.app, self.account_id.clone(), x, y)
            .map_err(|e| format!("{err}: {e}"))
    }

    /// Tunggu kondisi eval sampai benar atau batas waktu habis.
    fn wait_for(&mut self, script: &str, timeout_secs: u64, poll_ms: u64) -> bool {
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
            sleep_ms(poll_ms);
        }
    }

    /// Paste teks asli (clipboard + Ctrl+V CDP) ke elemen yang
    /// sedang fokus.
    fn paste(&mut self, text: &str, err: &str) -> Result<(), String> {
        wry_cdp::paste_text(&self.app, self.account_id.clone(), text.to_string())
            .map_err(|e| format!("{err}: {e}"))
    }
}

/// Titik tengah {x, y} dari hasil eval pencari; menolak titik
/// (0,0)/negatif (elemen tersembunyi ber-rect 0x0) — pengaman
/// yang sama seperti driver Vids (kasus menu Download run 4).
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

fn set_stage(app: &AppHandle, job: &mut Job, stage: &str) {
    job.stage = stage.to_string();
    job.updated_at = now_unix();
    let _ = jobs::save_job(app, job);
}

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

// ============================================================
// Prelud JS BACA-SAJA: port fungsi bantu flow_script v2.27.
// Semua fungsi di sini hanya membaca DOM dan mengembalikan
// data/elemen; pemanggil memetakan elemen ke titik {x,y} di
// dalam ekspresi eval yang sama sebelum JSON.stringify.
// ============================================================
const PRELUDE: &str = r#"
const ctext=e=>{if(!e)return '';const a=(e.getAttribute('aria-label')||'').replace(/\\s+/g,' ').trim();if(a)return a;let t=(e.textContent||'').replace(/\s+/g,' ').trim();const glues=['play_circle','videocam','movie','image'];for(const g of glues){if(t.indexOf(g)===0&&t.length>g.length&&/[A-Z]/.test(t.charAt(g.length))){t=t.slice(g.length).trim();break;}}if(t)return t;return (e.innerText||'').replace(/\s+/g,' ').trim();};
const pt=e=>{if(!e)return null;const r=e.getBoundingClientRect();if(r.width<=0||r.height<=0)return null;const jx=(Math.random()*2-1)*0.32*(r.width/2);const jy=(Math.random()*2-1)*0.32*(r.height/2);return {x:r.x+r.width/2+jx,y:r.y+r.height/2+jy};};
const byAria=p=>[...document.querySelectorAll('button')].find(e=>(e.getAttribute('aria-label')||'').includes(p));
const radioByText=p=>[...document.querySelectorAll('button[role="radio"]')].find(e=>(e.innerText||'').includes(p));
const radioChecked=p=>{const r=radioByText(p);return !!r&&r.getAttribute('aria-checked')==='true';};
const pickerOptions=()=>[...document.querySelectorAll('[role="option"]')];
const nameCore=n=>{let s=(n||'').toLowerCase();s=s.replace(/\.(png|jpe?g|webp|gif|mp4|mov)$/,'');s=s.replace(/[^a-z0-9]+/g,'');return s;};
const optionSrc=e=>{try{const im=e&&e.querySelector?e.querySelector('img'):null;return im?(im.src||im.currentSrc||''):'';}catch(err){return '';}};
const findOptionFor=(name,pool)=>{const list=pool||pickerOptions();const full=(name||'').toLowerCase();let m=list.find(e=>ctext(e).toLowerCase().includes(full));if(m)return m;const core=nameCore(name);if(!core)return null;const scored=list.map(e=>{const t=ctext(e).toLowerCase().replace(/\s+(gambar|video)$/,'');return {e:e,c:nameCore(t)};}).filter(x=>x.c&&(x.c.includes(core)||core.includes(x.c)));scored.sort((a,b)=>Math.abs(a.c.length-core.length)-Math.abs(b.c.length-core.length));return scored.length?scored[0].e:null;};
const composerImgs=()=>{const box=document.querySelector('div[role="textbox"]');const out=[];let el=box;for(let i=0;i<6&&el;i++){el=el.parentElement;if(el){[...el.querySelectorAll('img')].forEach(im=>{const s=im.src||im.currentSrc||'';if(s&&out.indexOf(s)<0)out.push(s);});}}return out;};
const blobIdOf=s=>{if(!s)return '';const m=/\/asb\/([^=]+)/.exec(s);return m?m[1]:s;};
const galleryNameByBlob=()=>{const map={};const all=document.querySelectorAll('body *');for(let i=0;i<all.length;i++){const e=all[i];if(e.children.length>0)continue;const t=ctext(e);if(!t||t.length>120)continue;if(!/\.(png|jpe?g|webp|mp4|mov)$/i.test(t))continue;let n=e;let found=null;for(let lv=0;lv<6&&n&&!found;lv++){n=n.parentElement;if(n)found=n.querySelector('img');}if(found){const b=blobIdOf(found.src);if(b&&!map[b])map[b]=t;}}return map;};
const durationDisplay=()=>{let found=null;[...document.querySelectorAll('div, span, p, label')].forEach(el=>{if(found!==null||el.children.length>0)return;const t=(el.textContent||'').replace(/\s+/g,' ').trim();const m=/^(\d+)\s*Dtk$/i.exec(t);if(m)found=parseInt(m[1],10);});return found;};
const CHROME_TITLES={'Ciutkan':1,'Semua media':1,'Gambar':1,'Video':1,'Karakter':1,'Adegan':1,'Upload':1,'Favorit':1,'Gunakan kembali perintah':1,'Opsi lainnya':1,'Beranda':1,'Telusuri':1,'Setelan':1,'Bantuan produk':1};
const ICON_WORDS={image:1,videocam:1,movie:1,play_circle:1,dashboard:1,accessibility_new:1,drive_folder_upload:1,folder:1,delete:1,add:1,search:1,help:1,settings_2:1,more_vert:1,home:1,filter_list:1,spark_off:1,arrow_forward:1,push_pin:1,keyboard_arrow_up:1,keyboard_return:1,favorite:1,redo:1,download:1,share:1,edit:1,flag:1,content_copy:1,video_library:1,photo_library:1,play_movies:1,add_2:1,left_panel_close:1};
const mediaCards=()=>{const btns=[...document.querySelectorAll('button')];const cards=[];btns.forEach((b,i)=>{if((b.getAttribute('aria-label')||'')!=='Favorit')return;const prev=btns[i-1];let title=prev?ctext(prev):'';const firstWord=title.split(' ')[0];if(ICON_WORDS[firstWord]||(/^[a-z0-9_]+$/.test(firstWord)&&firstWord.indexOf('_')>=0&&firstWord.indexOf('.')<0)){title=title.slice(firstWord.length).trim();}if(!title||CHROME_TITLES[title])return;if(title.indexOf('Ciutkan')>=0)return;if(/^[a-z0-9_]+$/.test(title)&&title.indexOf('.')<0)return;let opt=null;for(let j=i;j<Math.min(btns.length,i+4);j++){if((btns[j].getAttribute('aria-label')||'')==='Opsi lainnya'){opt=btns[j];break;}}if(opt)cards.push({title:title,opt:opt,btn:prev,tile:b.closest('FLOW-GRID-TILE-CONTAINER')});});return cards;};
const previewTarget=()=>{const btns=[...document.querySelectorAll('button')];for(let i=0;i<btns.length;i++){if((btns[i].getAttribute('aria-label')||'')!=='Favorit')continue;const prevTx=i>0?(btns[i-1].innerText||'').replace(/\s+/g,' ').trim():'';const prevIsTitle=prevTx&&!CHROME_TITLES[prevTx]&&prevTx.indexOf('Ciutkan')<0&&!/^[a-z0-9_]+$/.test(prevTx);if(prevIsTitle)continue;let opt=null;let j=i;for(;j<Math.min(btns.length,i+4);j++){if((btns[j].getAttribute('aria-label')||'')==='Opsi lainnya'){opt=btns[j];break;}}if(!opt)continue;let title='';for(let k=j+1;k<Math.min(btns.length,j+3);k++){const tx=ctext(btns[k]);if(tx){title=tx;break;}}if(title)return {title:title,opt:opt};}return null;};
const newTitleTargets=before=>{const out=[];const btns=[...document.querySelectorAll('button')];for(let i=0;i<btns.length;i++){const tx=ctext(btns[i]);if(!tx||before[tx])continue;const bareTx=tx.replace(/^(play_circle|videocam|movie|image)\s+/,'');if(bareTx.length<10||bareTx.indexOf(' ')<0)continue;if(CHROME_TITLES[tx]||tx.indexOf('Ciutkan')>=0)continue;let opt=null;for(let k=i-1;k>=Math.max(0,i-3)&&!opt;k--){if((btns[k].getAttribute('aria-label')||'')==='Opsi lainnya')opt=btns[k];}for(let j=i+1;j<Math.min(btns.length,i+5)&&!opt;j++){if((btns[j].getAttribute('aria-label')||'')==='Opsi lainnya')opt=btns[j];}if(opt)out.push({title:tx,opt:opt,btn:btns[i],tile:btns[i].closest('FLOW-GRID-TILE-CONTAINER')});}return out;};
"#;

/// Bungkus ekspresi utama dengan prelud dan kembalikan string
/// JSON (kontrak eval_value).
fn script(main: &str) -> String {
    format!("(()=>{{ {PRELUDE} return JSON.stringify(({main})); }})()")
}

/// Skrip boolean sederhana tanpa prelud.
fn bool_script(main: &str) -> String {
    format!("(()=>JSON.stringify(!!({main})))()")
}

// ============================================================
// Parameter efektif job (kolom job kosong -> bawaan panel),
// pola yang sama seperti driver Vids membaca setelannya.
// ============================================================
struct Params {
    model: String,
    ratio: String,
    resolution: String,
    duration: u32,
    count: u32,
    download_resolution: String,
}

fn effective_params(job: &Job, settings: &automation_store::AutomationSettings) -> Params {
    Params {
        model: if job.model.is_empty() { settings.vid_model.clone() } else { job.model.clone() },
        ratio: if job.aspect_ratio.is_empty() { settings.vid_ratio.clone() } else { job.aspect_ratio.clone() },
        resolution: if job.resolution.is_empty() { settings.vid_resolution.clone() } else { job.resolution.clone() },
        duration: if job.duration == 0 { settings.vid_duration } else { job.duration },
        count: if job.count == 0 { settings.vid_count.max(1) } else { job.count },
        download_resolution: if job.download_resolution.is_empty() {
            settings.vid_download_resolution.clone()
        } else {
            job.download_resolution.clone()
        },
    }
}

/// Titik masuk driver: dipanggil process_job untuk job Flow
/// mode video bila setelan flow_engine = "driver".
pub fn run(app: &AppHandle, job: &mut Job) -> Result<(), String> {
    let settings = automation_store::load_settings(app);
    let mut ctx = Ctx {
        app: app.clone(),
        account_id: job.account_id.clone(),
        log: Vec::new(),
    };
    let result = run_steps(app, job, &settings, &mut ctx);
    match &result {
        Err(code) => ctx.log(&format!("GAGAL: {code}")),
        Ok(()) => ctx.log("SELESAI: job Flow tuntas lewat driver"),
    }
    flush_log(app, job, &ctx);
    result
}

/// Penjaga zoom viewport Flow: bila lebar efektif halaman
/// terlalu sempit (<1000px CSS, mis. jendela separuh layar
/// zoom 70%), kecilkan zoom akun ini sampai lebar efektif
/// ±1080px selama job, lalu pulihkan zoom setelan user saat
/// job selesai (Drop). Layout sempit terbukti mematahkan
/// pembacaan menu kartu/editor (Rojanzumas 2026-12-11,
/// viewport ±800px; geometri ±1023px terbukti bekerja).
/// Padanan aturan zoom Vids, kini untuk Flow atas keputusan
/// user 2026-12-11.
struct ZoomGuard {
    app: AppHandle,
    account_id: String,
    restore: Option<f64>,
}

impl Drop for ZoomGuard {
    fn drop(&mut self) {
        if let Some(z) = self.restore {
            crate::webview_manager::set_account_zoom(&self.app, &self.account_id, z);
        }
    }
}

fn ensure_flow_viewport(
    ctx: &mut Ctx,
    settings: &automation_store::AutomationSettings,
) -> ZoomGuard {
    let mut guard = ZoomGuard {
        app: ctx.app.clone(),
        account_id: ctx.account_id.clone(),
        restore: None,
    };
    let read_width = |ctx: &mut Ctx| -> f64 {
        ctx.eval("(()=>JSON.stringify(window.innerWidth||0))()")
            .ok()
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0)
    };
    let width = read_width(ctx);
    if width <= 0.0 || width >= 1000.0 {
        return guard;
    }
    let current = settings.page_zoom.clamp(0.5, 1.5);
    let needed = (current * width / 1080.0).clamp(0.4, current);
    if needed >= current - 0.01 {
        return guard;
    }
    crate::webview_manager::set_account_zoom(&ctx.app, &ctx.account_id, needed);
    guard.restore = Some(current);
    sleep_ms(700);
    let after = read_width(ctx);
    ctx.log(&format!(
        "viewport sempit ({width:.0}px): zoom job dikecilkan {current:.2} -> {needed:.2}, lebar efektif kini {after:.0}px (dipulihkan sesudah job)"
    ));
    guard
}

fn run_steps(
    app: &AppHandle,
    job: &mut Job,
    settings: &automation_store::AutomationSettings,
    ctx: &mut Ctx,
) -> Result<(), String> {
    let params = effective_params(job, settings);
    let test_upload = job.prompt.starts_with("UJIUPLOAD:");
    let observe = job.prompt.starts_with("OBS:");
    let prompt_text = if observe {
        job.prompt[4..].trim().to_string()
    } else {
        job.prompt.clone()
    };

    // 1) Buka akun + masuk editor.
    set_stage(app, job, "flow_opening");
    jobs::open_account_on_main_thread(app, &job.account_id)?;
    sleep_ms(1200);
    // Lebarkan layout efektif bila viewport sempit; zoom
    // dipulihkan otomatis saat job selesai (Drop).
    let _zoom_guard = ensure_flow_viewport(ctx, settings);
    guard_no_popup(ctx)?;
    guard_rights_dialog(ctx);
    guard_cookie_bar(ctx)?;
    open_editor(ctx)?;
    guard_no_popup(ctx)?;
    guard_rights_dialog(ctx);
    guard_cookie_bar(ctx)?;
    abort_if_warned(app, ctx, "sesudah editor terbuka")?;

    // 2) Setelan generate (panel setelan Flow).
    set_stage(app, job, "flow_settings");
    apply_settings(ctx, job, &params)?;

    // 3) Kredit: biaya terbaca selagi panel terbuka, lalu panel
    // ditutup dan saldo dibaca dari panel akun.
    set_stage(app, job, "flow_credits");
    let cost = read_credit_cost(ctx);
    close_settings(ctx);
    let balance = read_credit_balance(ctx);
    if let Some(c) = cost {
        ctx.log(&format!("kredit: biaya generate {c} kredit"));
    } else {
        ctx.log("kredit: label biaya tidak terbaca (dilanjutkan)");
    }
    if let (Some(c), Some(b)) = (cost, &balance) {
        if c > b.0 {
            let _ = automation_store::record_credits(app, &job.account_id, Some(b.0), Some(c), &b.1);
            return Err(format!(
                "insufficient_credits: biaya {c} kredit > sisa {} kredit",
                b.0
            ));
        }
    }
    if balance.is_some() || cost.is_some() {
        let (bal, refr) = balance.clone().unwrap_or((0, String::new()));
        let _ = automation_store::record_credits(
            app,
            &job.account_id,
            if balance.is_some() { Some(bal) } else { None },
            cost,
            &refr,
        );
    }

    // 4) Bahan: gerbang komposer + tempel satu per satu.
    let input_dir = jobs::jobs_dir(app)?.join(&job.id).join("input");
    let file_paths: Vec<(String, String)> = job
        .files
        .iter()
        .map(|name| {
            (
                name.clone(),
                input_dir.join(name).to_string_lossy().to_string(),
            )
        })
        .collect();
    if !file_paths.is_empty() {
        set_stage(app, job, "flow_upload");
        attach_files(ctx, &file_paths)?;
    } else {
        // Job tanpa bahan pun tidak boleh mewarisi chip asing.
        let chips = composer_imgs(ctx)?;
        if !chips.is_empty() {
            return Err(format!(
                "flow_composer_dirty: komposer tidak kosong ({} chip) untuk job tanpa bahan",
                chips.len()
            ));
        }
    }
    if test_upload {
        ctx.log("MODE UJI UPLOAD: berhenti sesudah tempel terverifikasi (tanpa bakar kredit)");
        return Ok(());
    }

    // 5) Prompt lewat paste asli.
    set_stage(app, job, "flow_prompt");
    fill_prompt(ctx, &prompt_text)?;

    // 6) Potret galeri, generate, tunggu, unduh.
    set_stage(app, job, "flow_generating");
    generate_and_download(app, job, settings, ctx, &params, observe)?;

    // 7) Baca ulang saldo untuk kalibrasi catatan panel.
    if let Some(b) = read_credit_balance(ctx) {
        let _ = automation_store::record_credits(app, &job.account_id, Some(b.0), None, &b.1);
    }
    Ok(())
}

/// Buka editor: tunggu kotak prompt; bila masih di daftar
/// proyek, klik kartu proyek pertama (atau tombol buat).
/// Teks ringkas popup modal yang sedang menutupi layar Flow
/// (elemen [role=dialog] yang terlihat), atau None bila tidak
/// ada. Popup semacam ini — mis. pengumuman "log perubahan"
/// sesudah Flow berubah versi — punya lapisan penutup se-layar
/// yang menelan semua klik, jadi job pasti gagal membingungkan
/// bila diteruskan (terbukti 2026-12-05 di Gisanvutin: konten
/// popupnya kosong, tombolnya tidak merespons klik otomatis,
/// dan job mati di "panel setelan tidak tampil").
fn visible_dialog(ctx: &mut Ctx) -> Option<String> {
    let v = ctx
        .eval("(()=>{const d=[...document.querySelectorAll('[role=\"dialog\"]')].find(e=>e.getBoundingClientRect().width>0);if(!d)return JSON.stringify({found:false});let t=(d.textContent||'').replace(/\\s+/g,' ').trim();if(t.length>110)t=t.slice(0,110)+'...';return JSON.stringify({found:true,text:t});})()")
        .ok()?;
    if v.get("found").and_then(|x| x.as_bool()) != Some(true) {
        return None;
    }
    let t = v
        .get("text")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    Some(if t.is_empty() {
        "(popup tanpa teks)".to_string()
    } else {
        t
    })
}

/// Pesan galat baku bila job terhalang popup: menyebut isi
/// popupnya dan persis apa yang harus dilakukan pemilik akun.
/// Anatomi popup log perubahan (terbukti live 2026-12-05 di
/// Rojanzumas): komponen FLOW-CHANGE-LOG-MODAL, isinya iframe
/// lintas-asal gstatic.com (carousel perubahan — tidak bisa
/// dibaca/diklik dari halaman induk), dan tombol "Mulai" di
/// dokumen induk BERSTATUS DISABLED sampai carousel di dalam
/// iframe dibalik ke halaman terakhir lewat panah kanannya.
/// Jadi penutupan otomatis memang tidak bisa untuk popup ini;
/// pesan di bawah memandu penutupan manualnya langkah demi
/// langkah.
fn popup_blocked_error(text: &str) -> String {
    format!(
        "flow_popup_blocked: Ada popup yang menutupi layar Flow: \"{text}\". Job dihentikan agar tidak mengklik membabi buta. Yang perlu dilakukan: buka akun ini di aplikasi, selesaikan popup-nya secara manual - bila tombol \"Mulai\" belum bisa diklik, klik panah kanan di dalam popup sampai halaman terakhir hingga \"Mulai\" aktif, lalu klik \"Mulai\" - kemudian jalankan ulang job ini."
    )
}

/// Penjaga popup: bila ada popup modal, catat ke log, lalu
/// coba tutup sendiri. Dua jalur: (1) popup log perubahan —
/// dikenali dari iframe di dalam dialog — dibalik halamannya
/// lewat klik pada tombol panah kapsul di dalam iframe sampai
/// tombol "Mulai" aktif, lalu "Mulai" diklik (resep terbukti
/// live 2026-12-05 di Siskibones; posisi kapsul relatif
/// terhadap rect dialog diukur dari tangkapan layar user:
/// tengah kapsul di 73,5% lebar dan 87,8% tinggi dialog);
/// (2) popup biasa — satu klik pada tombol penutup yang lazim
/// (Mulai/Tutup/OK/dll.). Masih ada sesudahnya = job berhenti
/// dengan pesan yang bisa ditindaklanjuti pemilik akun.
fn guard_no_popup(ctx: &mut Ctx) -> Result<(), String> {
    let Some(text) = visible_dialog(ctx) else {
        return Ok(());
    };
    ctx.log(&format!(
        "popup terdeteksi menutupi layar: \"{text}\" - mencoba menutupnya"
    ));
    // Jalur 1: carousel log perubahan di dalam iframe.
    let state_script = "(()=>{const d=[...document.querySelectorAll('[role=\"dialog\"]')].find(e=>e.getBoundingClientRect().width>0);if(!d)return JSON.stringify({found:false});const r=d.getBoundingClientRect();const mb=[...d.querySelectorAll('button')].find(e=>(e.textContent||'').trim()==='Mulai');let mp=null;if(mb){const q=mb.getBoundingClientRect();if(q.width>0)mp={disabled:!!mb.disabled,x:q.x+q.width/2,y:q.y+q.height/2};}return JSON.stringify({found:true,dx:r.x,dy:r.y,dw:r.width,dh:r.height,iframe:!!d.querySelector('iframe'),mulai:mp});})()";
    if let Ok(st) = ctx.eval(state_script) {
        let is_carousel = st.get("iframe").and_then(|v| v.as_bool()) == Some(true)
            && st.get("mulai").map(|m| !m.is_null()).unwrap_or(false);
        if is_carousel {
            for _ in 0..6 {
                let Ok(st) = ctx.eval(state_script) else { break };
                if st.get("found").and_then(|v| v.as_bool()) != Some(true) {
                    break;
                }
                let m = &st["mulai"];
                if m.get("disabled").and_then(|v| v.as_bool()) == Some(false) {
                    let mp = serde_json::json!({"found": true, "x": m["x"], "y": m["y"]});
                    let _ = ctx.click_pt(&mp, "Mulai (popup)", "flow_popup_blocked");
                    sleep_ms(1500);
                    break;
                }
                let (dx, dy, dw, dh) = (
                    st["dx"].as_f64().unwrap_or(0.0),
                    st["dy"].as_f64().unwrap_or(0.0),
                    st["dw"].as_f64().unwrap_or(0.0),
                    st["dh"].as_f64().unwrap_or(0.0),
                );
                let pill = serde_json::json!({"found": true, "x": dx + dw * 0.735, "y": dy + dh * 0.878});
                let _ = ctx.click_pt(&pill, "panah popup", "flow_popup_blocked");
                ctx.log("popup: halaman dibalik lewat panah di dalam iframe");
                sleep_ms(1200);
            }
        }
    }
    if visible_dialog(ctx).is_none() {
        ctx.log("popup berhasil ditutup otomatis - job dilanjutkan");
        return Ok(());
    }
    // Jalur 2: tombol penutup lazim.
    let btn = ctx.eval(&script(
        "(()=>{const d=[...document.querySelectorAll('[role=\"dialog\"]')].find(e=>e.getBoundingClientRect().width>0);if(!d)return {found:false};const ok=['mulai','tutup','close','ok','oke','mengerti','nanti saja','lewati','got it','dismiss','selesai'];const b=[...d.querySelectorAll('button')].find(e=>{const t=((e.textContent||'')+' '+(e.getAttribute('aria-label')||'')).trim().toLowerCase();return ok.some(w=>t===w||t.startsWith(w+' '));});return b?{found:true,...pt(b)}:{found:false};})()",
    ));
    if let Ok(b) = btn {
        if point(&b).is_some() {
            let _ = ctx.click_pt(&b, "tombol penutup popup", "flow_popup_blocked");
            sleep_ms(1500);
        }
    }
    match visible_dialog(ctx) {
        None => {
            ctx.log("popup berhasil ditutup otomatis - job dilanjutkan");
            Ok(())
        }
        Some(t) => Err(popup_blocked_error(&t)),
    }
}

/// Penjaga dialog "Hak untuk menggunakan gambar ini": dialog
/// persetujuan hak pakai yang muncul saat unggahan (terbukti
/// live 2026-12-10 di Pitanvade — unggahan menggantung, aset
/// tidak pernah muncul, job mati flow_upload_failed). Isinya
/// atestasi hak atas konten yang diunggah; tombolnya "Saya
/// setuju" / "I agree". Klik DOM (pelajaran UI baru: tombol
/// daun tidak selalu merespons klik mouse sintetis). True
/// bila dialog ditemukan dan diklik; pemanggil boleh
/// mengabaikan hasilnya — dialog yang bandel akan ketahuan
/// dari kegagalan tahap berikutnya seperti biasa.
fn guard_rights_dialog(ctx: &mut Ctx) -> bool {
    let finder = "(()=>{const t=document.body?(document.body.innerText||''):'';if(!t.includes('Hak untuk menggunakan gambar ini')&&!t.includes('Right to use this image'))return JSON.stringify({found:false});const b=[...document.querySelectorAll('button')].find(e=>{const r=e.getBoundingClientRect();const s=(e.textContent||'').trim();return r.width>0&&r.height>0&&(s==='Saya setuju'||s==='I agree');});if(!b)return JSON.stringify({found:false});b.click();return JSON.stringify({found:true});})()";
    let clicked = ctx
        .eval(finder)
        .map(|v| v.get("found").and_then(|x| x.as_bool()) == Some(true))
        .unwrap_or(false);
    if clicked {
        ctx.log("dialog hak pakai gambar terdeteksi - tombol persetujuan diklik");
        sleep_ms(1200);
    }
    clicked
}

/// Penjaga bilah cookie: bilah persetujuan cookie Google
/// (elemen [id^="glue-cookie-notification-bar"]) muncul di
/// bagian bawah halaman Flow pada profil yang belum pernah
/// menanggapinya, dan tingginya menutupi chip "Pemicu
/// setelan" komposer — terbukti live 2026-12-05 di
/// Siskibones: job mati di flow_settings_failed ("panel
/// setelan tidak tampil") sampai bilah ditutup manual lewat
/// klik "No thanks" (pilihan tersimpan per profil, jadi
/// cukup sekali per akun). Penjaga ini menutupnya sendiri
/// di tahap pembuka: cari tombol "No thanks" (cadangan:
/// "Agree"/"Setuju") di dalam bilah, klik, lalu pastikan
/// bilahnya hilang; masih tampil atau tombolnya tidak
/// ditemukan = job berhenti dengan pesan yang bisa
/// ditindaklanjuti pemilik akun, sebelum kredit tersentuh.
fn guard_cookie_bar(ctx: &mut Ctx) -> Result<(), String> {
    let probe = "(()=>{const b=document.querySelector('[id^=\"glue-cookie-notification-bar\"]');if(!b)return JSON.stringify({found:false});const r=b.getBoundingClientRect();if(r.width===0||r.height===0)return JSON.stringify({found:false});const inBar=[...b.querySelectorAll('button')];const pool=inBar.length?inBar:[...document.querySelectorAll('button')];const pick=pool.find(e=>/no thanks/i.test(e.textContent||''))||pool.find(e=>/^(agree|setuju)$/i.test((e.textContent||'').trim()));if(!pick)return JSON.stringify({found:true,btn:false});const q=pick.getBoundingClientRect();if(q.width===0||q.height===0)return JSON.stringify({found:true,btn:false});return JSON.stringify({found:true,btn:true,label:(pick.textContent||'').trim(),x:q.x+q.width/2,y:q.y+q.height/2});})()";
    let Ok(v) = ctx.eval(probe) else {
        return Ok(());
    };
    if v.get("found").and_then(|x| x.as_bool()) != Some(true) {
        return Ok(());
    }
    let blocked = |detail: &str| -> String {
        format!(
            "flow_cookie_blocked: Bilah persetujuan cookie Google menutupi bagian bawah layar Flow ({detail}). Yang perlu dilakukan: buka akun ini di aplikasi, klik \"No thanks\" pada bilah cookie di bagian bawah halaman Flow, kemudian jalankan ulang job ini."
        )
    };
    if v.get("btn").and_then(|x| x.as_bool()) != Some(true) {
        return Err(blocked("tombol tutupnya tidak ditemukan"));
    }
    let label = v
        .get("label")
        .and_then(|x| x.as_str())
        .unwrap_or("No thanks")
        .to_string();
    let pt = serde_json::json!({"found": true, "x": v["x"], "y": v["y"]});
    ctx.click_pt(&pt, &format!("tombol {label} (bilah cookie)"), "flow_cookie_blocked")?;
    sleep_ms(1000);
    if let Ok(v2) = ctx.eval(probe) {
        if v2.get("found").and_then(|x| x.as_bool()) == Some(true) {
            return Err(blocked("masih tampil sesudah tombolnya diklik"));
        }
    }
    ctx.log("bilah cookie Google ditutup otomatis - job dilanjutkan");
    Ok(())
}

fn open_editor(ctx: &mut Ctx) -> Result<(), String> {
    // Editor proyek = URL /project/ DAN chip setelan terlihat.
    // Homepage Flow baru (2026-12-21) juga punya kotak prompt,
    // tetapi chip setelannya 0x0, jadi textbox saja tidak cukup
    // sebagai bukti editor (job mati flow_settings_failed).
    // Halaman bisa lama termuat di PC lemah, jadi langkah masuk
    // project diulang dalam satu loop sabar, bukan sekali coba:
    // percobaan pertama di Jumonasmen gagal karena tab Project
    // dicari sebelum homepage selesai render.
    // WAJIB script() berprelud, bukan bool_script: pt/byAria ada
    // di PRELUDE. bool_script tanpa prelud membuat eval error
    // dan editor tidak pernah terdeteksi walau chip terlihat
    // (terbukti manual @ Qihanreyus 21 Des malam).
    let has_editor = script(
        "location.pathname.startsWith('/project/')&&(!!pt(byAria('Pemicu setelan'))||!!pt(byAria('Tambahkan bahan')))",
    );
    let in_project = bool_script("location.pathname.startsWith('/project/')");
    let find_btn = |ctx: &mut Ctx, js: &str| -> serde_json::Value {
        ctx.eval(&script(js))
            .unwrap_or(serde_json::Value::Null)
    };
    for attempt in 0..30 {
        if ctx
            .eval(&has_editor)
            .map(|v| v.as_bool() == Some(true))
            .unwrap_or(false)
        {
            ctx.log("editor proyek terbuka");
            return Ok(());
        }
        // Sudah di dalam project tetapi editor belum render:
        // tunggu saja, JANGAN klik apa pun. Cadangan kartu proyek
        // di panel kiri (Koleksi/Alat) pernah terklik berulang
        // dan justru menunda render editor (Qihanreyus 21 Des).
        if ctx
            .eval(&in_project)
            .map(|v| v.as_bool() == Some(true))
            .unwrap_or(false)
        {
            if attempt % 5 == 4 {
                ctx.log("di dalam project, menunggu editor render");
            }
            sleep_ms(2000);
            continue;
        }
        // Tur sambutan homepage baru: tombol Skip menutupnya.
        let skip = find_btn(
            ctx,
            "(()=>{const b=[...document.querySelectorAll('button')].find(e=>(e.innerText||'').trim()==='Skip');return pt(b)?{found:true,...pt(b)}:{found:false};})()",
        );
        if point(&skip).is_some() {
            ctx.click_pt(&skip, "Skip tur sambutan Flow", "flow_page_load_failed")?;
            sleep_ms(900);
            continue;
        }
        // Tombol Project baru (tab Project sudah aktif).
        let baru = find_btn(
            ctx,
            "(()=>{const b=[...document.querySelectorAll('button')].find(e=>{const t=(e.innerText||'').replace(/\\s+/g,' ').trim();return t.endsWith('Project baru')||t.endsWith('New project');});return pt(b)?{found:true,...pt(b)}:{found:false};})()",
        );
        if point(&baru).is_some() {
            ctx.click_pt(&baru, "Project baru", "flow_page_load_failed")?;
            sleep_ms(2500);
            continue;
        }
        // Tab Project di homepage baru.
        let tab = find_btn(
            ctx,
            "(()=>{const b=[...document.querySelectorAll('button')].find(e=>{const t=(e.innerText||'').replace(/\\s+/g,' ').trim();return t==='Project'||t.endsWith(' Project');});return pt(b)?{found:true,...pt(b)}:{found:false};})()",
        );
        if point(&tab).is_some() {
            ctx.click_pt(&tab, "tab Project homepage Flow", "flow_page_load_failed")?;
            sleep_ms(1600);
            continue;
        }
        // Cadangan lama: kartu proyek / Create with Google Flow.
        let card = find_btn(
            ctx,
            "(()=>{const a=[...document.querySelectorAll('a[href^=\"/project/\"]')].find(e=>pt(e));return pt(a)?{found:true,...pt(a)}:{found:false};})()",
        );
        if point(&card).is_some() && attempt >= 6 {
            ctx.click_pt(&card, "kartu proyek pertama", "flow_page_load_failed")?;
            sleep_ms(2500);
            continue;
        }
        let create = find_btn(
            ctx,
            "(()=>{const b=[...document.querySelectorAll('button')].find(e=>(e.innerText||'').includes('Create with Google Flow'));return pt(b)?{found:true,...pt(b)}:{found:false};})()",
        );
        if point(&create).is_some() && attempt >= 6 {
            ctx.click_pt(&create, "Create with Google Flow", "flow_page_load_failed")?;
            sleep_ms(2500);
            continue;
        }
        if attempt % 5 == 4 {
            let where_now = ctx
                .eval("(()=>JSON.stringify({href:location.href,ready:document.readyState}))()")
                .unwrap_or(serde_json::Value::Null);
            ctx.log(&format!("menunggu editor proyek: {where_now}"));
        }
        sleep_ms(2000);
    }
    Err("flow_page_load_failed: editor proyek tidak terbuka (akun belum login Google/Flow?)".to_string())
}

/// Deteksi peringatan "aktivitas tidak biasa": pola teks yang
/// sama seperti flow_script v2.8. Bila kena: karantina akun di
/// server + hentikan job dengan kode account_warned.
fn abort_if_warned(app: &AppHandle, ctx: &mut Ctx, di: &str) -> Result<(), String> {
    let v = ctx
        .eval(
            "(()=>{const t=(document.body&&document.body.innerText)||'';const low=t.toLowerCase();const pats=['aktivitas yang tidak biasa','unusual activity'];for(const p of pats){const ix=low.indexOf(p);if(ix>=0)return JSON.stringify({warned:true,snippet:t.slice(Math.max(0,ix-30),ix+90).replace(/\\s+/g,' ').trim()});}return JSON.stringify({warned:false});})()",
        )
        .unwrap_or(serde_json::Value::Null);
    if v.get("warned").and_then(|x| x.as_bool()) == Some(true) {
        let snippet = v
            .get("snippet")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        ctx.log(&format!("PERINGATAN AKUN terdeteksi ({di}): {snippet}"));
        automation_store::quarantine_account(app, &ctx.account_id, "account_warned", &snippet);
        return Err(format!("account_warned: {snippet}"));
    }
    Ok(())
}

// ============================================================
// Setelan generate
// ============================================================

fn open_settings(ctx: &mut Ctx) -> Result<(), String> {
    let radios = bool_script("!!document.querySelector('button[role=\"radio\"]')");
    if ctx.eval(&radios).map(|v| v.as_bool() == Some(true)).unwrap_or(false) {
        return Ok(());
    }
    // Chip setelan bisa render belakangan di PC lemah: tunggu
    // titiknya terbaca sampai +-20 detik sebelum menyerah.
    let mut btn = serde_json::Value::Null;
    for _ in 0..25 {
        btn = ctx
            .eval(&script(
                "(()=>{const s=byAria('Pemicu setelan')||byAria('settings');return pt(s)?{found:true,...pt(s)}:{found:false};})()",
            ))
            .map_err(|e| format!("flow_settings_failed: {e}"))?;
        if point(&btn).is_some() {
            break;
        }
        sleep_ms(800);
    }
    ctx.click_pt(&btn, "tombol setelan", "flow_settings_failed")?;
    if ctx.wait_for(&radios, 8, 400) {
        sleep_ms(400);
        return Ok(());
    }
    if let Some(t) = visible_dialog(ctx) {
        return Err(popup_blocked_error(&t));
    }
    Err("flow_settings_failed: panel setelan tidak tampil".to_string())
}

fn close_settings(ctx: &mut Ctx) {
    if let Ok(btn) = ctx.eval(&script(
        "(()=>{const s=byAria('Pemicu setelan')||byAria('settings');return pt(s)?{found:true,...pt(s)}:{found:false};})()",
    )) {
        if point(&btn).is_some() {
            let _ = ctx.click_pt(&btn, "tombol setelan (tutup)", "flow_settings_failed");
            sleep_ms(600);
        }
    }
}

/// Klik radio setelan berteks `part` bila belum tercentang,
/// lalu verifikasi. Maks 2 percobaan klik (klik bisa tertelan
/// animasi panel, pelajaran dari driver Vids).
fn pick_radio(ctx: &mut Ctx, part: &str, label: &str) -> Result<(), String> {
    let part_json = serde_json::json!(part).to_string();
    let state = |ctx: &Ctx| -> (bool, Option<(f64, f64)>) {
        let v = ctx
            .eval(&script(&format!(
                "(()=>{{const r=radioByText({part_json});if(!r)return {{checked:false,found:false}};const p=pt(r);return {{checked:r.getAttribute('aria-checked')==='true',found:!!p,...(p||{{}})}};}})()"
            )))
            .unwrap_or(serde_json::Value::Null);
        (
            v.get("checked").and_then(|x| x.as_bool()).unwrap_or(false),
            point(&v),
        )
    };
    let (checked, pt_opt) = state(ctx);
    if checked {
        ctx.log(&format!("setelan {label}: sudah terpilih"));
        return Ok(());
    }
    let mut target = pt_opt;
    for attempt in 1..=2 {
        let (x, y) = target.ok_or_else(|| {
            format!("flow_settings_failed: radio {label} tidak ditemukan")
        })?;
        ctx.click(x, y, &format!("radio {label}"), "flow_settings_failed")?;
        jsleep(600, 1400);
        let (checked2, pt2) = state(ctx);
        if checked2 {
            ctx.log(&format!("setelan {label}: terpilih"));
            return Ok(());
        }
        target = pt2;
        if attempt == 1 {
            ctx.log(&format!("setelan {label}: klik pertama belum tercentang, ulangi"));
        }
    }
    Err(format!("flow_settings_failed: radio {label} tidak tercentang sesudah 2x klik"))
}

/// Pilih model lewat tombol "rangkaian model" + menu.
fn pick_model(ctx: &mut Ctx, name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Ok(());
    }
    let name_json = serde_json::json!(name).to_string();
    let btn = ctx
        .eval(&script(&format!(
            "(()=>{{const b=byAria('rangkaian model');if(!b)return {{found:false}};const p=pt(b);return {{found:!!p,has:(b.innerText||'').includes({name_json}),...(p||{{}})}};}})()"
        )))
        .map_err(|e| format!("flow_settings_failed: {e}"))?;
    if btn.get("has").and_then(|v| v.as_bool()) == Some(true) {
        ctx.log(&format!("model sudah {name}"));
        return Ok(());
    }
    ctx.click_pt(&btn, "tombol model", "flow_settings_failed")?;
    // Tunggu item menu model muncul, ambil titiknya.
    let item_script = script(&format!(
        "(()=>{{const items=[...document.querySelectorAll('[role=\"menuitem\"]')].filter(e=>(e.innerText||'').includes({name_json}));items.sort((a,b)=>a.innerText.length-b.innerText.length);const it=items[0];const p=pt(it);return p?{{found:true,...p}}:{{found:false}};}})()"
    ));
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        if let Ok(v) = ctx.eval(&item_script) {
            if point(&v).is_some() {
                ctx.click_pt(&v, &format!("model {name}"), "flow_settings_failed")?;
                jsleep(600, 1400);
                ctx.log(&format!("model dipilih: {name}"));
                return Ok(());
            }
        }
        if Instant::now() >= deadline {
            return Err(format!("flow_settings_failed: model {name} tidak ada di menu"));
        }
        sleep_ms(400);
    }
}

/// Atur durasi: radio dulu (Veo), selain itu slider (Omni)
/// "Durasi" digeser dengan KLIK ASLI pada kotak thumb / relnya
/// selangkah demi selangkah sambil membaca teks tampilan —
/// padanan manual dari kalibrasi setter milik skrip, tanpa
/// menyentuh nilai input secara sintetis.
fn set_duration(ctx: &mut Ctx, dur: u32) -> Result<(), String> {
    let label = format!("{dur} dtk");
    // Jalur radio.
    let radio_state = ctx
        .eval(&script(&format!(
            "(()=>{{const r=radioByText({});return {{exists:!!r,checked:r?r.getAttribute('aria-checked')==='true':false}};}})()",
            serde_json::json!(label).to_string()
        )))
        .unwrap_or(serde_json::Value::Null);
    if radio_state.get("checked").and_then(|v| v.as_bool()) == Some(true) {
        ctx.log(&format!("durasi radio sudah {label}"));
        return Ok(());
    }
    if radio_state.get("exists").and_then(|v| v.as_bool()) == Some(true) {
        return pick_radio(ctx, &label, &format!("durasi {label}"));
    }
    // Jalur slider.
    let probe = script(
        "(()=>{const s=document.querySelector('input[type=\"range\"][aria-label=\"Durasi\"]');if(!s)return {found:false,display:durationDisplay()};const r=s.getBoundingClientRect();return {found:true,x:r.x,y:r.y,w:r.width,h:r.height,min:parseInt(s.min,10),max:parseInt(s.max,10),val:parseInt(s.value,10),display:durationDisplay()};})()",
    );
    let mut seen: Vec<i64> = Vec::new();
    for _ in 0..24 {
        let v = ctx.eval(&probe).map_err(|e| format!("flow_settings_failed: {e}"))?;
        if v.get("found").and_then(|x| x.as_bool()) != Some(true) {
            return Err("flow_settings_failed: slider Durasi tidak ditemukan".to_string());
        }
        let display = v.get("display").and_then(|x| x.as_i64());
        if let Some(d) = display {
            if !seen.contains(&d) {
                seen.push(d);
            }
            if d == dur as i64 {
                ctx.log(&format!("durasi slider terverifikasi: {dur} dtk"));
                return Ok(());
            }
        }
        let (x, y, w, min, max, val) = (
            v.get("x").and_then(|x| x.as_f64()).unwrap_or(0.0),
            v.get("y").and_then(|x| x.as_f64()).unwrap_or(0.0),
            v.get("w").and_then(|x| x.as_f64()).unwrap_or(0.0),
            v.get("min").and_then(|x| x.as_i64()).unwrap_or(0),
            v.get("max").and_then(|x| x.as_i64()).unwrap_or(0),
            v.get("val").and_then(|x| x.as_i64()).unwrap_or(0),
        );
        let cur = display.unwrap_or(val);
        let cy = y + v.get("h").and_then(|x| x.as_f64()).unwrap_or(0.0) / 2.0;
        let click_x = if w <= 64.0 {
            // Kotak thumb sempit (pola Material seperti Vids):
            // klik tepi kanan = +1 langkah, tepi kiri = -1.
            if cur < dur as i64 { x + w - 2.0 } else { x + 2.0 }
        } else {
            // Rel lebar: klik posisi indeks sasaran +-1 langkah.
            let target_val = if cur < dur as i64 { val + 1 } else { val - 1 }.clamp(min, max);
            if max <= min {
                return Err("flow_settings_failed: rentang slider Durasi tidak sah".to_string());
            }
            x + w * ((target_val - min) as f64 / (max - min) as f64)
        };
        ctx.click(click_x, cy, "slider durasi", "flow_settings_failed")?;
        jsleep(500, 800);
    }
    Err(format!(
        "flow_settings_failed: durasi {dur} dtk tidak tersedia di slider akun ini (pilihan terbaca: {} dtk)",
        seen.iter().map(|d| d.to_string()).collect::<Vec<_>>().join(", ")
    ))
}

/// Pastikan mode Agen Flow MATI sebelum menyentuh setelan.
/// Terbukti live 2026-12-05 (Qihanreyus): selama agen aktif,
/// chip 'Pemicu setelan' TIDAK ADA di komposer — tempatnya
/// digantikan tombol 'Setelan agen' dan panel obrolan agen —
/// jadi pemilih model/rasio/resolusi tidak bisa muncul sama
/// sekali. Mematikan agen (klik tombol 'Agen Flow' sampai
/// ikonnya 'spark_off') mengembalikan komposer klasik beserta
/// chip setelannya. Keadaan terbaca dari teks tombol agen:
/// mengandung 'spark_off' = mati; 'spark' polos = menyala.
fn ensure_agent_off(ctx: &mut Ctx) -> Result<(), String> {
    let probe = "(()=>{const b=[...document.querySelectorAll('button')].find(e=>(e.getAttribute('aria-label')||'')==='Agen Flow');if(!b)return JSON.stringify({found:false});const t=b.textContent||'';const r=b.getBoundingClientRect();return JSON.stringify({found:true,on:!t.includes('spark_off'),pt:(r.width>0&&r.height>0)?{x:r.x+r.width/2,y:r.y+r.height/2}:null});})()";
    let v = ctx.eval(probe).map_err(|e| format!("flow_settings_failed: {e}"))?;
    if v.get("found").and_then(|x| x.as_bool()) != Some(true) {
        // Varian panel agen TANPA tombol 'Agen Flow' (terbukti
        // live 2026-12-10 di Rojanzumas + Pitanvade): panel agen
        // terbuka (teks 'Setelan agen' di halaman) dan chip
        // setelan klasik hilang, sehingga open_settings mati di
        // 'titik tombol setelan tidak terbaca'. Menutup panel
        // lewat tombol right_panel_close di kepala panel
        // mengembalikan komposer klasik (terbukti manual lewat
        // API pada Rojanzumas, chip langsung muncul).
        let panel = ctx.eval("(()=>{const t=document.body?(document.body.innerText||''):'';if(!t.includes('Setelan agen'))return JSON.stringify({found:false});const b=[...document.querySelectorAll('button')].find(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0&&(e.textContent||'').includes('right_panel_close');});if(!b)return JSON.stringify({found:true,pt:null});const r=b.getBoundingClientRect();return JSON.stringify({found:true,pt:{x:r.x+r.width/2,y:r.y+r.height/2}});})()");
        if let Ok(pv) = panel {
            if pv.get("found").and_then(|x| x.as_bool()) == Some(true) {
                if let Some(ptv) = pv.get("pt").filter(|p| !p.is_null()).cloned() {
                    let _ = ctx.click_pt(&ptv, "tutup panel agen", "flow_settings_failed");
                    let flipped = ctx.wait_for(
                        "(()=>JSON.stringify([...document.querySelectorAll('button')].some(e=>(e.getAttribute('aria-label')||'')==='Pemicu setelan')))()",
                        6,
                        400,
                    );
                    if flipped {
                        ctx.log("panel agen ditutup (varian tanpa tombol Agen Flow) - komposer klasik kembali");
                    }
                }
            }
        }
        // Tetap lanjut: open_settings menilai dari
        // ada/tidaknya radio seperti sebelumnya.
        return Ok(());
    }
    if v.get("on").and_then(|x| x.as_bool()) != Some(true) {
        return Ok(());
    }
    let pt = v.get("pt").cloned().unwrap_or(serde_json::Value::Null);
    ctx.click_pt(&pt, "Agen Flow", "flow_settings_failed")?;
    ctx.log("agen Flow dimatikan (mengembalikan chip setelan klasik)");
    let flipped = ctx.wait_for(
        "(()=>JSON.stringify([...document.querySelectorAll('button')].some(e=>(e.getAttribute('aria-label')||'')==='Pemicu setelan')||(()=>{const b=[...document.querySelectorAll('button')].find(e=>(e.getAttribute('aria-label')||'')==='Agen Flow');return b?(b.textContent||'').includes('spark_off'):false;})()))()",
        6,
        400,
    );
    if !flipped {
        return Err(
            "flow_settings_failed: agen Flow tidak mau mati (chip setelan tidak muncul)"
                .to_string(),
        );
    }
    Ok(())
}

fn apply_settings(ctx: &mut Ctx, job: &Job, params: &Params) -> Result<(), String> {
    ensure_agent_off(ctx)?;
    open_settings(ctx)?;
    pick_radio(ctx, "Video", "jenis Video")?;
    if job.mode == "assets_to_video" {
        pick_radio(ctx, "Bahan", "sub-mode Bahan")?;
    }
    pick_model(ctx, &params.model)?;
    // Radio rasio berteks rasio itu sendiri ("9:16"/"16:9",
    // terbukti dari dump panel live 2026-12-04 21:57) — sama
    // seperti flow_script; JANGAN petakan ke Potret/Lanskap
    // (itu label Google Vids, bukan Flow — kesalahan uji
    // pertama driver di Gisanvutin).
    if !params.ratio.is_empty() {
        pick_radio(ctx, &params.ratio, &format!("rasio {}", params.ratio))?;
    }
    if !params.resolution.is_empty() {
        pick_radio(ctx, &params.resolution, &format!("resolusi {}", params.resolution))?;
    }
    set_duration(ctx, params.duration)?;
    pick_radio(ctx, &format!("x{}", params.count), &format!("jumlah x{}", params.count))?;
    Ok(())
}

// ============================================================
// Kredit Flow (port readCreditBalance/creditCostNow v2.17)
// ============================================================

const CREDIT_HELPERS: &str = r#"
const costNow=()=>{const el=document.querySelector('flow-credit-cost-label');if(!el)return null;const m=/(\d+)\s*kredit/i.exec((el.textContent||'').replace(/\s+/g,' '));return m?parseInt(m[1],10):null;};
const balanceSpan=()=>{const panel=document.querySelector('flow-account-panel');if(!panel)return null;const els=panel.querySelectorAll('span, div');for(let i=0;i<els.length;i++){if(els[i].children.length>0)continue;const t=(els[i].textContent||'').replace(/\s+/g,' ').trim();if(/^\d+\s*kredit Google Flow$/i.test(t))return els[i];}return null;};
const panelVisible=()=>{const s=balanceSpan();if(!s)return false;const r=s.getBoundingClientRect();return r.width>0&&r.height>0;};
"#;

fn read_credit_cost(ctx: &mut Ctx) -> Option<i64> {
    let v = ctx
        .eval(&format!(
            "(()=>{{ {CREDIT_HELPERS} return JSON.stringify({{cost:costNow()}}); }})()"
        ))
        .ok()?;
    v.get("cost").and_then(|x| x.as_i64())
}

/// Buka panel akun, baca saldo + jam refresh, tutup lagi.
/// Mengembalikan (saldo, jam refresh) atau None bila gagal baca
/// (kegagalan baca tidak menggagalkan job — pola skrip).
fn read_credit_balance(ctx: &mut Ctx) -> Option<(i64, String)> {
    let visible = |ctx: &Ctx| -> bool {
        ctx.eval(&format!(
            "(()=>{{ {CREDIT_HELPERS} return JSON.stringify(panelVisible()); }})()"
        ))
        .map(|v| v.as_bool() == Some(true))
        .unwrap_or(false)
    };
    let mut opened = false;
    if !visible(ctx) {
        let av = ctx
            .eval("(()=>{const av=document.querySelector('[aria-label=\"Detail akun\"]');if(!av)return JSON.stringify({found:false});const r=av.getBoundingClientRect();if(r.width<=0||r.height<=0)return JSON.stringify({found:false});return JSON.stringify({found:true,x:r.x+r.width/2,y:r.y+r.height/2});})()")
            .ok()?;
        if point(&av).is_none() {
            ctx.log("kredit: tombol Detail akun tidak ditemukan");
            return None;
        }
        if ctx.click_pt(&av, "avatar Detail akun", "flow_credits").is_err() {
            return None;
        }
        opened = true;
        let vis_script = format!(
            "(()=>{{ {CREDIT_HELPERS} return JSON.stringify(panelVisible()); }})()"
        );
        if !ctx.wait_for(&vis_script, 6, 400) {
            ctx.log("kredit: panel akun tidak tampil");
            return None;
        }
    }
    let read = ctx
        .eval(&format!(
            "(()=>{{ {CREDIT_HELPERS} const span=balanceSpan();let balance=null;if(span){{const m=/^(\\d+)\\s*kredit Google Flow$/i.exec((span.textContent||'').replace(/\\s+/g,' ').trim());if(m)balance=parseInt(m[1],10);}}let refresh='';const panel=document.querySelector('flow-account-panel');if(panel){{const rm=/Kredit diperbarui setiap hari pukul\\s*([\\d.]+)/i.exec((panel.textContent||'').replace(/\\s+/g,' '));if(rm)refresh=rm[1];}}return JSON.stringify({{balance:balance,refresh:refresh}}); }})()"
        ))
        .ok()?;
    let balance = read.get("balance").and_then(|x| x.as_i64());
    let refresh = read
        .get("refresh")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    if opened {
        // Tutup panel: tombol tutup di dalam panel, atau klik
        // avatar sekali lagi (pola skrip).
        let close = ctx
            .eval("(()=>{const panel=document.querySelector('flow-account-panel');if(!panel)return JSON.stringify({found:false});const btns=panel.querySelectorAll('button, [role=\"button\"]');for(let i=0;i<btns.length;i++){const bt=(btns[i].textContent||'').trim().toLowerCase();const ba=(btns[i].getAttribute('aria-label')||'').toLowerCase();if(bt==='close'||ba.includes('tutup')||ba.includes('close')){const r=btns[i].getBoundingClientRect();if(r.width>0&&r.height>0)return JSON.stringify({found:true,x:r.x+r.width/2,y:r.y+r.height/2});}}return JSON.stringify({found:false});})()")
            .unwrap_or(serde_json::Value::Null);
        if point(&close).is_some() {
            let _ = ctx.click_pt(&close, "tutup panel akun", "flow_credits");
        } else if let Ok(av2) = ctx.eval("(()=>{const av=document.querySelector('[aria-label=\"Detail akun\"]');if(!av)return JSON.stringify({found:false});const r=av.getBoundingClientRect();return JSON.stringify({found:true,x:r.x+r.width/2,y:r.y+r.height/2});})()") {
            let _ = ctx.click_pt(&av2, "avatar Detail akun (tutup)", "flow_credits");
        }
        sleep_ms(500);
    }
    match balance {
        Some(b) => {
            ctx.log(&format!(
                "kredit: saldo terbaca {b} kredit{}",
                if refresh.is_empty() { String::new() } else { format!(" (refresh pukul {refresh})") }
            ));
            Some((b, refresh))
        }
        None => {
            ctx.log("kredit: saldo GAGAL terbaca");
            None
        }
    }
}

// ============================================================
// Bahan: gerbang komposer + picker (port uploadViaPicker,
// selectAndAdd, pickerSearch v2.21-v2.27)
// ============================================================

fn composer_imgs(ctx: &Ctx) -> Result<Vec<String>, String> {
    let v = ctx.eval(&script("composerImgs()"))?;
    Ok(v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default())
}

/// Pasang penjaga dialog berkas (pengecualian suntikan yang
/// dinyatakan di kepala berkas): menahan dialog file OS saat
/// input berkas diklik, supaya CDP bisa memasang berkas ke
/// input yang dibuat tombol "Upload media". Idempoten.
fn install_guard(ctx: &mut Ctx) {
    let _ = ctx.eval(
        "(()=>{if(window.__dlgGuard)return JSON.stringify({ok:true,already:true});window.__dlgGuard=true;document.addEventListener('click',e=>{const t=e.target;if(t&&t.tagName==='INPUT'&&t.type==='file'){e.preventDefault();e.stopPropagation();}},true);return JSON.stringify({ok:true});})()",
    );
    ctx.log("penjaga dialog berkas terpasang");
}

/// Titik opsi picker untuk aset `name` (atau yang src-nya
/// `want_src` bila diketahui), opsional digulir ke tengah
/// viewport dulu. Mengembalikan {src, x, y, text}.
fn option_point(
    ctx: &Ctx,
    name: &str,
    want_src: &str,
    scroll: bool,
) -> Option<(String, f64, f64, String)> {
    let main = format!(
        "(()=>{{let el=null;const want={want};if(want){{el=pickerOptions().find(e=>optionSrc(e)===want)||null;}}if(!el)el=findOptionFor({name});if(!el)return {{found:false}};{scroll_js}const p=pt(el);if(!p)return {{found:false}};return {{found:true,...p,src:optionSrc(el),text:ctext(el)}};}})()",
        want = serde_json::json!(want_src).to_string(),
        name = serde_json::json!(name).to_string(),
        scroll_js = if scroll {
            "try{el.scrollIntoView({block:'center'});}catch(e){}"
        } else {
            ""
        },
    );
    let v = ctx.eval(&script(&main)).ok()?;
    let (x, y) = point(&v)?;
    Some((
        v.get("src").and_then(|s| s.as_str()).unwrap_or("").to_string(),
        x,
        y,
        v.get("text").and_then(|s| s.as_str()).unwrap_or("").to_string(),
    ))
}

enum SearchOutcome {
    Found(String), // src aset yang ketemu (matang, bukan "Mengupload")
    Empty,         // tersaring kosong = aset belum ada
    NoField,       // kolom pencarian tidak tersedia
}

/// Ketik nama di "Telusuri aset" dengan paste asli lalu tunggu
/// saringan stabil (port pickerSearch).
fn picker_search(ctx: &mut Ctx, name: &str) -> SearchOutcome {
    // Titik kolom dibaca dengan pengulangan singkat: picker
    // yang baru terbuka bisa belum merender kolomnya pada
    // bacaan pertama (satu bacaan gagal tidak berarti kolom
    // tidak ada).
    let input_script = "(()=>{const i=document.querySelector('input[aria-label=\"Telusuri aset\"]');if(!i)return JSON.stringify({found:false});const r=i.getBoundingClientRect();if(r.width<=0||r.height<=0)return JSON.stringify({found:false});return JSON.stringify({found:true,x:r.x+r.width/2,y:r.y+r.height/2});})()";
    let mut input = serde_json::Value::Null;
    let input_deadline = Instant::now() + Duration::from_secs(6);
    loop {
        input = ctx.eval(input_script).unwrap_or(serde_json::Value::Null);
        if point(&input).is_some() || Instant::now() >= input_deadline {
            break;
        }
        sleep_ms(400);
    }
    if point(&input).is_none() {
        return SearchOutcome::NoField;
    }
    if ctx.click_pt(&input, "kolom Telusuri aset", "flow_upload_failed").is_err() {
        return SearchOutcome::NoField;
    }
    // Pilih isi lama lalu timpa dengan paste (pola manual).
    let _ = ctx.eval("(()=>{const i=document.querySelector('input[aria-label=\"Telusuri aset\"]');if(i){i.focus();i.select();}return JSON.stringify({ok:true});})()");
    if ctx.paste(name, "flow_upload_failed").is_err() {
        return SearchOutcome::NoField;
    }
    let mut empty_polls = 0;
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        sleep_ms(400);
        let v = ctx
            .eval(&script(&format!(
                "(()=>{{const m=findOptionFor({});const n=pickerOptions().length;if(m&&ctext(m).indexOf('Mengupload')<0)return {{state:'found',src:optionSrc(m)}};return {{state:'wait',n:n}};}})()",
                serde_json::json!(name).to_string()
            )))
            .unwrap_or(serde_json::Value::Null);
        if v.get("state").and_then(|s| s.as_str()) == Some("found") {
            return SearchOutcome::Found(
                v.get("src").and_then(|s| s.as_str()).unwrap_or("").to_string(),
            );
        }
        if v.get("n").and_then(|n| n.as_i64()) == Some(0) {
            empty_polls += 1;
            if empty_polls >= 3 {
                return SearchOutcome::Empty;
            }
        } else {
            empty_polls = 0;
        }
        if Instant::now() >= deadline {
            return SearchOutcome::Empty;
        }
    }
}

fn picker_clear_search(ctx: &mut Ctx) {
    let input = ctx
        .eval("(()=>{const i=document.querySelector('input[aria-label=\"Telusuri aset\"]');if(!i||!i.value)return JSON.stringify({found:false});const r=i.getBoundingClientRect();if(r.width<=0||r.height<=0)return JSON.stringify({found:false});return JSON.stringify({found:true,x:r.x+r.width/2,y:r.y+r.height/2});})()")
        .unwrap_or(serde_json::Value::Null);
    if point(&input).is_none() {
        return;
    }
    if ctx.click_pt(&input, "kolom Telusuri aset (bersihkan)", "flow_upload_failed").is_ok() {
        let _ = ctx.eval("(()=>{const i=document.querySelector('input[aria-label=\"Telusuri aset\"]');if(i){i.focus();i.select();}return JSON.stringify({ok:true});})()");
        let _ = ctx.paste("", "flow_upload_failed");
        sleep_ms(500);
    }
}

/// Klik opsi aset lalu "Tambahkan ke perintah"; mengakui jalur
/// klik-langsung-menempel (v2.27). Maks 3 percobaan.
fn select_and_add(
    ctx: &mut Ctx,
    name: &str,
    want_src: &str,
    chips_before: usize,
) -> Result<(), String> {
    for attempt in 1..=3 {
        if attempt > 1 {
            let _ = picker_search(ctx, name);
        }
        let (_, x, y, _) = option_point(ctx, name, want_src, true)
            .ok_or_else(|| format!("flow_upload_failed: aset tidak ditemukan di picker: {name}"))?;
        sleep_ms(300);
        ctx.click(x, y, &format!("opsi aset {name}"), "flow_upload_failed")?;
        // Tunggu tombol Tambahkan aktif (bukti seleksi).
        let add_script = script(
            "(()=>{const b=[...document.querySelectorAll('button')].find(e=>ctext(e).includes('Tambahkan ke perintah'));if(!b||b.disabled||b.getAttribute('aria-disabled')==='true')return {found:false};const p=pt(b);return p?{found:true,...p}:{found:false};})()",
        );
        let deadline = Instant::now() + Duration::from_secs(4);
        let mut added = false;
        loop {
            if let Ok(v) = ctx.eval(&add_script) {
                if point(&v).is_some() {
                    ctx.click_pt(&v, "Tambahkan ke perintah", "flow_upload_failed")?;
                    ctx.log(&format!(
                        "Tambahkan ke perintah diklik untuk: {name}{}",
                        if attempt > 1 { format!(" (percobaan ke-{attempt})") } else { String::new() }
                    ));
                    sleep_ms(1200);
                    added = true;
                    break;
                }
            }
            if Instant::now() >= deadline {
                break;
            }
            sleep_ms(350);
        }
        if added {
            return Ok(());
        }
        // Klik opsi kadang langsung menempelkan aset tanpa tombol
        // Tambahkan — chip bertambah berarti berhasil.
        if composer_imgs(ctx).map(|c| c.len() > chips_before).unwrap_or(false) {
            ctx.log(&format!("klik langsung menempelkan aset tanpa tombol Tambahkan: {name}"));
            sleep_ms(800);
            return Ok(());
        }
        ctx.log(&format!("klik belum menyeleksi {name} (percobaan {attempt}) - cari ulang elemen"));
    }
    Err(format!("flow_upload_failed: aset tidak terseleksi sesudah 3x klik: {name}"))
}

/// Jalur upload satu berkas: Upload media -> input -> CDP ->
/// tunggu aset matang di picker. Mengembalikan src aset hasil.
fn upload_one(ctx: &mut Ctx, name: &str, path: &str) -> Result<String, String> {
    // Potret src yang sudah ada: hanya aset ber-src BARU yang
    // boleh dianggap hasil unggahan berkas ini (v2.20).
    let before = ctx
        .eval(&script(
            "(()=>pickerOptions().map(e=>optionSrc(e)))()",
        ))
        .map(|v| {
            v.as_array()
                .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect::<Vec<_>>())
                .unwrap_or_default()
        })
        .unwrap_or_default();
    // Tunggu tombol Upload media benar-benar tampil (maks
    // 10 dtk, paritas waitFor skrip) — satu bacaan sesaat bisa
    // mendahului render picker.
    let up_script = script(
        "(()=>{const b=[...document.querySelectorAll('button')].find(e=>ctext(e).includes('Upload media'));const p=pt(b);return p?{found:true,...p}:{found:false};})()",
    );
    let up_deadline = Instant::now() + Duration::from_secs(10);
    let mut up = serde_json::Value::Null;
    loop {
        up = ctx
            .eval(&up_script)
            .map_err(|e| format!("flow_upload_failed: {e}"))?;
        if point(&up).is_some() || Instant::now() >= up_deadline {
            break;
        }
        sleep_ms(400);
    }
    ctx.click_pt(&up, "Upload media", "flow_upload_failed")?;
    let has_input = bool_script("!!document.querySelector('input[type=\"file\"]')");
    if !ctx.wait_for(&has_input, 10, 400) {
        return Err("flow_upload_failed: input file tidak muncul sesudah Upload media".to_string());
    }
    wry_cdp::upload_files(
        &ctx.app,
        ctx.account_id.clone(),
        vec![path.to_string()],
        None,
    )
    .map_err(|e| format!("flow_upload_failed: {e}"))?;
    ctx.log(&format!("file dikirim ke input: {name} - menunggu aset muncul"));
    // Tunggu opsi matang: berdasarkan nama, atau src baru.
    let before_json = serde_json::json!(before).to_string();
    let name_json = serde_json::json!(name).to_string();
    let probe = script(&format!(
        "(()=>{{const now=pickerOptions();const byName=findOptionFor({name_json},now);if(byName&&ctext(byName).indexOf('Mengupload')<0)return {{found:true,src:optionSrc(byName),text:ctext(byName)}};const before={before_json};const fresh=now.find(e=>{{const s=optionSrc(e);return s&&before.indexOf(s)<0&&ctext(e).indexOf('Mengupload')<0;}});if(fresh)return {{found:true,src:optionSrc(fresh),text:ctext(fresh)}};return {{found:false}};}})()"
    ));
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut spin = 0u32;
    loop {
        // Dialog hak pakai bisa muncul tepat sesudah berkas
        // dikirim dan menahan kematangan aset (kasus Pitanvade
        // 2026-12-10): periksa berkala selama menunggu.
        spin += 1;
        if spin % 3 == 1 {
            guard_rights_dialog(ctx);
        }
        if let Ok(v) = ctx.eval(&probe) {
            if v.get("found").and_then(|x| x.as_bool()) == Some(true) {
                let src = v.get("src").and_then(|s| s.as_str()).unwrap_or("").to_string();
                ctx.log(&format!(
                    "aset unggahan muncul: {}",
                    v.get("text").and_then(|s| s.as_str()).unwrap_or("")
                ));
                return Ok(src);
            }
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "flow_upload_failed: aset hasil unggahan tidak muncul: {name}"
            ));
        }
        sleep_ms(800);
    }
}

/// Pastikan picker bahan terbuka, dengan klik terverifikasi
/// pada tombol tambah bahan. Klik tunggal bisa tertelan
/// transisi panel (terbukti pada uji driver pertama 2026-12-04
/// 22:23: picker tidak terbuka sama sekali dan langkah upload
/// gagal membaca tombol Upload media; klik ulang via API
/// sesudahnya membuka picker dengan normal) — jadi pembukaan
/// diverifikasi dari bukti picker (kolom Telusuri aset /
/// tombol Upload media / opsi) dan klik diulang sampai 3x.
fn ensure_picker_open(ctx: &mut Ctx) -> Result<(), String> {
    let picker_evidence = "(()=>JSON.stringify(!!(document.querySelector('input[aria-label=\"Telusuri aset\"]')||document.querySelectorAll('[role=\"option\"]').length>0||[...document.querySelectorAll('button')].some(e=>(e.textContent||'').includes('Upload media')))))()";
    let already = ctx
        .eval(picker_evidence)
        .map(|v| v.as_bool() == Some(true))
        .unwrap_or(false);
    if already {
        return Ok(());
    }
    for attempt in 1..=3 {
        let add = ctx
            .eval(&script(
                "(()=>{const b=byAria('Tambahkan bahan');const p=pt(b);return p?{found:true,...p}:{found:false};})()",
            ))
            .map_err(|e| format!("flow_upload_failed: {e}"))?;
        ctx.click_pt(&add, "Tambahkan bahan", "flow_upload_failed")?;
        if ctx.wait_for(picker_evidence, 8, 400) {
            return Ok(());
        }
        ctx.log(&format!(
            "picker belum terbuka sesudah klik ke-{attempt} - klik ulang"
        ));
    }
    if let Some(t) = visible_dialog(ctx) {
        return Err(popup_blocked_error(&t));
    }
    Err(
        "flow_upload_failed: picker tidak terbuka sesudah 3x klik Tambahkan bahan"
            .to_string(),
    )
}

/// Tempel semua bahan job ke komposer, satu berkas per siklus,
/// dengan verifikasi jumlah + identitas chip per berkas.
fn attach_files(ctx: &mut Ctx, files: &[(String, String)]) -> Result<(), String> {
    let start_chips = composer_imgs(ctx)?;
    if !start_chips.is_empty() {
        // Komposer tidak kosong: lanjut hanya bila isinya persis
        // bahan job ini dengan urutan yang sama (v2.24/v2.25).
        let got = ctx.eval(&script(
            "(()=>{const chips=composerImgs();const names=galleryNameByBlob();return {got:chips.map(s=>names[blobIdOf(s)]||null)};})()",
        ))?;
        let got_names: Vec<Option<String>> = got
            .get("got")
            .and_then(|g| g.as_array())
            .map(|a| {
                a.iter()
                    .map(|x| x.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        let matches = got_names.len() == files.len()
            && got_names
                .iter()
                .zip(files.iter())
                .all(|(g, (name, _))| g.as_deref() == Some(name.as_str()));
        if matches {
            ctx.log("bahan sudah lengkap di komposer dengan urutan cocok - tempel dilewati");
            log_composer_order(ctx, files);
            return Ok(());
        }
        return Err(
            "flow_composer_dirty: komposer tidak kosong dan isinya tidak cocok dengan bahan job - bersihkan komposer atau buka proyek baru"
                .to_string(),
        );
    }

    ensure_picker_open(ctx)?;
    install_guard(ctx);

    let start_count = start_chips.len();
    for (fi, (name, path)) in files.iter().enumerate() {
        // Picker MENUTUP sesudah tiap tempel (perilaku Flow);
        // siklus berkas berikutnya wajib membukanya lagi —
        // persis disiplin uploadViaPicker skrip. Tanpa ini
        // berkas ke-2 selalu gagal di tombol Upload media
        // (terbukti uji driver 22:23 dan 22:52: berkas pertama
        // selalu tertempel, job selalu mati di berkas kedua).
        ensure_picker_open(ctx)?;
        let chips_before = composer_imgs(ctx)?;
        let mut want_src = String::new();
        match picker_search(ctx, name) {
            SearchOutcome::Found(src) => {
                ctx.log(&format!("ditemukan lewat Telusuri aset, dipakai ulang: {name}"));
                want_src = src;
                select_and_add(ctx, name, &want_src, chips_before.len())?;
            }
            outcome => {
                if let SearchOutcome::NoField = outcome {
                    // Tanpa kolom pencarian: pindai daftar penuh.
                    if let Some((src, _, _, text)) = option_point(ctx, name, "", false) {
                        ctx.log(&format!("aset sudah ada, dipakai ulang: {text}"));
                        want_src = src;
                        select_and_add(ctx, name, &want_src, chips_before.len())?;
                        verify_attached(ctx, name, &want_src, &chips_before, start_count + fi + 1)?;
                        picker_clear_search(ctx);
                        continue;
                    }
                }
                // Jalur upload berjalan di daftar penuh: bersihkan
                // saringan dulu (v2.21).
                picker_clear_search(ctx);
                sleep_ms(800);
                let new_src = upload_one(ctx, name, path)?;
                want_src = new_src;
                // Pilih dari daftar TERSARING seperti jalur pakai
                // ulang (v2.22): kandidat di sana berkas yang sama.
                match picker_search(ctx, name) {
                    SearchOutcome::Found(src) => {
                        ctx.log(&format!("hasil upload dipilih lewat Telusuri aset: {name}"));
                        if !src.is_empty() {
                            want_src = src;
                        }
                        sleep_ms(500);
                        select_and_add(ctx, name, &want_src, chips_before.len())?;
                    }
                    _ => {
                        ctx.log(&format!(
                            "PERINGATAN: pencarian sesudah upload gagal untuk {name} - memilih dari daftar penuh"
                        ));
                        select_and_add(ctx, name, &want_src, chips_before.len())?;
                    }
                }
            }
        }
        verify_attached(ctx, name, &want_src, &chips_before, start_count + fi + 1)?;
        ctx.log(&format!("tertempel di komposer ({}/{}): {name}", fi + 1, files.len()));
        picker_clear_search(ctx);
    }
    log_composer_order(ctx, files);
    Ok(())
}

/// Verifikasi per berkas: jumlah chip mencapai sasaran DAN
/// chip yang baru tertempel adalah aset yang dipilih (src sama
/// persis). Tidak cocok = berhenti sebelum generate.
fn verify_attached(
    ctx: &mut Ctx,
    name: &str,
    want_src: &str,
    chips_before: &[String],
    target_count: usize,
) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let now = composer_imgs(ctx)?;
        if now.len() >= target_count {
            if !want_src.is_empty() {
                let fresh: Vec<&String> = now
                    .iter()
                    .filter(|s| !chips_before.contains(s))
                    .collect();
                if !fresh.is_empty() && !fresh.iter().any(|s| s.as_str() == want_src) {
                    return Err(format!(
                        "flow_upload_failed: aset tertempel TIDAK COCOK untuk {name} - job dihentikan sebelum generate"
                    ));
                }
                if !fresh.is_empty() {
                    ctx.log(&format!("identitas chip terverifikasi untuk: {name}"));
                }
            } else {
                ctx.log(&format!("pemeriksaan identitas dilewati: src tidak terbaca untuk {name}"));
            }
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "flow_upload_failed: gambar tidak tertempel di komposer: {name}"
            ));
        }
        sleep_ms(500);
    }
}

/// Catat susunan akhir chip komposer (kiri -> kanan) — penomoran
/// referensi Flow mengikuti susunan ini (v2.14, diagnostik).
fn log_composer_order(ctx: &mut Ctx, files: &[(String, String)]) {
    let v = ctx.eval(&script(
        "(()=>{let chips=[...document.querySelectorAll('img')].filter(im=>(im.alt||'')==='Gambar bahan');chips.sort((a,b)=>a.getBoundingClientRect().x-b.getBoundingClientRect().x);let srcs=chips.length>0?chips.map(im=>im.src||im.currentSrc||''):composerImgs();return {srcs:srcs};})()",
    ));
    if let Ok(v) = v {
        let srcs: Vec<String> = v
            .get("srcs")
            .and_then(|s| s.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
            .unwrap_or_default();
        // Susunan nama dibaca dari galeri (blob -> nama berkas).
        let names = ctx
            .eval(&script(
                "(()=>{const names=galleryNameByBlob();return {map:names};})()",
            ))
            .ok();
        let labels: Vec<String> = srcs
            .iter()
            .map(|s| {
                let blob = s.split("/asb/").nth(1).and_then(|rest| rest.split('=').next()).unwrap_or("");
                if let Some(n) = names
                    .as_ref()
                    .and_then(|n| n.get("map"))
                    .and_then(|m| m.get(blob))
                    .and_then(|x| x.as_str())
                {
                    return n.to_string();
                }
                // Cadangan: cocokkan dengan nama berkas job dari
                // urutan tempel tidak bisa dipastikan di sini; pakai
                // ekor src sebagai label diagnostik.
                let _ = files;
                format!("src:{}", &s[s.len().saturating_sub(12)..])
            })
            .collect();
        ctx.log(&format!("susunan komposer (kiri->kanan): {}", labels.join(" | ")));
    }
}

// ============================================================
// Prompt + generate + unduh (port run() langkah 5-7 skrip)
// ============================================================

fn fill_prompt(ctx: &mut Ctx, prompt: &str) -> Result<(), String> {
    let tb = ctx
        .eval("(()=>{const tb=document.querySelector('div[role=\"textbox\"]');if(!tb)return JSON.stringify({found:false});const r=tb.getBoundingClientRect();if(r.width<=0||r.height<=0)return JSON.stringify({found:false});return JSON.stringify({found:true,x:r.x+r.width/2,y:r.y+r.height-10});})()")
        .map_err(|e| format!("flow_prompt_failed: {e}"))?;
    ctx.click_pt(&tb, "kotak prompt", "flow_prompt_failed")?;
    sleep_ms(300);
    // Pilih isi lama (operasi seleksi saja), lalu paste asli
    // menimpa seleksi — perilaku yang sama seperti mengetik
    // manual sesudah Ctrl+A.
    let _ = ctx.eval("(()=>{const tb=document.querySelector('div[role=\"textbox\"]');if(tb){tb.focus();document.execCommand('selectAll',false,null);}return JSON.stringify({ok:true});})()");
    ctx.paste(prompt, "flow_prompt_failed")?;
    sleep_ms(600);
    // Verifikasi baca-balik: panjang + kepala/ekor teks.
    let want: String = prompt.chars().filter(|c| !c.is_whitespace()).collect();
    let v = ctx
        .eval("(()=>{const tb=document.querySelector('div[role=\"textbox\"]');return JSON.stringify({text:tb?(tb.textContent||''):''});})()")
        .map_err(|e| format!("flow_prompt_failed: {e}"))?;
    let got_raw = v.get("text").and_then(|t| t.as_str()).unwrap_or("");
    let got: String = got_raw.chars().filter(|c| !c.is_whitespace()).collect();
    let head_ok = want.len() <= 40 || got.starts_with(&want[..40.min(want.len())]);
    let tail_ok = want.len() <= 40 || got.ends_with(&want[want.len().saturating_sub(40)..]);
    if got.len() < want.len().saturating_sub(4) || !head_ok || !tail_ok {
        return Err(format!(
            "flow_prompt_failed: teks prompt tidak terverifikasi (terbaca {} dari {} karakter tanpa spasi)",
            got.len(),
            want.len()
        ));
    }
    ctx.log(&format!("prompt terisi dan terverifikasi ({} karakter)", prompt.len()));
    Ok(())
}

fn pct_present(ctx: &Ctx) -> bool {
    ctx.eval("(()=>{const m=(document.body.innerText||'').match(/\\d{1,3}\\s?%/g);return JSON.stringify({pct:m});})()")
        .map(|v| v.get("pct").map(|p| !p.is_null()).unwrap_or(false))
        .unwrap_or(false)
}

fn dir_snapshot(dir: &std::path::Path) -> std::collections::HashMap<String, u64> {
    let mut out = std::collections::HashMap::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            if let Ok(md) = e.metadata() {
                if md.is_file() {
                    out.insert(e.file_name().to_string_lossy().to_string(), md.len());
                }
            }
        }
    }
    out
}

/// Tunggu berkas BARU yang ukurannya stabil di folder hasil —
/// bukti unduhan benar-benar mendarat (perbaikan khas driver;
/// skrip hanya tahu kliknya terkirim).
fn wait_new_file(
    dir: &std::path::Path,
    before: &std::collections::HashMap<String, u64>,
    timeout_secs: u64,
) -> Option<String> {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    let mut candidate: Option<(String, u64)> = None;
    loop {
        let now = dir_snapshot(dir);
        let fresh: Vec<(String, u64)> = now
            .iter()
            .filter(|(name, size)| !before.contains_key(*name) && **size > 0)
            .map(|(n, s)| (n.clone(), *s))
            .collect();
        if let Some((name, size)) = fresh.into_iter().next() {
            match &candidate {
                Some((cn, cs)) if *cn == name && *cs == size => return Some(name),
                _ => candidate = Some((name, size)),
            }
        }
        if Instant::now() >= deadline {
            return None;
        }
        sleep(2);
    }
}

/// Eval target unduh dari judul baru (port newTitleTargets).
fn eval_new_targets(ctx: &Ctx, before_texts: &HashSet<String>) -> Vec<serde_json::Value> {
    let before_obj: serde_json::Map<String, serde_json::Value> = before_texts
        .iter()
        .map(|t| (t.clone(), serde_json::Value::Bool(true)))
        .collect();
    let main = format!(
        "(()=>{{const before={};const ts=newTitleTargets(before);return {{targets:ts.map(t=>({{title:t.title,opt:pt(t.opt),btn:pt(t.btn),tile:pt(t.tile)}}))}};}})()",
        serde_json::Value::Object(before_obj)
    );
    ctx.eval(&script(&main))
        .ok()
        .and_then(|v| v.get("targets").and_then(|t| t.as_array()).cloned())
        .unwrap_or_default()
}

fn target_point(t: &serde_json::Value, key: &str) -> Option<(f64, f64)> {
    let p = t.get(key)?;
    if p.is_null() {
        return None;
    }
    let x = p.get("x")?.as_f64()?;
    let y = p.get("y")?.as_f64()?;
    if x <= 0.0 || y <= 0.0 {
        return None;
    }
    Some((x, y))
}

/// Potret item menu saat ini sebagai kunci teks@rect (identitas
/// elemen tidak bertahan antar-eval; teks+posisi adalah padanan
/// praktis dari Set elemen milik skrip).
fn menu_keys(ctx: &Ctx) -> HashSet<String> {
    let v = ctx
        .eval("(()=>{const items=[...document.querySelectorAll('[role=\"menuitem\"]')].map(e=>{const r=e.getBoundingClientRect();return (e.innerText||'').trim()+'@'+Math.round(r.x)+','+Math.round(r.y)+','+Math.round(r.width)+','+Math.round(r.height);});return JSON.stringify({items:items});})()")
        .unwrap_or(serde_json::Value::Null);
    v.get("items")
        .and_then(|i| i.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default()
}

/// Cari item menu yang BARU muncul (tidak ada di potret
/// `before`) dan cocok dengan predikat teks: mode "exact" =
/// teks persis, mode "want" = mengandung teks dicari.
fn find_fresh_menu_item(
    ctx: &Ctx,
    before: &HashSet<String>,
    mode: &str,
    want: &str,
) -> Option<(f64, f64)> {
    let main = format!(
        "(()=>{{const before=new Set({before});const items=[...document.querySelectorAll('[role=\"menuitem\"]')];const key=e=>{{const r=e.getBoundingClientRect();return (e.innerText||'').trim()+'@'+Math.round(r.x)+','+Math.round(r.y)+','+Math.round(r.width)+','+Math.round(r.height);}};let pool=items.filter(e=>!before.has(key(e)));if(pool.length===0)pool=items;let hit=null;if({mode}==='exact'){{hit=pool.find(e=>(e.innerText||'').trim()==={want});}}else if({mode}==='want'){{hit=pool.find(e=>(e.innerText||'').includes({want}));}}else{{hit=pool.find(e=>{{const t=e.innerText||'';return /download/i.test(t)&&!/proyek|project/i.test(t);}});}}if(!hit)return {{found:false}};const p=(()=>{{const r=hit.getBoundingClientRect();if(r.width<=0||r.height<=0)return null;const jx=(Math.random()*2-1)*0.32*(r.width/2);const jy=(Math.random()*2-1)*0.32*(r.height/2);return {{x:r.x+r.width/2+jx,y:r.y+r.height/2+jy}};}})();return p?{{found:true,...p}}:{{found:false}};}})()",
        before = serde_json::json!(before.iter().collect::<Vec<_>>()).to_string(),
        mode = serde_json::json!(mode).to_string(),
        want = serde_json::json!(want).to_string(),
    );
    let v = ctx.eval(&main).ok()?;
    point(&v)
}

fn dismiss_menu(ctx: &Ctx) {
    // Padanan Escape milik skrip untuk menutup menu yang salah.
    let _ = ctx.eval("(()=>{document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}));return JSON.stringify({ok:true});})()");
    sleep_ms(300);
}

#[allow(clippy::too_many_arguments)]
/// Ganti nama berkas hasil yang baru terverifikasi menjadi
/// nama pilihan pengirim (job.result_name, mis. nama folder
/// bahan), mempertahankan ekstensi asli. Kosong = biarkan
/// nama bawaan Flow. Hasil ke-2 dan seterusnya dalam satu
/// job diberi akhiran -2, -3, ... mengikuti urutan unduh.
fn rename_result(
    ctx: &mut Ctx,
    dir: &std::path::Path,
    landed: &str,
    job: &Job,
    ordinal: usize,
) {
    let custom = job.result_name.trim();
    if custom.is_empty() {
        return;
    }
    let src = dir.join(landed);
    let ext = src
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
    match std::fs::rename(&src, &target) {
        Ok(()) => ctx.log(&format!(
            "nama hasil disesuaikan: {}",
            target.file_name().unwrap_or_default().to_string_lossy()
        )),
        Err(e) => ctx.log(&format!(
            "PERINGATAN: gagal mengganti nama hasil ({e}); berkas asli tetap di folder hasil"
        )),
    }
}

/// Tunggu item submenu resolusi muncul dengan polling
/// sampai ±7 dtk: menu kaskade hover terbukti live bisa
/// butuh ±2,5 dtk sesudah klik induknya, sedangkan
/// pembacaan sekali tembak di ±2 dtk meleset dan
/// menggagalkan unduhan (kasus leggingA (4), 2026-12-05).
fn poll_resolution(
    ctx: &mut Ctx,
    before: &HashSet<String>,
    want_res: &str,
) -> Option<(f64, f64)> {
    for _ in 0..17 {
        // Penjaga kartu salah: submenu unduh GAMBAR berisi
        // resolusi 1K/2K tanpa penanda video. Itu berarti menu
        // yang terbuka milik aset gambar, bukan hasil video
        // (kasus user 2026-12-11: percobaan pertama mengunduh
        // gambar). Batalkan sebelum klik apa pun.
        let fresh: Vec<String> = menu_keys(ctx).difference(before).cloned().collect();
        let ada_gambar = fresh.iter().any(|t| t.contains("1K") || t.contains("2K"));
        let ada_video = fresh.iter().any(|t| {
            ["270p", "360p", "720p", "1080p", "4K", "Ukuran asli", "GIF"]
                .iter()
                .any(|m| t.contains(m))
        });
        if ada_gambar && !ada_video {
            ctx.log("submenu unduh gambar (1K/2K) terdeteksi - menu kartu salah, percobaan dibatalkan");
            return None;
        }
        let hit = find_fresh_menu_item(ctx, before, "want", want_res).or_else(|| {
            if want_res != "Ukuran asli" {
                find_fresh_menu_item(ctx, before, "want", "Ukuran asli")
            } else {
                None
            }
        });
        if hit.is_some() {
            return hit;
        }
        sleep_ms(400);
    }
    None
}

/// Berkas hasil yang sah untuk job video. Unduhan gambar
/// (.jpg/.png) yang mendarat berarti menu kartu salah;
/// jangan dihitung selesai dan jangan diganti nama.
fn is_video_file(name: &str) -> bool {
    let n = name.to_lowercase();
    n.ends_with(".mp4") || n.ends_with(".mov") || n.ends_with(".webm")
}

/// Klik DOM pada item menu yang baru muncul (padanan
/// find_fresh_menu_item mode "want", tetapi aktivasinya
/// element.click() di dalam halaman, bukan klik mouse CDP).
/// WAJIB untuk item daun submenu resolusi di UI Flow baru:
/// terbukti live 2026-12-10 bahwa klik mouse sintetis pada
/// tombol "720p - Ukuran asli" mengantarkan urutan kejadian
/// lengkap dan tepercaya (terekam via listener) dan menu
/// tertutup, tetapi aksi unduh TIDAK pernah jalan — sedangkan
/// element.click() memicu toast unduhan dan berkas mendarat.
/// Item menu induk (Opsi lainnya, Download) tetap diklik CDP
/// karena terbukti merespons normal.
fn dom_click_fresh_menu_item(ctx: &Ctx, before: &HashSet<String>, want: &str) -> bool {
    let main = format!(
        "(()=>{{const before=new Set({before});const items=[...document.querySelectorAll('[role=\"menuitem\"]')];const key=e=>{{const r=e.getBoundingClientRect();return (e.innerText||'').trim()+'@'+Math.round(r.x)+','+Math.round(r.y)+','+Math.round(r.width)+','+Math.round(r.height);}};let pool=items.filter(e=>!before.has(key(e)));if(pool.length===0)pool=items;const hit=pool.find(e=>(e.innerText||'').includes({want}));if(!hit)return JSON.stringify({{found:false}});hit.click();return JSON.stringify({{found:true}});}})()",
        before = serde_json::json!(before.iter().collect::<Vec<_>>()).to_string(),
        want = serde_json::json!(want).to_string(),
    );
    ctx.eval(&main)
        .map(|v| {
            v.get("found")
                .and_then(|f| f.as_bool())
                .unwrap_or(false)
        })
        .unwrap_or(false)
}

/// Aktifkan item resolusi di submenu unduh: utamakan klik
/// DOM (lihat dom_click_fresh_menu_item); true bila item
/// ketemu dan diklik.
fn activate_resolution(ctx: &Ctx, before: &HashSet<String>, want_res: &str) -> bool {
    if dom_click_fresh_menu_item(ctx, before, want_res) {
        return true;
    }
    if want_res != "Ukuran asli" {
        return dom_click_fresh_menu_item(ctx, before, "Ukuran asli");
    }
    false
}

/// Tahap akhir jalur editor: submenu resolusi -> klik ->
/// verifikasi berkas mendarat -> ganti nama hasil.
fn finish_editor_download(
    ctx: &mut Ctx,
    job: &Job,
    want_res: &str,
    dl_dir: &std::path::Path,
    dir_before: &std::collections::HashMap<String, u64>,
    sub_before: &HashSet<String>,
    ordinal: usize,
) -> bool {
    let Some((rx, ry)) = poll_resolution(ctx, sub_before, want_res) else {
        dismiss_menu(ctx);
        ctx.log("jalur editor: submenu resolusi tidak tampil");
        return false;
    };
    // Item resolusi UI baru hanya merespons klik DOM; klik
    // mouse CDP jadi cadangan bila item tidak ketemu di DOM.
    if !activate_resolution(ctx, sub_before, want_res)
        && ctx
            .click(rx, ry, &format!("resolusi {want_res} (editor)"), "flow_download_failed")
            .is_err()
    {
        return false;
    }
    ctx.log(&format!("jalur editor: resolusi diklik: {want_res}"));
    match wait_new_file(dl_dir, dir_before, 90) {
        Some(name) if is_video_file(&name) => {
            ctx.log(&format!(
                "unduhan (jalur editor) terverifikasi di folder hasil: {name}"
            ));
            rename_result(ctx, dl_dir, &name, job, ordinal);
            true
        }
        Some(name) => {
            ctx.log(&format!(
                "PERINGATAN jalur editor: yang mendarat bukan video ({name}) - menu kartu salah, tidak dihitung selesai"
            ));
            false
        }
        None => {
            ctx.log(
                "jalur editor: klik unduh terkirim tetapi tidak ada berkas baru dalam 90 dtk",
            );
            false
        }
    }
}

/// Jalur editor untuk mengunduh hasil: dipakai bila
/// tombol "Opsi lainnya" kartu tidak terbaca dari grid.
/// Tata letak grid menyembunyikan tombol kartu sampai
/// hover (rect 0x0) sehingga titik menu tidak pernah
/// terbaca — terbukti live 2026-12-06 di Gisanvutin: dua
/// percobaan job 180e4927 mati di "menu kartu tidak
/// terbaca" sebelum menu unduh sempat dibuka. Klik
/// tengah kartu membuka editor; di sana unduh lewat
/// tombol "Download media" langsung (varian editor
/// media, Werosditan 2026-12-05) atau menu "Opsi
/// lainnya" di bilah atas -> "Download media" (varian
/// editor adegan, Gisanvutin 2026-12-06) — keduanya
/// terbukti live lewat penyelamatan manual.
fn download_via_editor(
    ctx: &mut Ctx,
    job: &Job,
    target: &serde_json::Value,
    want_res: &str,
    dl_dir: &std::path::Path,
    ordinal: usize,
) -> bool {
    let Some((tx, ty)) = target_point(target, "tile").or_else(|| target_point(target, "btn"))
    else {
        ctx.log("jalur editor: titik kartu tidak terbaca");
        return false;
    };
    if ctx.click(tx, ty, "kartu (buka editor)", "flow_download_failed").is_err() {
        return false;
    }
    // Tunggu bilah editor tampil: tombol unduh langsung
    // atau titik tiga bilah atas (y < 110, geometri nyata).
    let probe = script(
        "(()=>{const bs=[...document.querySelectorAll('button')].filter(b=>{const r=b.getBoundingClientRect();return r.width>0&&r.height>0&&r.y<110;});const dl=bs.find(b=>(b.getAttribute('aria-label')||'')==='Download media');if(dl)return {found:true,kind:'direct',...pt(dl)};const opt=bs.find(b=>(b.getAttribute('aria-label')||'')==='Opsi lainnya');if(opt)return {found:true,kind:'menu',...pt(opt)};return {found:false};})()",
    );
    let mut tool = None;
    for _ in 0..10 {
        if let Ok(v) = ctx.eval(&probe) {
            if v.get("found").and_then(|x| x.as_bool()) == Some(true) {
                tool = Some(v);
                break;
            }
        }
        sleep_ms(500);
    }
    let Some(tool) = tool else {
        ctx.log("jalur editor: bilah editor tidak tampil");
        return false;
    };
    let kind = tool.get("kind").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let Some((px, py)) = point(&tool) else {
        return false;
    };
    let dir_before = dir_snapshot(dl_dir);
    if kind == "menu" {
        // Menu editor pada viewport sempit kadang tidak terbuka
        // pada klik pertama atau itemnya terlambat tampil
        // (kasus Rojanzumas 2026-12-11: item tidak tampil pada
        // dua percobaan job, jendela separuh layar zoom 70%):
        // ulangi klik titik tiga dengan verifikasi, maks 3x,
        // meniru pola ensure_picker_open.
        for attempt in 1..=3 {
            let menu_before = menu_keys(ctx);
            if ctx.click(px, py, "Opsi lainnya (editor)", "flow_download_failed").is_err() {
                return false;
            }
            let mut item = None;
            for _ in 0..10 {
                item = find_fresh_menu_item(ctx, &menu_before, "want", "Download media");
                if item.is_some() {
                    break;
                }
                sleep_ms(400);
            }
            if let Some((ix, iy)) = item {
                let sub_before = menu_keys(ctx);
                // Item daun UI baru: utamakan klik DOM (pelajaran
                // item resolusi 2026-12-10), klik CDP cadangan.
                if !dom_click_fresh_menu_item(ctx, &menu_before, "Download media")
                    && ctx.click(ix, iy, "Download media (editor)", "flow_download_failed").is_err()
                {
                    return false;
                }
                return finish_editor_download(ctx, job, want_res, dl_dir, &dir_before, &sub_before, ordinal);
            }
            ctx.log(&format!(
                "jalur editor: item Download media belum tampil sesudah klik ke-{attempt} - ulangi"
            ));
            dismiss_menu(ctx);
            sleep_ms(800);
        }
        ctx.log("jalur editor: item Download media tidak tampil");
        return false;
    }
    let sub_before = menu_keys(ctx);
    if ctx.click(px, py, "Download media (editor)", "flow_download_failed").is_err() {
        return false;
    }
    finish_editor_download(ctx, job, want_res, dl_dir, &dir_before, &sub_before, ordinal)
}

fn generate_and_download(
    app: &AppHandle,
    job: &Job,
    settings: &automation_store::AutomationSettings,
    ctx: &mut Ctx,
    params: &Params,
    observe: bool,
) -> Result<(), String> {
    // Gulir galeri ke atas + tunggu jumlah kartu stabil sebelum
    // memotret (v2.7: potret terlalu dini membaca karya lama
    // sebagai judul baru).
    let _ = ctx.eval(&script(
        "(()=>{try{window.scrollTo(0,0);}catch(e){}const any=document.querySelector('video,img');let el=any;while(el&&el!==document.body){if(el.scrollHeight>el.clientHeight+40){el.scrollTop=0;}el=el.parentElement;}return {ok:true};})()",
    ));
    sleep(1);
    let cards_count = |ctx: &Ctx| -> i64 {
        ctx.eval(&script("(()=>mediaCards().length)()"))
            .ok()
            .and_then(|v| v.as_i64())
            .unwrap_or(0)
    };
    let mut prev = -1i64;
    let mut stable = 0;
    let snap_start = Instant::now();
    while stable < 2 && snap_start.elapsed() < Duration::from_secs(6) {
        let n = cards_count(ctx);
        if n == prev {
            stable += 1;
        } else {
            stable = 0;
        }
        prev = n;
        if stable < 2 {
            sleep_ms(800);
        }
    }
    let before = ctx
        .eval(&script(
            "(()=>{const cards=mediaCards();const texts=[...document.querySelectorAll('button')].map(b=>ctext(b)).filter(t=>!!t);return {cards:cards.map(c=>c.title),texts:texts,videos:document.querySelectorAll('video').length};})()",
        ))
        .map_err(|e| format!("flow_generate_failed: {e}"))?;
    let mut before_titles: HashSet<String> = before
        .get("cards")
        .and_then(|c| c.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default();
    let mut before_texts: HashSet<String> = before
        .get("texts")
        .and_then(|c| c.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default();
    // Nama file masukan job + label hapus tidak pernah boleh
    // jadi target unduh (v2.13).
    for (name, _) in job
        .files
        .iter()
        .map(|n| (n.clone(), ()))
        .collect::<Vec<_>>()
    {
        before_titles.insert(name.clone());
        before_texts.insert(name);
    }
    before_titles.insert("Hapus".to_string());
    before_texts.insert("Hapus".to_string());
    before_titles.insert("Delete".to_string());
    before_texts.insert("Delete".to_string());
    ctx.log(&format!(
        "potret awal ({} kartu): {} video={}",
        before_titles.len(),
        before
            .get("cards")
            .and_then(|c| c.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(" | "))
            .unwrap_or_default(),
        before.get("videos").and_then(|v| v.as_i64()).unwrap_or(0)
    ));

    abort_if_warned(app, ctx, "sebelum generate")?;
    // Klik generate: cari titik segar tepat sebelum klik.
    let gen_script = script(
        "(()=>{const g=byAria('Mulai pembuatan');if(!g||g.disabled)return {found:false};const p=pt(g);return p?{found:true,...p}:{found:false};})()",
    );
    let deadline_gen = Instant::now() + Duration::from_secs(10);
    let mut gen_point: Option<(f64, f64)> = None;
    while Instant::now() < deadline_gen {
        if let Ok(v) = ctx.eval(&gen_script) {
            if let Some(p) = point(&v) {
                gen_point = Some(p);
                break;
            }
        }
        sleep_ms(400);
    }
    let (gx, gy) = gen_point
        .ok_or_else(|| "flow_generate_failed: tombol generate tidak aktif".to_string())?;
    ctx.click(gx, gy, "tombol generate", "flow_generate_failed")?;
    ctx.log(&format!("generate diklik, mode {}", job.mode));

    if observe {
        // Mode observasi (awalan "OBS:"): jangan klik apa pun
        // lagi; catat keadaan halaman berkala lalu selesai.
        ctx.log("MODE OBSERVASI - tidak ada klik sesudah generate");
        let obs_deadline = Instant::now() + Duration::from_secs(8 * 60);
        while Instant::now() < obs_deadline {
            sleep(30);
            let v = ctx
                .eval("(()=>JSON.stringify({videos:document.querySelectorAll('video').length,imgs:document.querySelectorAll('img').length,pct:((document.body.innerText||'').match(/\\d{1,3}\\s?%/g)||[]).slice(0,3)}))()")
                .unwrap_or(serde_json::Value::Null);
            ctx.log(&format!("obs: {v}"));
        }
        return Ok(());
    }

    let dl_dir = automation_store::downloads_dir(app);
    let deadline = Instant::now() + Duration::from_secs(8 * 60);
    let start_wait = Instant::now();
    let mut seen_pct = false;

    if !settings.auto_download {
        // Unduh otomatis mati: tunggu sinyal persen selesai saja.
        ctx.log("unduh otomatis MATI (setelan panel): menunggu generate selesai tanpa mengunduh");
        let mut off_quiet = 0;
        while Instant::now() < deadline {
            sleep(4);
            abort_if_warned(app, ctx, "saat menunggu hasil (unduh mati)")?;
            if pct_present(ctx) {
                seen_pct = true;
                off_quiet = 0;
                continue;
            }
            if seen_pct {
                off_quiet += 1;
                if off_quiet >= 2 {
                    break;
                }
            } else if start_wait.elapsed() > Duration::from_secs(120) {
                break;
            }
        }
        ctx.log("generate selesai (unduh otomatis mati) - hasil di galeri Flow");
        return Ok(());
    }

    let want_count = params.count as usize;
    let mut downloaded: HashSet<String> = HashSet::new();
    let mut attempts: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
    let mut reloaded_once = false;
    let mut quiet_polls = 0u32;
    let mut eval_start: Option<Instant> = None;
    let mut saw_any_target = false;
    let mut done_quiet = 0u32;

    while Instant::now() < deadline && downloaded.len() < want_count {
        sleep(4);
        abort_if_warned(app, ctx, "saat menunggu hasil")?;
        if pct_present(ctx) {
            if !seen_pct {
                ctx.log("progres persen muncul");
            }
            seen_pct = true;
            quiet_polls = 0;
            continue;
        }
        if seen_pct {
            quiet_polls += 1;
            ctx.log(&format!("persen hilang, poll tenang ke-{quiet_polls}"));
            if quiet_polls < 2 {
                continue;
            }
        } else if start_wait.elapsed() < Duration::from_secs(90) {
            continue;
        }
        if eval_start.is_none() {
            eval_start = Some(Instant::now());
        }
        // Target judul baru, dibatasi sisa jatah count.
        let raw_targets = eval_new_targets(ctx, &before_texts);
        let raw_titles: Vec<String> = raw_targets
            .iter()
            .filter_map(|t| t.get("title").and_then(|x| x.as_str()).map(|s| s.to_string()))
            .collect();
        let remaining = want_count - downloaded.len();
        let mut targets: Vec<serde_json::Value> = raw_targets
            .into_iter()
            .filter(|t| {
                let title = t.get("title").and_then(|x| x.as_str()).unwrap_or("");
                !downloaded.contains(title) && attempts.get(title).copied().unwrap_or(0) < 2
            })
            .take(remaining)
            .collect();
        let mut grid_blocked = false;
        if targets.is_empty() && downloaded.is_empty() {
            // Cadangan grid: kartu baru dari daftar kartu galeri.
            let _ = ctx.eval(&script(
                "(()=>{try{window.scrollTo(0,0);}catch(e){}const any=document.querySelector('video,img');let el=any;while(el&&el!==document.body){if(el.scrollHeight>el.clientHeight+40){el.scrollTop=0;}el=el.parentElement;}return {ok:true};})()",
            ));
            sleep_ms(1500);
            let cards = ctx
                .eval(&script(
                    "(()=>{const cards=mediaCards();return {cards:cards.map(c=>({title:c.title,opt:pt(c.opt),btn:pt(c.btn),tile:pt(c.tile)}))};})()",
                ))
                .ok();
            let card_list: Vec<serde_json::Value> = cards
                .as_ref()
                .and_then(|v| v.get("cards"))
                .and_then(|c| c.as_array())
                .cloned()
                .unwrap_or_default();
            let fresh: Vec<serde_json::Value> = card_list
                .iter()
                .filter(|c| {
                    let t = c.get("title").and_then(|x| x.as_str()).unwrap_or("");
                    !before_titles.contains(t)
                })
                .cloned()
                .collect();
            let fresh = if fresh.is_empty() && card_list.len() > before_titles.len() {
                card_list[..card_list.len() - before_titles.len()].to_vec()
            } else if fresh.is_empty() && !card_list.is_empty() {
                vec![card_list[0].clone()]
            } else {
                fresh
            };
            let fresh: Vec<serde_json::Value> = fresh
                .into_iter()
                .filter(|c| {
                    let t = c.get("title").and_then(|x| x.as_str()).unwrap_or("");
                    !job.files.iter().any(|f| f == t) && t != "Hapus" && t != "Delete"
                })
                .collect();
            if let Some(first) = fresh.into_iter().next() {
                let t = first.get("title").and_then(|x| x.as_str()).unwrap_or("").to_string();
                if attempts.get(&t).copied().unwrap_or(0) < 2 {
                    targets = vec![first];
                } else {
                    grid_blocked = true;
                }
            }
        }
        if !targets.is_empty() {
            saw_any_target = true;
            let titles: Vec<String> = targets
                .iter()
                .filter_map(|t| t.get("title").and_then(|x| x.as_str()).map(|s| s.to_string()))
                .collect();
            ctx.log(&format!("judul baru terdeteksi: {}", titles.join(" | ")));
        }
        if targets.is_empty() {
            if !saw_any_target
                && raw_titles.is_empty()
                && eval_start.map(|t| t.elapsed() > Duration::from_secs(120)).unwrap_or(false)
            {
                return Err(
                    "flow_no_result: hasil tidak muncul di galeri 2 menit sesudah generate - kemungkinan generate gagal di sisi Flow; periksa galeri manual"
                        .to_string(),
                );
            }
            if downloaded.is_empty() && (!raw_titles.is_empty() || grid_blocked) {
                return Err(
                    "flow_download_failed: kartu hasil sudah 2x dicoba tetapi menu unduh tak kunjung benar - unduh manual dari galeri"
                        .to_string(),
                );
            }
            if !downloaded.is_empty() {
                done_quiet += 1;
                if done_quiet >= 2 {
                    break;
                }
            }
            continue;
        }
        done_quiet = 0;
        for target in &targets {
            let title = target
                .get("title")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let n = attempts.get(&title).copied().unwrap_or(0) + 1;
            attempts.insert(title.clone(), n);
            ctx.log(&format!("buka menu kartu: {title} (percobaan unduh ke-{n})"));
            // Percobaan kedua: muat ulang halaman dulu. Kartu
            // hasil kadang tampil blank/hitam tanpa tombol menu
            // (kasus user 2026-12-11; reload manual memulihkan
            // render dan percobaan ke-2 berhasil). Titik kartu
            // dipindai ulang sesudah reload karena tata letak
            // bisa bergeser.
            let mut target_owned = target.clone();
            if n >= 2 && !reloaded_once {
                reloaded_once = true;
                ctx.log("percobaan unduh ke-2: memuat ulang halaman agar galeri ter-render segar");
                let _ = ctx.eval("(()=>{location.reload();return JSON.stringify({ok:true});})()");
                sleep_ms(4500);
                let _ = guard_no_popup(ctx);
                let _ = guard_cookie_bar(ctx);
                if let Some(list) = ctx
                    .eval(&script(
                        "(()=>{const cards=mediaCards();return {cards:cards.map(c=>({title:c.title,opt:pt(c.opt),btn:pt(c.btn),tile:pt(c.tile)}))};})()",
                    ))
                    .ok()
                    .and_then(|v| v.get("cards").and_then(|c| c.as_array()).cloned())
                {
                    if let Some(c) = list
                        .iter()
                        .find(|c| c.get("title").and_then(|x| x.as_str()) == Some(title.as_str()))
                    {
                        target_owned = c.clone();
                    }
                }
            }
            let target = &target_owned;
            let mut opt_point = target_point(target, "opt");
            // Paksa kartu jadi pratinjau dulu; pakai menu milik
            // pratinjau bila pratinjau benar menampilkan kartu ini.
            if let Some((bx, by)) = target_point(target, "btn") {
                let _ = ctx.click(bx, by, &format!("kartu {title}"), "flow_download_failed");
                sleep_ms(1500);
                let pv = ctx
                    .eval(&script(
                        "(()=>{const p=previewTarget();if(!p)return {found:false};const o=pt(p.opt);return o?{found:true,title:p.title,...o}:{found:false};})()",
                    ))
                    .unwrap_or(serde_json::Value::Null);
                if pv.get("title").and_then(|x| x.as_str()) == Some(title.as_str()) {
                    if let Some(p) = point(&pv) {
                        opt_point = Some(p);
                        ctx.log(&format!("memakai menu pratinjau untuk: {title}"));
                    }
                }
            }
            if opt_point.is_none() {
                // Klik kartu di atas mengistirahatkan pointer
                // di atas kartu (hover): tombol kartu yang
                // tadinya rect 0x0 bisa kini terbaca. Pindai
                // ulang kartu yang sama sebelum menyerah.
                let rescan = ctx
                    .eval(&script(
                        "(()=>{const cards=mediaCards();return {cards:cards.map(c=>({title:c.title,opt:pt(c.opt),btn:pt(c.btn),tile:pt(c.tile)}))};})()",
                    ))
                    .ok();
                if let Some(list) = rescan
                    .as_ref()
                    .and_then(|v| v.get("cards"))
                    .and_then(|c| c.as_array())
                {
                    if let Some(c) = list.iter().find(|c| {
                        c.get("title").and_then(|x| x.as_str()) == Some(title.as_str())
                    }) {
                        if let Some(p) = target_point(c, "opt") {
                            opt_point = Some(p);
                            ctx.log("menu kartu terbaca sesudah kartu disentuh (hover)");
                        }
                    }
                }
            }
            let Some((ox, oy)) = opt_point else {
                // Menu kartu tetap tidak terbaca (tata letak
                // grid): jatuhkan ke jalur editor.
                let want_res = if params.download_resolution.is_empty() {
                    "Ukuran asli"
                } else {
                    params.download_resolution.as_str()
                };
                if download_via_editor(
                    ctx,
                    job,
                    target,
                    want_res,
                    &dl_dir,
                    downloaded.len() + 1,
                ) {
                    downloaded.insert(title.clone());
                } else {
                    ctx.log(&format!(
                        "menu kartu tidak terbaca dan jalur editor gagal untuk: {title}"
                    ));
                }
                continue;
            };
            let menu_before = menu_keys(ctx);
            if ctx.click(ox, oy, "Opsi lainnya", "flow_download_failed").is_err() {
                continue;
            }
            sleep(2);
            let dl = find_fresh_menu_item(ctx, &menu_before, "exact", "Download")
                .or_else(|| find_fresh_menu_item(ctx, &menu_before, "dl", ""));
            let Some((dx, dy)) = dl else {
                dismiss_menu(ctx);
                continue;
            };
            let sub_before = menu_keys(ctx);
            let dir_before = dir_snapshot(&dl_dir);
            if ctx.click(dx, dy, "menu Download", "flow_download_failed").is_err() {
                continue;
            }
            let want_res = if params.download_resolution.is_empty() {
                "Ukuran asli"
            } else {
                params.download_resolution.as_str()
            };
            // Submenu resolusi adalah menu kaskade hover:
            // tunggu kemunculannya dengan polling.
            let res = poll_resolution(ctx, &sub_before, want_res);
            let Some((rx, ry)) = res else {
                dismiss_menu(ctx);
                continue;
            };
            // Item resolusi UI baru hanya merespons klik DOM;
            // klik mouse CDP jadi cadangan (lihat
            // dom_click_fresh_menu_item).
            if !activate_resolution(ctx, &sub_before, want_res)
                && ctx.click(rx, ry, &format!("resolusi {want_res}"), "flow_download_failed").is_err()
            {
                continue;
            }
            ctx.log(&format!("resolusi diklik: {want_res} untuk kartu: {title}"));
            // Verifikasi berkas benar-benar mendarat.
            match wait_new_file(&dl_dir, &dir_before, 90) {
                Some(name) if is_video_file(&name) => {
                    downloaded.insert(title.clone());
                    ctx.log(&format!("unduhan terverifikasi di folder hasil: {name}"));
                    rename_result(ctx, &dl_dir, &name, job, downloaded.len());
                }
                Some(name) => {
                    ctx.log(&format!(
                        "PERINGATAN: yang mendarat bukan video ({name}) untuk {title} - menu kartu salah, tidak dihitung selesai"
                    ));
                }
                None => {
                    ctx.log(&format!(
                        "PERINGATAN: klik unduh terkirim untuk {title} tetapi tidak ada berkas baru di folder hasil dalam 90 dtk"
                    ));
                }
            }
        }
    }
    if downloaded.len() >= want_count {
        ctx.log(&format!("kuota unduhan job terpenuhi: {} hasil", downloaded.len()));
        return Ok(());
    }
    if !downloaded.is_empty() {
        ctx.log(&format!(
            "unduh sebagian: {} dari {} hasil terverifikasi",
            downloaded.len(),
            want_count
        ));
        return Ok(());
    }
    if saw_any_target || seen_pct {
        // Generate terlihat berjalan tetapi unduh tidak tuntas
        // sampai batas 8 menit: hasil ada di galeri (pola skrip:
        // lapor selesai dengan peringatan, bukan gagal).
        ctx.log("timeout 8 menit tanpa unduhan terverifikasi - hasil kemungkinan ada di galeri, unduh manual");
        return Ok(());
    }
    Err("flow_download_failed: tidak ada hasil yang terunduh".to_string())
}
