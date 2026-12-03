//! Jendela WebView2 "bersih" (Tahap 2 integrasi) — WebView2 yang
//! dibuat langsung lewat webview2-com, TANPA wry/Tauri, dan sejak
//! Tahap 2 menjadi jendela ANAK (WS_CHILD) di dalam jendela utama
//! aplikasi pada bounds yang sama dengan area WebView wry.
//!
//! Kenapa perlu: wry menyuntikkan
//!   Object.defineProperty(window, 'ipc', { value: Object.freeze({
//!     postMessage: ... }) })
//! (non-configurable) ke SETIAP WebView. Bundel homescreen Google
//! Docs/Vids/Slides mendeklarasikan variabel top-level bernama
//! 'ipc', sehingga seluruh bundel mati dengan SyntaxError
//! "Identifier 'ipc' has already been declared" dan halaman
//! menampilkan "Memuat masalah / JS binary load failure". WebView2
//! mentah tidak menyuntikkan apa pun, jadi keluarga Docs bisa
//! dimuat di sini.
//!
//! Arsitektur:
//! - Satu thread STA khusus ("akariu-clean-webview") memiliki semua
//!   jendela anak + controller WebView2 dan memompa antrean perintah
//!   (mpsc) di sela message loop-nya. Semua obyek COM tinggal dan
//!   hanya disentuh di thread itu.
//! - HWND induk dicari sendiri oleh thread ini (jendela top-level
//!   proses ini yang judulnya diawali "AkariuMulti") supaya modul
//!   tidak terikat pada tipe HWND milik Tauri.
//! - Folder profil per akun SAMA dengan yang dipakai WebviewManager
//!   (AppLocalData/webview-profiles/<account_id>) supaya login dan
//!   cache terbawa antar-mesin; satu profil tidak pernah dibuka dua
//!   mesin sekaligus (routing di lib.rs berdasarkan field engine
//!   akun, dengan URL keluarga Docs sebagai cadangan).
//! - Unduhan diarahkan ke folder hasil aplikasi (automation_store).
//! - Maks 10 jendela bersih hidup sekaligus (LRU, meniru
//!   WebviewManager); yang paling lama tidak dipakai dihancurkan.
//! - DevTools WebView2 diaktifkan selama fase diagnostik; matikan
//!   bersamaan dengan melepas feature "devtools" di Cargo.toml
//!   sebelum build untuk pembeli.

use std::path::PathBuf;
use tauri::{path::BaseDirectory, AppHandle, Manager, Runtime};

/// Host yang tidak bisa dimuat WebView wry (keluarga Google Docs).
pub fn is_clean_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.contains("docs.google.com") || lower.contains("vids.google.com")
}

/// Apakah akun ini harus dibuka di jendela bersih? Field `engine`
/// pada akun yang menang; URL keluarga Docs adalah cadangan untuk
/// akun yang dibuat sebelum field engine ada.
pub fn is_clean_account<R: Runtime>(app: &AppHandle<R>, account_id: &str, url: &str) -> bool {
    if is_clean_url(url) {
        return true;
    }
    #[cfg(windows)]
    {
        if let Ok(accounts) = crate::account_store::load_accounts_vec(app) {
            if accounts
                .iter()
                .any(|a| a.id == account_id && a.engine.as_deref() == Some("clean"))
            {
                return true;
            }
        }
    }
    let _ = app;
    let _ = account_id;
    false
}

#[cfg(windows)]
pub fn open<R: Runtime>(
    app: &AppHandle<R>,
    account_id: String,
    url: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    scale: f64,
) -> Result<(), String> {
    imp::open(app, account_id, url, x, y, width, height, scale)
}

#[cfg(not(windows))]
pub fn open<R: Runtime>(
    _app: &AppHandle<R>,
    _account_id: String,
    _url: String,
    _x: f64,
    _y: f64,
    _width: f64,
    _height: f64,
    _scale: f64,
) -> Result<(), String> {
    Err("Jendela bersih hanya tersedia di Windows".to_string())
}

#[cfg(windows)]
pub fn set_bounds(
    account_id: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    scale: f64,
) -> Result<(), String> {
    imp::set_bounds(account_id, x, y, width, height, scale)
}

#[cfg(not(windows))]
pub fn set_bounds(
    _account_id: String,
    _x: f64,
    _y: f64,
    _width: f64,
    _height: f64,
    _scale: f64,
) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
pub fn navigate(account_id: String, url: String) -> Result<(), String> {
    imp::navigate(account_id, url)
}

#[cfg(not(windows))]
pub fn navigate(_account_id: String, _url: String) -> Result<(), String> {
    Ok(())
}

/// Sembunyikan jendela bersih yang sedang tampil (dipakai saat user
/// beralih ke akun WebView wry).
#[cfg(windows)]
pub fn hide_active() {
    imp::hide_active()
}

#[cfg(not(windows))]
pub fn hide_active() {}

#[cfg(windows)]
pub fn close(account_id: Option<String>) -> Result<(), String> {
    imp::close(account_id)
}

#[cfg(not(windows))]
pub fn close(_account_id: Option<String>) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
pub fn reload(account_id: String) -> Result<(), String> {
    imp::reload(account_id)
}

#[cfg(not(windows))]
pub fn reload(_account_id: String) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
pub fn destroy(account_id: String) -> Result<(), String> {
    imp::destroy(account_id)
}

#[cfg(not(windows))]
pub fn destroy(_account_id: String) -> Result<(), String> {
    Ok(())
}

/// Apakah akun ini sedang dimiliki jalur bersih? Dipakai lib.rs
/// untuk mengarahkan close/reload/resize/navigate/remove tanpa
/// perlu tahu URL-nya.
#[cfg(windows)]
pub fn owns_account(account_id: Option<&str>) -> bool {
    imp::owns_account(account_id)
}

#[cfg(not(windows))]
pub fn owns_account(_account_id: Option<&str>) -> bool {
    false
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::collections::{HashMap, HashSet};
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use std::sync::{mpsc, Mutex, OnceLock};
    use std::time::Duration;
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    // SENGAJA tidak glob-import webview2_com::* — crate itu
    // mengekspor alias `Result<T>` sendiri yang akan menimpa
    // std::result::Result di modul ini.
    use webview2_com::{
        take_pwstr, CoreWebView2EnvironmentOptions,
        CreateCoreWebView2ControllerCompletedHandler,
        CreateCoreWebView2EnvironmentCompletedHandler, DocumentTitleChangedEventHandler,
        DownloadStartingEventHandler, NavigationStartingEventHandler,
        NewWindowRequestedEventHandler,
    };
    use windows::core::{w, BOOL, Interface, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::WindowsAndMessaging::*;

    const MAX_CLEAN_WINDOWS: usize = 10;
    const CLASS_NAME: PCWSTR = w!("AkariuMultiCleanWebView");
    static CLASS_READY: AtomicU64 = AtomicU64::new(0);
    static MAIN_HWND_CACHE: AtomicUsize = AtomicUsize::new(0);

    enum Cmd {
        Open {
            account_id: String,
            url: String,
            profile: PathBuf,
            downloads: PathBuf,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
        },
        SetBounds {
            account_id: String,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
        },
        Navigate {
            account_id: String,
            url: String,
        },
        Hide {
            account_id: String,
        },
        HideActive,
        Reload {
            account_id: String,
        },
        Destroy {
            account_id: String,
        },
    }

    /// Catatan diagnostik ke folder hasil aplikasi (clean-webview.log)
    /// — eprintln tidak terlihat di build rilis.
    fn clean_log(downloads: &PathBuf, msg: &str) {
        let path = downloads.join("clean-webview.log");
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            use std::io::Write;
            let secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let _ = writeln!(file, "[{secs}] {msg}");
        }
    }

    fn phys(v: f64, scale: f64) -> i32 {
        (v * scale).round() as i32
    }

    fn validate_account_id(account_id: &str) -> Result<(), String> {
        if account_id.is_empty()
            || !account_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err("invalid account id".to_string());
        }
        Ok(())
    }

    fn profile_path<R: Runtime>(app: &AppHandle<R>, account_id: &str) -> Result<PathBuf, String> {
        validate_account_id(account_id)?;
        let base = app
            .path()
            .resolve("webview-profiles", BaseDirectory::AppLocalData)
            .map_err(|e| e.to_string())?;
        let dir = base.join(account_id);
        if dir.parent() != Some(base.as_path()) {
            return Err("invalid account profile path".to_string());
        }
        Ok(dir)
    }

    pub fn open<R: Runtime>(
        app: &AppHandle<R>,
        account_id: String,
        url: String,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        scale: f64,
    ) -> Result<(), String> {
        let profile = profile_path(app, &account_id)?;
        let downloads = crate::automation_store::downloads_dir(app);
        {
            let mut opened = OPEN_ACCOUNTS
                .lock()
                .map_err(|_| "clean state unavailable")?;
            let set = opened.get_or_insert_with(HashSet::new);
            set.insert(account_id.clone());
        }
        {
            let mut active = LAST_ACTIVE
                .lock()
                .map_err(|_| "clean state unavailable")?;
            *active = Some(account_id.clone());
        }
        send_cmd(Cmd::Open {
            account_id,
            url,
            profile,
            downloads,
            x: phys(x, scale),
            y: phys(y, scale),
            w: phys(width, scale).max(50),
            h: phys(height, scale).max(50),
        })
    }

    pub fn set_bounds(
        account_id: String,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        scale: f64,
    ) -> Result<(), String> {
        send_cmd(Cmd::SetBounds {
            account_id,
            x: phys(x, scale),
            y: phys(y, scale),
            w: phys(width, scale).max(50),
            h: phys(height, scale).max(50),
        })
    }

    pub fn navigate(account_id: String, url: String) -> Result<(), String> {
        send_cmd(Cmd::Navigate { account_id, url })
    }

    pub fn hide_active() {
        let _ = send_cmd(Cmd::HideActive);
    }

    pub fn close(account_id: Option<String>) -> Result<(), String> {
        let target = match account_id {
            Some(id) => Some(id),
            None => LAST_ACTIVE
                .lock()
                .map_err(|_| "clean state unavailable")?
                .clone(),
        };
        match target {
            Some(id) => send_cmd(Cmd::Hide { account_id: id }),
            None => Ok(()),
        }
    }

    pub fn reload(account_id: String) -> Result<(), String> {
        send_cmd(Cmd::Reload { account_id })
    }

    pub fn destroy(account_id: String) -> Result<(), String> {
        {
            let mut opened = OPEN_ACCOUNTS
                .lock()
                .map_err(|_| "clean state unavailable")?;
            if let Some(set) = opened.as_mut() {
                set.remove(&account_id);
            }
        }
        {
            let mut active = LAST_ACTIVE
                .lock()
                .map_err(|_| "clean state unavailable")?;
            if active.as_deref() == Some(account_id.as_str()) {
                *active = None;
            }
        }
        send_cmd(Cmd::Destroy { account_id })
    }

    pub fn owns_account(account_id: Option<&str>) -> bool {
        let opened = match OPEN_ACCOUNTS.lock() {
            Ok(guard) => guard,
            Err(_) => return false,
        };
        let set = match opened.as_ref() {
            Some(set) => set,
            None => return false,
        };
        match account_id {
            Some(id) => set.contains(id),
            None => !set.is_empty(),
        }
    }

    static OPEN_ACCOUNTS: Mutex<Option<HashSet<String>>> = Mutex::new(None);
    static LAST_ACTIVE: Mutex<Option<String>> = Mutex::new(None);
    static SENDER: OnceLock<Mutex<mpsc::Sender<Cmd>>> = OnceLock::new();

    fn send_cmd(cmd: Cmd) -> Result<(), String> {
        let sender = shared_sender()?;
        sender
            .lock()
            .map_err(|_| "clean queue unavailable")?
            .send(cmd)
            .map_err(|_| "clean webview thread berhenti".to_string())
    }

    fn shared_sender() -> Result<&'static Mutex<mpsc::Sender<Cmd>>, String> {
        if let Some(sender) = SENDER.get() {
            return Ok(sender);
        }
        let (tx, rx) = mpsc::channel::<Cmd>();
        let tx = Mutex::new(tx);
        std::thread::Builder::new()
            .name("akariu-clean-webview".to_string())
            .spawn(move || clean_thread_main(rx))
            .map_err(|e| e.to_string())?;
        let _ = SENDER.set(tx);
        SENDER
            .get()
            .ok_or_else(|| "clean sender unavailable".to_string())
    }

    struct AccountWindow {
        hwnd: HWND,
        controller: ICoreWebView2Controller,
        url: String,
        child: bool,
        bounds: (i32, i32, i32, i32),
    }

    struct CleanState {
        accounts: HashMap<String, AccountWindow>,
        by_hwnd: HashMap<usize, String>,
        usage: HashMap<String, u64>,
        counter: u64,
        visible: Option<String>,
    }

    thread_local! {
        /// State tinggal di thread STA ini juga — window_proc (callback
        /// C di thread yang sama) ikut membacanya untuk WM_SIZE.
        static STATE: std::cell::RefCell<CleanState> = std::cell::RefCell::new(CleanState {
            accounts: HashMap::new(),
            by_hwnd: HashMap::new(),
            usage: HashMap::new(),
            counter: 0,
            visible: None,
        });
    }

    fn clean_thread_main(rx: mpsc::Receiver<Cmd>) {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        register_window_class();
        let mut msg = MSG::default();
        loop {
            loop {
                match rx.try_recv() {
                    Ok(cmd) => STATE.with(|state| {
                        exec_cmd(&mut state.borrow_mut(), cmd)
                    }),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => return,
                }
            }
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        return;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn touch(state: &mut CleanState, account_id: &str) {
        state.counter += 1;
        let counter = state.counter;
        state.usage.insert(account_id.to_string(), counter);
    }

    fn hide_account(state: &mut CleanState, account_id: &str) {
        if let Some(acc) = state.accounts.get(account_id) {
            unsafe {
                ShowWindow(acc.hwnd, SW_HIDE);
            }
        }
        if state.visible.as_deref() == Some(account_id) {
            state.visible = None;
        }
    }

    fn destroy_account(state: &mut CleanState, account_id: &str) {
        if let Some(acc) = state.accounts.remove(account_id) {
            state.by_hwnd.remove(&(acc.hwnd.0 as usize));
            state.usage.remove(account_id);
            if state.visible.as_deref() == Some(account_id) {
                state.visible = None;
            }
            unsafe {
                let _ = acc.controller.Close();
                let _ = DestroyWindow(acc.hwnd);
            }
        }
    }

    fn exec_cmd(state: &mut CleanState, cmd: Cmd) {
        match cmd {
            Cmd::Open {
                account_id,
                url,
                profile,
                downloads,
                x,
                y,
                w,
                h,
            } => exec_open(state, account_id, url, profile, downloads, (x, y, w, h)),
            Cmd::SetBounds {
                account_id,
                x,
                y,
                w,
                h,
            } => {
                if let Some(acc) = state.accounts.get_mut(&account_id) {
                    acc.bounds = (x, y, w, h);
                    unsafe {
                        let _ = SetWindowPos(
                            acc.hwnd,
                            None,
                            x,
                            y,
                            w,
                            h,
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                        let mut rect = RECT::default();
                        let _ = GetClientRect(acc.hwnd, &mut rect);
                        let _ = acc.controller.SetBounds(rect);
                    }
                }
            }
            Cmd::Navigate { account_id, url } => {
                if let Some(acc) = state.accounts.get_mut(&account_id) {
                    acc.url = url.clone();
                    unsafe {
                        if let Ok(core) = acc.controller.CoreWebView2() {
                            let wide: Vec<u16> =
                                url.encode_utf16().chain(std::iter::once(0)).collect();
                            let _ = core.Navigate(PCWSTR::from_raw(wide.as_ptr()));
                        }
                    }
                }
            }
            Cmd::Hide { account_id } => hide_account(state, &account_id),
            Cmd::HideActive => {
                if let Some(id) = state.visible.clone() {
                    hide_account(state, &id);
                }
            }
            Cmd::Reload { account_id } => {
                if let Some(acc) = state.accounts.get(&account_id) {
                    unsafe {
                        if let Ok(core) = acc.controller.CoreWebView2() {
                            let _ = core.Reload();
                        }
                    }
                }
            }
            Cmd::Destroy { account_id } => destroy_account(state, &account_id),
        }
    }

    fn exec_open(
        state: &mut CleanState,
        account_id: String,
        url: String,
        profile: PathBuf,
        downloads: PathBuf,
        bounds: (i32, i32, i32, i32),
    ) {
        touch(state, &account_id);
        clean_log(
            &downloads,
            &format!(
                "open account={account_id} bounds={bounds:?} existing={}",
                state.accounts.contains_key(&account_id)
            ),
        );
        if let Some(acc) = state.accounts.get_mut(&account_id) {
            acc.bounds = bounds;
            let hwnd = acc.hwnd;
            let url_changed = acc.url != url;
            if url_changed {
                acc.url = url.clone();
            }
            unsafe {
                if acc.child {
                    let _ = SetWindowPos(
                        hwnd,
                        Some(HWND_TOP),
                        bounds.0,
                        bounds.1,
                        bounds.2,
                        bounds.3,
                        SWP_NOACTIVATE,
                    );
                    let mut rect = RECT::default();
                    let _ = GetClientRect(hwnd, &mut rect);
                    let _ = acc.controller.SetBounds(rect);
                }
                ShowWindow(hwnd, SW_SHOW);
                let _ = acc.controller.MoveFocus(
                    COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
                );
                if url_changed {
                    if let Ok(core) = acc.controller.CoreWebView2() {
                        let wide: Vec<u16> =
                            url.encode_utf16().chain(std::iter::once(0)).collect();
                        let _ = core.Navigate(PCWSTR::from_raw(wide.as_ptr()));
                    }
                }
            }
            state.visible = Some(account_id);
            return;
        }

        // LRU: batasi jumlah jendela bersih yang hidup.
        if state.accounts.len() >= MAX_CLEAN_WINDOWS {
            let victim = state
                .usage
                .iter()
                .filter(|(id, _)| state.visible.as_deref() != Some(id.as_str()))
                .min_by_key(|(_, used)| **used)
                .map(|(id, _)| id.clone());
            if let Some(victim) = victim {
                destroy_account(state, &victim);
            }
        }

        let parent = find_main_hwnd();
        clean_log(
            &downloads,
            &format!(
                "parent={:?}",
                parent.map(|h| h.0 as usize)
            ),
        );
        let hwnd = match create_window(parent, bounds) {
            Ok(hwnd) => hwnd,
            Err(error) => {
                clean_log(&downloads, &format!("create window failed: {error}"));
                return;
            }
        };
        unsafe {
            let mut crect = RECT::default();
            let _ = GetClientRect(hwnd, &mut crect);
            let mut wrect = RECT::default();
            let _ = GetWindowRect(hwnd, &mut wrect);
            clean_log(
                &downloads,
                &format!(
                    "window created hwnd={:?} client={}x{} window_rect=({},{})-({},{}) visible={}",
                    hwnd.0 as usize,
                    crect.right - crect.left,
                    crect.bottom - crect.top,
                    wrect.left,
                    wrect.top,
                    wrect.right,
                    wrect.bottom,
                    IsWindowVisible(hwnd).as_bool()
                ),
            );
        }
        let env = match create_environment(&profile) {
            Ok(env) => env,
            Err(error) => {
                clean_log(&downloads, &format!("create environment failed: {error}"));
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return;
            }
        };
        let controller = match create_controller(&env, hwnd) {
            Ok(controller) => controller,
            Err(error) => {
                clean_log(&downloads, &format!("create controller failed: {error}"));
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return;
            }
        };
        unsafe {
            let mut rect = RECT::default();
            let _ = GetClientRect(hwnd, &mut rect);
            let _ = controller.SetBounds(rect);
            let _ = controller.SetIsVisible(true);
        }
        let webview = match unsafe { controller.CoreWebView2() } {
            Ok(webview) => webview,
            Err(error) => {
                clean_log(&downloads, &format!("core failed: {error}"));
                unsafe {
                    let _ = controller.Close();
                    let _ = DestroyWindow(hwnd);
                }
                return;
            }
        };
        register_handlers(&webview, hwnd, downloads.clone());
        unsafe {
            let wide: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
            let _ = webview.Navigate(PCWSTR::from_raw(wide.as_ptr()));
            ShowWindow(hwnd, SW_SHOW);
            // Angkat ke z-order teratas di antara jendela anak induk
            // (WebView UI aplikasi adalah saudara seinduk) dan pasang
            // ulang bounds+visible sesudah tampil — obat untuk area
            // hitam walau jendela hidup.
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            let mut rect = RECT::default();
            let _ = GetClientRect(hwnd, &mut rect);
            let _ = controller.SetBounds(rect);
            let _ = controller.SetIsVisible(true);
            let _ = controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        }
        clean_log(
            &downloads,
            &format!("navigated account={account_id} url={url}"),
        );
        state.by_hwnd.insert(hwnd.0 as usize, account_id.clone());
        state.accounts.insert(
            account_id.clone(),
            AccountWindow {
                hwnd,
                controller,
                url,
                child: parent.is_some(),
                bounds,
            },
        );
        state.visible = Some(account_id);
    }

    extern "system" fn enum_main_window_proc(hwnd: HWND, _lparam: LPARAM) -> BOOL {
        unsafe {
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid != GetCurrentProcessId() {
                return BOOL(1);
            }
            let mut buf = [0u16; 128];
            let len = GetWindowTextW(hwnd, &mut buf);
            if len > 0 {
                let title = String::from_utf16_lossy(&buf[..len as usize]);
                if title.starts_with("AkariuMulti") {
                    MAIN_HWND_CACHE.store(hwnd.0 as usize, Ordering::SeqCst);
                    return BOOL(0);
                }
            }
            BOOL(1)
        }
    }

    /// HWND jendela utama aplikasi (induk jendela anak bersih).
    /// Dicari sekali lalu di-cache; divalidasi dengan IsWindow.
    fn find_main_hwnd() -> Option<HWND> {
        let cached = MAIN_HWND_CACHE.load(Ordering::SeqCst);
        if cached != 0 {
            let hwnd = HWND(cached as *mut core::ffi::c_void);
            unsafe {
                if IsWindow(Some(hwnd)).as_bool() {
                    return Some(hwnd);
                }
            }
            MAIN_HWND_CACHE.store(0, Ordering::SeqCst);
        }
        unsafe {
            let _ = EnumWindows(Some(enum_main_window_proc), LPARAM(0));
        }
        let found = MAIN_HWND_CACHE.load(Ordering::SeqCst);
        if found != 0 {
            Some(HWND(found as *mut core::ffi::c_void))
        } else {
            None
        }
    }

    fn register_window_class() {
        if CLASS_READY.swap(1, Ordering::SeqCst) != 0 {
            return;
        }
        unsafe {
            let instance = match GetModuleHandleW(None) {
                Ok(module) => module,
                Err(_) => return,
            };
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(window_proc),
                hInstance: HINSTANCE(instance.0),
                lpszClassName: CLASS_NAME,
                ..Default::default()
            };
            RegisterClassW(&wc);
        }
    }

    fn create_window(
        parent: Option<HWND>,
        bounds: (i32, i32, i32, i32),
    ) -> Result<HWND, String> {
        unsafe {
            let instance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            let (style, ex_style, x, y, w, h, title) = match parent {
                Some(_) => (
                    WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_CLIPSIBLINGS.0),
                    WINDOW_EX_STYLE(0),
                    bounds.0,
                    bounds.1,
                    bounds.2,
                    bounds.3,
                    PCWSTR::null(),
                ),
                None => (
                    WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                    WINDOW_EX_STYLE(0),
                    CW_USEDEFAULT,
                    CW_USEDEFAULT,
                    1280,
                    800,
                    w!("AkariuMulti"),
                ),
            };
            CreateWindowExW(
                ex_style,
                CLASS_NAME,
                title,
                style,
                x,
                y,
                w,
                h,
                parent,
                None,
                Some(HINSTANCE(instance.0)),
                None,
            )
            .map_err(|e| e.to_string())
        }
    }

    extern "system" fn window_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        unsafe {
            match msg {
                WM_SIZE => {
                    // WAJIB try_borrow: window_proc bisa terpanggil
                    // SIN_KRON di tengah exec_cmd (CreateWindowExW dan
                    // pompa pesan wait_for_async_operation mengirim
                    // WM_SIZE saat itu juga) selagi borrow_mut state
                    // masih dipegang. borrow() biasa di sini = panic
                    // di seberang batas FFI = proses mati seketika.
                    // Melompati satu WM_SIZE aman: exec_open memasang
                    // bounds controller secara eksplisit sesudahnya.
                    let _ = STATE.try_with(|state| {
                        if let Ok(state) = state.try_borrow() {
                            if let Some(acc) = state
                                .by_hwnd
                                .get(&(hwnd.0 as usize))
                                .and_then(|id| state.accounts.get(id))
                            {
                                let mut rect = RECT::default();
                                let _ = GetClientRect(hwnd, &mut rect);
                                let _ = acc.controller.SetBounds(rect);
                            }
                        }
                    });
                    LRESULT(0)
                }
                WM_CLOSE => {
                    ShowWindow(hwnd, SW_HIDE);
                    LRESULT(0)
                }
                _ => DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
    }


    fn register_handlers(webview: &ICoreWebView2, hwnd: HWND, downloads: PathBuf) {
        unsafe {
            if let Ok(settings) = webview.Settings() {
                let _ = settings.SetAreDevToolsEnabled(true);
                let _ = settings.SetAreDefaultContextMenusEnabled(true);
                let _ = settings.SetIsZoomControlEnabled(true);
            }
            let mut token = 0i64;
            let nav_webview = webview.clone();
            let _ = webview.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(
                    move |_sender, args| {
                        if let Some(args) = args {
                            let mut uri_ptr = PWSTR::null();
                            if unsafe { args.Uri(&mut uri_ptr) }.is_ok()
                                && !uri_ptr.is_null()
                            {
                                let uri = take_pwstr(uri_ptr);
                                let lower = uri.to_ascii_lowercase();
                                if !lower.starts_with("https://") {
                                    let _ = unsafe { args.SetCancel(true) };
                                }
                            }
                        }
                        let _ = &nav_webview;
                        Ok(())
                    },
                )),
                &mut token,
            );

            let mut token = 0i64;
            let new_webview = webview.clone();
            let _ = webview.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(
                    move |_sender, args| {
                        if let Some(args) = args {
                            let mut uri_ptr = PWSTR::null();
                            if unsafe { args.Uri(&mut uri_ptr) }.is_ok()
                                && !uri_ptr.is_null()
                            {
                                let uri = take_pwstr(uri_ptr);
                                let wide: Vec<u16> = uri
                                    .encode_utf16()
                                    .chain(std::iter::once(0))
                                    .collect();
                                let _ = new_webview
                                    .Navigate(PCWSTR::from_raw(wide.as_ptr()));
                            }
                            let _ = unsafe { args.SetHandled(true) };
                        }
                        Ok(())
                    },
                )),
                &mut token,
            );

            let mut token = 0i64;
            let _ = webview.add_DocumentTitleChanged(
                &DocumentTitleChangedEventHandler::create(Box::new(
                    move |sender, _args| {
                        if let Some(webview) = sender {
                            let mut title_ptr = PWSTR::null();
                            if unsafe { webview.DocumentTitle(&mut title_ptr) }.is_ok()
                                && !title_ptr.is_null()
                            {
                                let title = take_pwstr(title_ptr);
                                if !title.is_empty() {
                                    let full = format!("AkariuMulti — {title}");
                                    let wide: Vec<u16> = full
                                        .encode_utf16()
                                        .chain(std::iter::once(0))
                                        .collect();
                                    // Untuk jendela anak tidak ada title
                                    // bar; SetWindowText tidak berbahaya.
                                    let _ = unsafe {
                                        SetWindowTextW(
                                            hwnd,
                                            PCWSTR::from_raw(wide.as_ptr()),
                                        )
                                    };
                                }
                            }
                        }
                        Ok(())
                    },
                )),
                &mut token,
            );

            if let Ok(webview4) = webview.cast::<ICoreWebView2_4>() {
                let mut token = 0i64;
                let downloads_dir = downloads.clone();
                let _ = webview4.add_DownloadStarting(
                    &DownloadStartingEventHandler::create(Box::new(
                        move |_sender, args| {
                            if let Some(args) = args {
                                if let Ok(operation) =
                                    unsafe { args.DownloadOperation() }
                                {
                                    let mut uri_ptr = PWSTR::null();
                                    if unsafe { operation.Uri(&mut uri_ptr) }.is_ok()
                                        && !uri_ptr.is_null()
                                    {
                                        let uri = take_pwstr(uri_ptr);
                                        let name = uri
                                            .rsplit('/')
                                            .next()
                                            .unwrap_or("download")
                                            .split('?')
                                            .next()
                                            .unwrap_or("download")
                                            .to_string();
                                        let name = if name.is_empty() {
                                            "download".to_string()
                                        } else {
                                            name
                                        };
                                        let target = downloads_dir.join(name);
                                        let wide: Vec<u16> = target
                                            .to_string_lossy()
                                            .encode_utf16()
                                            .chain(std::iter::once(0))
                                            .collect();
                                        let _ = unsafe {
                                            args.SetResultFilePath(PCWSTR::from_raw(
                                                wide.as_ptr(),
                                            ))
                                        };
                                    }
                                }
                            }
                            Ok(())
                        },
                    )),
                    &mut token,
                );
            }
        }
    }

    fn create_environment(profile: &PathBuf) -> Result<ICoreWebView2Environment, String> {
        let (tx, rx) = mpsc::channel::<Result<ICoreWebView2Environment, String>>();
        let folder = profile.clone();
        CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
            Box::new(move |handler| {
                let options = CoreWebView2EnvironmentOptions::default();
                unsafe {
                    options.set_language("id-ID".to_string());
                }
                let options_iface = ICoreWebView2EnvironmentOptions::from(options);
                let wide_folder = wide(&folder.to_string_lossy());
                unsafe {
                    CreateCoreWebView2EnvironmentWithOptions(
                        PCWSTR::null(),
                        PCWSTR::from_raw(wide_folder.as_ptr()),
                        &options_iface,
                        &handler,
                    )
                    .map_err(webview2_com::Error::WindowsError)
                }
            }),
            Box::new(move |error_code, environment| {
                let result = match (error_code, environment) {
                    (Ok(()), Some(env)) => Ok(env),
                    (Err(error), _) => Err(error.to_string()),
                    _ => Err("environment kosong".to_string()),
                };
                let _ = tx.send(result);
                Ok(())
            }),
        )
        .map_err(|e| e.to_string())?;
        rx.recv().map_err(|_| "env channel putus".to_string())?
    }

    fn create_controller(
        env: &ICoreWebView2Environment,
        hwnd: HWND,
    ) -> Result<ICoreWebView2Controller, String> {
        let (tx, rx) = mpsc::channel::<Result<ICoreWebView2Controller, String>>();
        let env = env.clone();
        CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
            Box::new(move |handler| unsafe {
                env.CreateCoreWebView2Controller(hwnd, &handler)
                    .map_err(webview2_com::Error::WindowsError)
            }),
            Box::new(move |error_code, controller| {
                let result = match (error_code, controller) {
                    (Ok(()), Some(controller)) => Ok(controller),
                    (Err(error), _) => Err(error.to_string()),
                    _ => Err("controller kosong".to_string()),
                };
                let _ = tx.send(result);
                Ok(())
            }),
        )
        .map_err(|e| e.to_string())?;
        rx.recv().map_err(|_| "controller channel putus".to_string())?
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }
}
