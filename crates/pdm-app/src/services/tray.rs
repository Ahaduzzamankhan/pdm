//! Native notification-area (system tray) controller.
//!
//! The controller owns one hidden Win32 message window on a dedicated
//! thread. It does not depend on the GPUI view: it only needs the main
//! window handle and a channel for commands that must reach the engine
//! (pause all, resume all, exit). The UI thread never blocks on tray work.
//!
//! A single icon is created per process. Re-opening or restoring the main
//! window reuses it, so duplicate icons cannot appear.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

use crate::services::Command;

/// Set by the tray "Exit" action and by a real close request when the
/// close-to-tray preference is off. The view polls this and starts the
/// orderly shutdown path (engine flush, then quit).
static EXIT_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Mirrors the "minimize to system tray on close" preference so the native
/// close callback can read it without borrowing the view.
static CLOSE_HIDES: AtomicBool = AtomicBool::new(true);

/// True only after the tray icon was successfully created. Close-to-tray
/// hiding must never engage without a tray (the window would be lost).
static INITIALIZED: AtomicBool = AtomicBool::new(false);

pub fn exit_requested() -> bool {
    EXIT_REQUESTED.load(Ordering::SeqCst)
}

pub fn set_exit_requested(value: bool) {
    EXIT_REQUESTED.store(value, Ordering::SeqCst);
}

pub fn request_exit() {
    set_exit_requested(true);
}

pub fn close_hides_to_tray() -> bool {
    CLOSE_HIDES.load(Ordering::SeqCst)
}

pub fn set_close_hides(value: bool) {
    CLOSE_HIDES.store(value, Ordering::SeqCst);
}

/// Handle a close request from any path (title-bar button, Alt+F4,
/// taskbar). Hides when the preference says so; otherwise asks the view
/// to exit in an orderly way.
pub fn handle_close_request() {
    if close_hides_to_tray() && INITIALIZED.load(Ordering::SeqCst) {
        hide_main();
    } else {
        request_exit();
    }
}

// ---------------------------------------------------------------- Windows

#[cfg(windows)]
mod win {
    use std::mem::size_of;
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
    use std::sync::mpsc::{self, Sender};
    use std::sync::{Arc, Mutex, OnceLock};
    use std::thread::JoinHandle;

    use windows_sys::Win32::Foundation::{
        ERROR_CLASS_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY,
        NOTIFYICONDATAW, Shell_NotifyIconW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, BringWindowToTop, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
        DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowW, GetCursorPos, GetMessageW,
        HWND_NOTOPMOST, HWND_TOPMOST, IDI_APPLICATION, IsIconic, IsWindowVisible, LoadIconW,
        MF_SEPARATOR, MF_STRING, MSG, PostMessageW, RegisterClassW, RegisterWindowMessageW,
        SW_HIDE, SW_RESTORE, SW_SHOW, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetForegroundWindow,
        SetWindowPos, ShowWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage,
        WM_APP, WM_CLOSE, WM_COMMAND, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP,
        WNDCLASSW,
    };

    use crate::services::Command;

    const TRAY_UID: u32 = 1;
    const TRAY_CALLBACK: u32 = WM_APP + 1;
    const ID_OPEN: usize = 1001;
    const ID_PAUSE_ALL: usize = 1002;
    const ID_RESUME_ALL: usize = 1003;
    const ID_STATUS: usize = 1004;
    const ID_EXIT: usize = 1005;
    const CLASS_NAME: &str = "PdmTrayMessageWindow";

    struct Shared {
        main: AtomicIsize,
        commands: Sender<Command>,
        icon: AtomicIsize,
        tooltip: Mutex<String>,
        added: AtomicBool,
        taskbar_created: AtomicU32,
    }

    impl Shared {
        fn hwnd(&self) -> HWND {
            self.main.load(Ordering::SeqCst) as HWND
        }
    }

    static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();

    pub struct TrayHandle {
        hwnd: isize,
        thread: Option<JoinHandle<()>>,
    }

    impl Drop for TrayHandle {
        fn drop(&mut self) {
            if self.hwnd != 0 {
                // WM_CLOSE ends the message loop after the icon is removed.
                unsafe {
                    PostMessageW(self.hwnd as HWND, WM_CLOSE, 0, 0);
                }
            }
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn copy_wide<const N: usize>(dst: &mut [u16; N], src: &str) {
        let encoded = wide(src);
        let count = encoded.len().min(N);
        dst[..count].copy_from_slice(&encoded[..count]);
        if count == N {
            dst[N - 1] = 0;
        }
    }

    fn base_icon(hwnd: HWND) -> NOTIFYICONDATAW {
        let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = TRAY_UID;
        data
    }

    fn add_icon(shared: &Shared, hwnd: HWND) {
        let icon = shared.icon.load(Ordering::SeqCst);
        let mut data = base_icon(hwnd);
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = TRAY_CALLBACK;
        data.hIcon = icon as _;
        let tooltip = shared
            .tooltip
            .lock()
            .map(|value| value.clone())
            .unwrap_or_else(|_| "PDM".to_string());
        copy_wide(&mut data.szTip, &tooltip);
        let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &data) };
        if ok != 0 {
            shared.added.store(true, Ordering::SeqCst);
        }
    }

    fn remove_icon(shared: &Shared, hwnd: HWND) {
        if shared.added.swap(false, Ordering::SeqCst) {
            let data = base_icon(hwnd);
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &data);
            }
        }
    }

    pub fn show_main() {
        let Some(shared) = SHARED.get() else {
            return;
        };
        let hwnd = shared.hwnd();
        if hwnd.is_null() {
            return;
        }
        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            } else if IsWindowVisible(hwnd) == 0 {
                ShowWindow(hwnd, SW_SHOW);
            }
            SetForegroundWindow(hwnd);
        }
    }

    /// Bring the window of an already-running PDM process to the front.
    /// A second launch uses this instead of exiting silently, so a hidden or
    /// buried window can always be recovered.
    pub fn activate_existing() -> bool {
        let title: Vec<u16> = "PDM\0".encode_utf16().collect();
        unsafe {
            let hwnd = FindWindowW(null(), title.as_ptr());
            if hwnd.is_null() {
                return false;
            }
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            } else {
                ShowWindow(hwnd, SW_SHOW);
            }
            // Windows can refuse SetForegroundWindow for a process that the
            // user did not click. The topmost round-trip still lifts the
            // window above the current foreground app, then returns it to a
            // normal z-order at the top.
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            SetWindowPos(
                hwnd,
                HWND_NOTOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            BringWindowToTop(hwnd);
            SetForegroundWindow(hwnd);
            true
        }
    }

    pub fn hide_main() {
        let Some(shared) = SHARED.get() else {
            return;
        };
        let hwnd = shared.hwnd();
        if hwnd.is_null() {
            return;
        }
        unsafe {
            ShowWindow(hwnd, SW_HIDE);
        }
    }

    pub fn set_tooltip(text: &str) {
        let Some(shared) = SHARED.get() else {
            return;
        };
        {
            let Ok(mut slot) = shared.tooltip.lock() else {
                return;
            };
            if *slot == text {
                return;
            }
            *slot = text.to_string();
        }
        let hwnd = shared.hwnd();
        if hwnd.is_null() || !shared.added.load(Ordering::SeqCst) {
            return;
        }
        let mut data = base_icon(hwnd);
        data.uFlags = NIF_TIP;
        copy_wide(&mut data.szTip, text);
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    pub fn notify(title: &str, body: &str) {
        let Some(shared) = SHARED.get() else {
            return;
        };
        let hwnd = shared.hwnd();
        if hwnd.is_null() || !shared.added.load(Ordering::SeqCst) {
            return;
        }
        let mut data = base_icon(hwnd);
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_INFO;
        data.Anonymous.uTimeout = 5000;
        copy_wide(&mut data.szInfoTitle, title);
        copy_wide(&mut data.szInfo, body);
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    fn send(shared: &Shared, command: Command) {
        // A closed channel only happens during shutdown; dropping is correct.
        let _ = shared.commands.send(command);
    }

    fn show_menu(hwnd: HWND) {
        let menu = unsafe { CreatePopupMenu() };
        if menu.is_null() {
            return;
        }
        let open = wide("Open PDM");
        let pause = wide("Pause All Downloads");
        let resume = wide("Resume All Downloads");
        let status = wide("Show Download Status");
        let exit = wide("Exit PDM");
        unsafe {
            AppendMenuW(menu, MF_STRING, ID_OPEN, open.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, ID_PAUSE_ALL, pause.as_ptr());
            AppendMenuW(menu, MF_STRING, ID_RESUME_ALL, resume.as_ptr());
            AppendMenuW(menu, MF_STRING, ID_STATUS, status.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, ID_EXIT, exit.as_ptr());
        }
        let mut point = POINT { x: 0, y: 0 };
        unsafe {
            GetCursorPos(&mut point);
            // Required so the menu closes when the user clicks elsewhere.
            SetForegroundWindow(hwnd);
            let selected = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                point.x,
                point.y,
                0,
                hwnd,
                null(),
            );
            PostMessageW(hwnd, WM_NULL, 0, 0);
            DestroyMenu(menu);
            if selected != 0 {
                activate(selected as usize);
            }
        }
    }

    fn activate(id: usize) {
        let Some(shared) = SHARED.get() else {
            return;
        };
        match id {
            ID_OPEN => show_main(),
            ID_PAUSE_ALL => {
                show_main();
                send(shared, Command::PauseAll);
            }
            ID_RESUME_ALL => {
                show_main();
                send(shared, Command::ResumeAll);
            }
            ID_STATUS => {
                show_main();
                send(shared, Command::ShowStatus);
            }
            ID_EXIT => {
                crate::services::tray::request_exit();
                send(shared, Command::Exit);
            }
            _ => {}
        }
    }

    unsafe extern "system" fn wndproc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let Some(shared) = SHARED.get() else {
            return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
        };
        let taskbar_created = shared.taskbar_created.load(Ordering::SeqCst);
        if taskbar_created != 0 && message == taskbar_created {
            // Explorer restarted: re-add the icon instead of losing it.
            add_icon(shared, hwnd);
            return 0;
        }
        match message {
            TRAY_CALLBACK => {
                match lparam as u32 {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => show_main(),
                    WM_RBUTTONUP => show_menu(hwnd),
                    _ => {}
                }
                0
            }
            WM_COMMAND => {
                activate(wparam & 0xffff);
                0
            }
            _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
        }
    }

    pub fn start(main: isize, commands: Sender<Command>) -> Result<TrayHandle, String> {
        let shared = Arc::new(Shared {
            main: AtomicIsize::new(main),
            commands,
            icon: AtomicIsize::new(0),
            tooltip: Mutex::new("PDM".to_string()),
            added: AtomicBool::new(false),
            taskbar_created: AtomicU32::new(0),
        });
        if SHARED.set(Arc::clone(&shared)).is_err() {
            return Err("tray controller already initialized".to_string());
        }

        let (ready_tx, ready_rx) = mpsc::channel::<Result<isize, String>>();
        let thread = std::thread::Builder::new()
            .name("pdm-tray".to_string())
            .spawn(move || unsafe {
                let instance = GetModuleHandleW(null());
                let class_name = wide(CLASS_NAME);
                let window_name = wide("PDM tray");
                let taskbar_name = wide("TaskbarCreated");
                shared.taskbar_created.store(
                    RegisterWindowMessageW(taskbar_name.as_ptr()),
                    Ordering::SeqCst,
                );

                let mut class: WNDCLASSW = std::mem::zeroed();
                class.lpfnWndProc = Some(wndproc);
                class.hInstance = instance;
                class.lpszClassName = class_name.as_ptr();
                class.hIcon = LoadIconW(null_mut(), IDI_APPLICATION);
                if RegisterClassW(&class) == 0 {
                    let err = GetLastError();
                    if err != ERROR_CLASS_ALREADY_EXISTS {
                        let _ = ready_tx.send(Err(format!("RegisterClassW failed ({err})")));
                        return;
                    }
                }

                let hwnd = CreateWindowExW(
                    0,
                    class_name.as_ptr(),
                    window_name.as_ptr(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    null_mut(),
                    null_mut(),
                    instance,
                    null(),
                );
                if hwnd.is_null() {
                    let _ = ready_tx.send(Err("CreateWindowExW failed".to_string()));
                    return;
                }

                // Prefer the icon embedded by winresource (resource id 1)
                // and fall back to the generic application icon.
                let mut icon = LoadIconW(instance, 1usize as _);
                if icon.is_null() {
                    icon = LoadIconW(null_mut(), IDI_APPLICATION);
                }
                shared.icon.store(icon as isize, Ordering::SeqCst);
                add_icon(&shared, hwnd);
                if !shared.added.load(Ordering::SeqCst) {
                    let _ = ready_tx.send(Err("Shell_NotifyIconW(NIM_ADD) failed".to_string()));
                    DestroyWindow(hwnd);
                    return;
                }
                let _ = ready_tx.send(Ok(hwnd as isize));

                let mut message: MSG = std::mem::zeroed();
                while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                remove_icon(&shared, hwnd);
                DestroyWindow(hwnd);
            })
            .map_err(|err| format!("could not start tray thread: {err}"))?;

        match ready_rx.recv() {
            Ok(Ok(hwnd)) => Ok(TrayHandle {
                hwnd,
                thread: Some(thread),
            }),
            Ok(Err(err)) => Err(err),
            Err(_) => Err("tray thread exited during startup".to_string()),
        }
    }

    pub fn update_main(hwnd: isize) {
        if let Some(shared) = SHARED.get() {
            shared.main.store(hwnd, Ordering::SeqCst);
        }
    }
}

// ---------------------------------------------------------------- not Windows

#[cfg(not(windows))]
mod win {
    use std::sync::mpsc::Sender;

    use crate::services::Command;

    pub struct TrayHandle;

    pub fn start(_main: isize, _commands: Sender<Command>) -> Result<TrayHandle, String> {
        Err("system tray is only implemented on Windows".to_string())
    }

    pub fn show_main() {}
    pub fn hide_main() {}
    pub fn set_tooltip(_text: &str) {}
    pub fn notify(_title: &str, _body: &str) {}
    pub fn update_main(_hwnd: isize) {}
    pub fn activate_existing() -> bool {
        false
    }
}

#[cfg(windows)]
use win::TrayHandle;

#[cfg(not(windows))]
use win::TrayHandle;

use std::sync::{Mutex, OnceLock};

static CONTROLLER: OnceLock<Mutex<Option<TrayHandle>>> = OnceLock::new();

fn controller() -> &'static Mutex<Option<TrayHandle>> {
    CONTROLLER.get_or_init(|| Mutex::new(None))
}

/// Create the tray icon for `main_hwnd`. Safe to call again: the existing
/// icon is reused, so no duplicate icon appears.
pub fn init(main_hwnd: isize, commands: Sender<Command>) -> bool {
    let Ok(mut slot) = controller().lock() else {
        return false;
    };
    if slot.is_some() {
        win::update_main(main_hwnd);
        return true;
    }
    match win::start(main_hwnd, commands) {
        Ok(handle) => {
            INITIALIZED.store(true, Ordering::SeqCst);
            *slot = Some(handle);
            true
        }
        Err(err) => {
            tracing::warn!(error = %err, "system tray is unavailable");
            false
        }
    }
}

/// Update the stored main window handle after the window is recreated.
pub fn update_main_window(main_hwnd: isize) {
    win::update_main(main_hwnd);
}

pub fn show_main() {
    win::show_main();
}

/// Restore the main window of the process that already owns the single
/// instance. Returns false when no PDM window exists (a stale process).
pub fn activate_existing() -> bool {
    win::activate_existing()
}

pub fn hide_main() {
    win::hide_main();
}

pub fn set_tooltip(text: &str) {
    win::set_tooltip(text);
}

pub fn notify(title: &str, body: &str) {
    win::notify(title, body);
}

/// Remove the icon and stop the tray thread. Called on the exit path.
pub fn shutdown() {
    INITIALIZED.store(false, Ordering::SeqCst);
    if let Ok(mut slot) = controller().lock() {
        slot.take();
    }
}

#[cfg(windows)]
pub mod autostart {
    use std::ptr::null_mut;

    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW,
        RegOpenKeyExW, RegSetValueExW,
    };

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Register or remove PDM in the per-user Run key. Uses only the
    /// current user's registry hive, so no elevation is needed.
    #[allow(dead_code)]
    pub fn set_start_with_windows(enabled: bool) -> Result<(), String> {
        let sub_key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        let value_name = wide("PDM");
        let mut key: HKEY = null_mut();
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                sub_key.as_ptr(),
                0,
                KEY_SET_VALUE,
                &mut key,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(format!("could not open the Run registry key ({status})"));
        }
        let result = if enabled {
            let exe = std::env::current_exe().map_err(|err| err.to_string())?;
            let value = format!("\"{}\"", exe.display());
            let encoded: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = (encoded.len() * std::mem::size_of::<u16>()) as u32;
            let status = unsafe {
                RegSetValueExW(
                    key,
                    value_name.as_ptr(),
                    0,
                    REG_SZ,
                    encoded.as_ptr() as *const u8,
                    bytes,
                )
            };
            if status == ERROR_SUCCESS {
                Ok(())
            } else {
                Err(format!("could not write the Run value ({status})"))
            }
        } else {
            let status = unsafe { RegDeleteValueW(key, value_name.as_ptr()) };
            if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                Err(format!("could not remove the Run value ({status})"))
            }
        };
        unsafe {
            RegCloseKey(key);
        }
        result
    }
}

#[cfg(not(windows))]
pub mod autostart {
    pub fn set_start_with_windows(_enabled: bool) -> Result<(), String> {
        Err("start with the operating system is only implemented on Windows".to_string())
    }
}
