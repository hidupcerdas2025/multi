// ============================================================
// JENDELA WEBVIEW2 BERSIH (Tahap 1) — untuk akun keluarga Docs
// (Google Vids / Docs / Slides).
//
// WebView bawaan Tauri (wry) menyuntikkan
//   Object.defineProperty(window, 'ipc', { value: Object.freeze(...) })
// ke setiap halaman. Properti itu non-configurable, sedangkan bundel
// homescreen Google mendeklarasikan 'ipc' di top-level, sehingga
// seluruh JS inti Google mati dengan SyntaxError
// "Identifier 'ipc' has already been declared" dan halaman hanya
// menampilkan "Memuat masalah / JS binary load failure"
// (terbukti live 2026-12-03 lewat DevTools build diagnostik).
//
// Modul ini membuat WebView2 LANGSUNG lewat COM (webview2-com),
// tanpa wry, di jendela Win32 milik sendiri pada satu thread STA
// khusus — tidak ada suntikan 'ipc' sama sekali.
//
// Tahap 1 = jendela terpisah (spike pembuktian). Penempelan sebagai
// child HWND ke area .webview-host dan paritas API penuh adalah
// Tahap 2/3 (lihat rancangan-jendela-webview2-bersih.md).
// ============================================================

use std::path::PathBuf;

/// URL keluarga Docs yang wajib memakai jendela bersih.
pub fn is_clean_url(url: &str) -> bool {
    let Ok(parsed) = url.parse::<tauri::Url>() else {
        return false;
    };
    matches!(
        parsed.host_str(),
        Some("docs.google.com") | Some("vids.google.com")
    )
}

/// Apakah akun ini sedang dikelola jalur bersih? Dipakai lib.rs
/// untuk merutekan perintah close/reload/remove.
#[cfg(windows)]
pub fn owns_account(account_id: Option<&str>) -> bool {
    imp::owns_account(account_id)
}

#[cfg(not(windows))]
pub fn owns_account(_account_id: Option<&str>) -> bool {
    false
}

#[cfg(windows)]
pub fn open<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    account_id: String,
    url: String,
) -> Result<(), String> {
    imp::open(app, account_id, url)
}

#[cfg(not(windows))]
pub fn open<R: tauri::Runtime>(
    _app: &tauri::AppHandle<R>,
    _account_id: String,
    _url: String,
) -> Result<(), String> {
    Err("jendela WebView2 bersih hanya tersedia di Windows".to_string())
}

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

#[cfg(windows)]
mod imp {
    use super::*;
    use std::cell::RefCell;
    use std::collections::{HashMap, HashSet};
    use std::sync::mpsc;
    use std::sync::{Mutex, OnceLock};

    use tauri::path::BaseDirectory;
    use tauri::{AppHandle, Manager, Runtime};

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
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
        PeekMessageW, RegisterClassW, SetWindowTextW, ShowWindow, TranslateMessage, CW_USEDEFAULT,
        MSG, PM_REMOVE, SW_HIDE, SW_SHOW, WM_CLOSE, WM_SIZE, WNDCLASSW, WS_OVERLAPPEDWINDOW,
    };
    use windows_core::{w, Interface, PCWSTR, PWSTR};

    const CLASS_NAME: PCWSTR = w!("AkariuMultiCleanWebView");

    // --------------------------------------------------------
    // Keadaan sisi pemanggil (semua thread): akun yang sudah
    // pernah dibuka lewat jalur bersih + akun aktif terakhir.
    // --------------------------------------------------------
    static OPEN_ACCOUNTS: Mutex<Option<HashSet<String>>> = Mutex::new(None);
    static LAST_ACTIVE: Mutex<Option<String>> = Mutex::new(None);
    static SENDER: OnceLock<Mutex<mpsc::Sender<Cmd>>> = OnceLock::new();

    enum Cmd {
        Open {
            account_id: String,
            url: String,
            profile: PathBuf,
            downloads: PathBuf,
        },
        Hide {
            account_id: String,
        },
        Reload {
            account_id: String,
        },
        Destroy {
            account_id: String,
        },
    }

    pub fn owns_account(account_id: Option<&str>) -> bool {
        match account_id {
            Some(id) => OPEN_ACCOUNTS
                .lock()
                .map(|set| set.as_ref().is_some_and(|s| s.contains(id)))
                .unwrap_or(false),
            None => LAST_ACTIVE
                .lock()
                .map(|active| active.is_some())
                .unwrap_or(false),
        }
    }

    fn validate_account_id(account_id: &str) -> Result<(), String> {
        if account_id.is_empty()
            || account_id.len() > 128
            || !account_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err("invalid account id".to_string());
        }
        Ok(())
    }

    fn profile_path<R: Runtime>(app: &AppHandle<R>, account_id: &str) -> Result<PathBuf, String> {
        let root = app
            .path()
            .resolve("webview-profiles", BaseDirectory::AppLocalData)
            .map_err(|e| e.to_string())?;
        let profile = root.join(account_id);
        if profile.parent() != Some(root.as_path()) {
            return Err("invalid account profile path".to_string());
        }
        Ok(profile)
    }

    pub fn open<R: Runtime>(app: &AppHandle<R>, account_id: String, url: String) -> Result<(), String> {
        validate_account_id(&account_id)?;
        let profile = profile_path(app, &account_id)?;
        let downloads = crate::automation_store::downloads_dir(app);
        let _ = std::fs::create_dir_all(&profile);
        let _ = std::fs::create_dir_all(&downloads);
        {
            let mut set = OPEN_ACCOUNTS
                .lock()
                .map_err(|_| "clean state unavailable")?;
            set.get_or_insert_with(HashSet::new).insert(account_id.clone());
        }
        *LAST_ACTIVE
            .lock()
            .map_err(|_| "clean state unavailable")? = Some(account_id.clone());
        send_cmd(Cmd::Open {
            account_id,
            url,
            profile,
            downloads,
        })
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
            let mut set = OPEN_ACCOUNTS
                .lock()
                .map_err(|_| "clean state unavailable")?;
            if let Some(set) = set.as_mut() {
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
        std::thread::Builder::new()
            .name("akariu-clean-webview".to_string())
            .spawn(move || clean_thread_main(rx))
            .map_err(|e| e.to_string())?;
        let _ = SENDER.set(Mutex::new(tx));
        SENDER
            .get()
            .ok_or_else(|| "clean sender unavailable".to_string())
    }

    // --------------------------------------------------------
    // Thread STA khusus: semua obyek COM dan jendela hidup di
    // sini. Keadaan hanya disentuh dari thread ini (pump loop,
    // WndProc, dan callback WebView2 semuanya di thread ini).
    // --------------------------------------------------------
    struct AccountWindow {
        hwnd: HWND,
        controller: Option<ICoreWebView2Controller>,
        webview: Option<ICoreWebView2>,
    }

    #[derive(Default)]
    struct CleanState {
        accounts: HashMap<String, AccountWindow>,
        by_hwnd: HashMap<isize, String>,
    }

    thread_local! {
        static STATE: RefCell<CleanState> = RefCell::new(CleanState::default());
    }

    fn clean_thread_main(rx: mpsc::Receiver<Cmd>) {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            register_class();
        }
        let mut msg = MSG::default();
        loop {
            loop {
                match rx.try_recv() {
                    Ok(cmd) => exec_cmd(cmd),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => return,
                }
            }
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    fn register_class() {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(account_wnd_proc),
            hInstance: hinstance(),
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        unsafe {
            let _ = RegisterClassW(&wc);
        }
    }

    fn hinstance() -> HINSTANCE {
        unsafe { GetModuleHandleW(None) }
            .map(|module| HINSTANCE(module.0))
            .unwrap_or_default()
    }

    extern "system" fn account_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_SIZE => {
                STATE.with(|state| {
                    let state = state.borrow();
                    if let Some(acc) = state
                        .by_hwnd
                        .get(&(hwnd.0 as isize))
                        .and_then(|id| state.accounts.get(id))
                    {
                        if let Some(controller) = &acc.controller {
                            let mut rect = RECT::default();
                            unsafe {
                                let _ = GetClientRect(hwnd, &mut rect);
                                let _ = controller.SetBounds(rect);
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            // Tombol X hanya menyembunyikan (meniru semantik close
            // WebviewManager: WebView tetap hidup di cache).
            WM_CLOSE => {
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                LRESULT(0)
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    fn exec_cmd(cmd: Cmd) {
        match cmd {
            Cmd::Open {
                account_id,
                url,
                profile,
                downloads,
            } => exec_open(&account_id, &url, &profile, &downloads),
            Cmd::Hide { account_id } => {
                STATE.with(|state| {
                    if let Some(acc) = state.borrow().accounts.get(&account_id) {
                        unsafe {
                            let _ = ShowWindow(acc.hwnd, SW_HIDE);
                        }
                    }
                });
            }
            Cmd::Reload { account_id } => {
                STATE.with(|state| {
                    if let Some(webview) = state
                        .borrow()
                        .accounts
                        .get(&account_id)
                        .and_then(|acc| acc.webview.as_ref())
                    {
                        unsafe {
                            let _ = webview.Reload();
                        }
                    }
                });
            }
            Cmd::Destroy { account_id } => {
                let removed = STATE.with(|state| {
                    let mut state = state.borrow_mut();
                    let removed = state.accounts.remove(&account_id);
                    if let Some(acc) = &removed {
                        state.by_hwnd.remove(&(acc.hwnd.0 as isize));
                    }
                    removed
                });
                if let Some(acc) = removed {
                    unsafe {
                        if let Some(controller) = &acc.controller {
                            let _ = controller.Close();
                        }
                        let _ = DestroyWindow(acc.hwnd);
                    }
                }
            }
        }
    }

    fn exec_open(account_id: &str, url: &str, profile: &PathBuf, downloads: &PathBuf) {
        // Sudah lengkap -> tampilkan + fokuskan saja.
        let existing = STATE.with(|state| {
            let state = state.borrow();
            state
                .accounts
                .get(account_id)
                .map(|acc| (acc.hwnd, acc.controller.is_some()))
        });
        match existing {
            Some((hwnd, true)) => {
                unsafe {
                    let _ = ShowWindow(hwnd, SW_SHOW);
                }
                focus_account(account_id);
                return;
            }
            Some(_) => return, // sedang dibuat; jendela akan muncul
            None => {}
        }

        let title = format!("AkariuMulti — {account_id}");
        let wide_title = wide(&title);
        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                CLASS_NAME,
                PCWSTR::from_raw(wide_title.as_ptr()),
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                1280,
                800,
                None,
                None,
                Some(hinstance()),
                None,
            )
        }
        .unwrap_or_default();
        if hwnd.0.is_null() {
            eprintln!("[akariu-clean] gagal membuat jendela untuk {account_id}");
            return;
        }
        STATE.with(|state| {
            let mut state = state.borrow_mut();
            state.by_hwnd.insert(hwnd.0 as isize, account_id.to_string());
            state.accounts.insert(
                account_id.to_string(),
                AccountWindow {
                    hwnd,
                    controller: None,
                    webview: None,
                },
            );
        });
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }

        // CATATAN: borrow STATE tidak dipegang selama dua panggilan
        // di bawah ini — wait_for_async_operation memompa pesan, dan
        // WndProc bisa menyentuh STATE dari pesan yang sama.
        let env = match create_environment(profile) {
            Ok(env) => env,
            Err(error) => {
                eprintln!("[akariu-clean] environment gagal untuk {account_id}: {error}");
                destroy_placeholder(account_id);
                return;
            }
        };
        let controller = match create_controller(&env, hwnd) {
            Ok(controller) => controller,
            Err(error) => {
                eprintln!("[akariu-clean] controller gagal untuk {account_id}: {error}");
                destroy_placeholder(account_id);
                return;
            }
        };
        let webview = match unsafe { controller.CoreWebView2() } {
            Ok(webview) => webview,
            Err(error) => {
                eprintln!("[akariu-clean] CoreWebView2 gagal untuk {account_id}: {error}");
                destroy_placeholder(account_id);
                return;
            }
        };
        unsafe {
            let mut rect = RECT::default();
            let _ = GetClientRect(hwnd, &mut rect);
            let _ = controller.SetBounds(rect);
            let _ = controller.SetIsVisible(true);
            if let Ok(settings) = webview.Settings() {
                // Fase diagnostik: DevTools dibuka agar halaman
                // keluarga Docs bisa diperiksa dari dalam aplikasi.
                // Untuk build pembeli, matikan bersamaan dengan
                // melepas fitur Cargo "devtools".
                let _ = settings.SetAreDevToolsEnabled(true);
            }
        }
        register_handlers(&webview, hwnd, downloads);
        STATE.with(|state| {
            if let Some(acc) = state.borrow_mut().accounts.get_mut(account_id) {
                acc.controller = Some(controller.clone());
                acc.webview = Some(webview.clone());
            }
        });
        navigate(&webview, url);
        unsafe {
            let _ = controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        }
    }

    fn destroy_placeholder(account_id: &str) {
        let removed = STATE.with(|state| {
            let mut state = state.borrow_mut();
            let removed = state.accounts.remove(account_id);
            if let Some(acc) = &removed {
                state.by_hwnd.remove(&(acc.hwnd.0 as isize));
            }
            removed
        });
        if let Some(acc) = removed {
            unsafe {
                let _ = DestroyWindow(acc.hwnd);
            }
        }
    }

    fn focus_account(account_id: &str) {
        STATE.with(|state| {
            if let Some(controller) = state
                .borrow()
                .accounts
                .get(account_id)
                .and_then(|acc| acc.controller.as_ref())
            {
                unsafe {
                    let _ = controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
            }
        });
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

    fn register_handlers(webview: &ICoreWebView2, hwnd: HWND, downloads: &PathBuf) {
        unsafe {
            let mut token: i64 = 0;
            // Hanya https yang boleh dimuat (meniru on_navigation).
            let _ = webview.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(|_webview, args| {
                    if let Some(args) = args {
                        let mut uri_ptr = PWSTR::null();
                        if unsafe { args.Uri(&mut uri_ptr) }.is_ok() {
                            let uri = take_pwstr(uri_ptr);
                            if !uri.starts_with("https://") {
                                let _ = unsafe { args.SetCancel(true) };
                            }
                        }
                    }
                    Ok(())
                })),
                &mut token,
            );
            // Popup dibuka di WebView yang sama (meniru
            // NewWindowResponse::Deny + navigasi di tempat; alur
            // login Google tetap bekerja tanpa jendela tambahan).
            let _ = webview.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(|webview, args| {
                    if let (Some(webview), Some(args)) = (webview, args) {
                        let mut uri_ptr = PWSTR::null();
                        if unsafe { args.Uri(&mut uri_ptr) }.is_ok() {
                            let uri = take_pwstr(uri_ptr);
                            if uri.starts_with("https://") {
                                let _ = unsafe { args.SetHandled(true) };
                                navigate(&webview, &uri);
                            }
                        }
                    }
                    Ok(())
                })),
                &mut token,
            );
            // Judul jendela mengikuti judul halaman.
            let _ = webview.add_DocumentTitleChanged(
                &DocumentTitleChangedEventHandler::create(Box::new(move |webview, _args| {
                    if let Some(webview) = webview {
                        let mut title_ptr = PWSTR::null();
                        if unsafe { webview.DocumentTitle(&mut title_ptr) }.is_ok() {
                            let title = take_pwstr(title_ptr);
                            if !title.is_empty() {
                                let wide_title = wide(&title);
                                let _ = unsafe {
                                    SetWindowTextW(hwnd, PCWSTR::from_raw(wide_title.as_ptr()))
                                };
                            }
                        }
                    }
                    Ok(())
                })),
                &mut token,
            );
            // Unduhan diarahkan ke folder hasil aplikasi (meniru
            // on_download di webview_manager). DownloadStarting
            // tinggal di ICoreWebView2_4.
            if let Ok(webview4) = webview.cast::<ICoreWebView2_4>() {
                let downloads = downloads.to_path_buf();
                let _ = webview4.add_DownloadStarting(
                    &DownloadStartingEventHandler::create(Box::new(move |_webview, args| {
                        if let Some(args) = args {
                            if let Ok(operation) = unsafe { args.DownloadOperation() } {
                                let mut uri_ptr = PWSTR::null();
                                if unsafe { operation.Uri(&mut uri_ptr) }.is_ok() {
                                    let uri = take_pwstr(uri_ptr);
                                    let name = uri
                                        .split(['?', '#'])
                                        .next()
                                        .unwrap_or("")
                                        .rsplit('/')
                                        .next()
                                        .unwrap_or("")
                                        .replace("%20", " ");
                                    if !name.is_empty() {
                                        let destination = downloads.join(&name);
                                        let wide_dest = wide(&destination.to_string_lossy());
                                        let _ = unsafe {
                                            args.SetResultFilePath(PCWSTR::from_raw(
                                                wide_dest.as_ptr(),
                                            ))
                                        };
                                    }
                                }
                            }
                        }
                        Ok(())
                    })),
                    &mut token,
                );
            }
        }
    }

    fn navigate(webview: &ICoreWebView2, url: &str) {
        let wide_url = wide(url);
        unsafe {
            let _ = webview.Navigate(PCWSTR::from_raw(wide_url.as_ptr()));
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }
}
