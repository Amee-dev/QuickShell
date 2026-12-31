//! A hidden top-level window owns the tray and hotkey for the entire process.
//! Windows pumps messages while hidden. Winit drives the visible renderer.
use crate::startup;
use egui::{Context, ViewportCommand};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    os::windows::io::{FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering::Relaxed},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject},
        UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

const TRAY: u32 = WM_APP + 531;
const SHOW: u32 = WM_APP + 532;
const IDLE: usize = 118;

static SUSPENDING: AtomicBool = AtomicBool::new(false);
const ID: usize = 41;
const BIND: usize = 200;
static REQUEST: AtomicU32 = AtomicU32::new(0);
pub fn take_action() -> Option<usize> {
    REQUEST.swap(0, Relaxed).checked_sub(1).map(|n| n as usize)
}
const OPEN: usize = 1;
const START: usize = 2;
const QUIT: usize = 3;

static READY: AtomicBool = AtomicBool::new(false);
static OPEN_REQUESTED: AtomicBool = AtomicBool::new(false);
static UI: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(null_mut());
static RETRIES: AtomicU32 = AtomicU32::new(0);
const RETRY: usize = 117;
static EXIT: AtomicBool = AtomicBool::new(false);
static TASKBAR: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn find(hwnd: HWND, param: LPARAM) -> i32 {
    // EnumWindows is synchronous. param points to the local variable in owner().
    unsafe {
        if !GetPropW(hwnd, w!("QuickShell.Launcher.Window.v1")).is_null() {
            *(param as *mut HWND) = hwnd;
            return 0;
        }
    }
    1
}

fn owner() -> HWND {
    let mut hwnd: HWND = null_mut();
    unsafe {
        EnumWindows(Some(find), (&mut hwnd as *mut HWND) as isize);
    }
    hwnd
}

fn activate_existing(background: bool) -> bool {
    let hwnd = owner();
    unsafe {
        if hwnd.is_null() {
            return false;
        }
        if !background {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != 0 {
                AllowSetForegroundWindow(pid);
            }
            PostMessageW(hwnd, SHOW, 0, 0);
        }
    }
    true
}

pub struct Tray {
    hwnd: HWND,
    pub hotkey: bool,
    pub conflicts: bool,
}

impl Tray {
    #[cfg(test)]
    pub fn detached() -> Self {
        Self {
            hwnd: null_mut(),
            hotkey: false,
            conflicts: false,
        }
    }
    /// Serialize the lookup and registration if a double-click races sign-in.
    pub fn start(background: bool) -> Option<Self> {
        unsafe {
            let lock = CreateMutexW(null(), 0, w!("Local\\QuickShell.Launcher.Start"));
            let _handle = (!lock.is_null()).then(|| OwnedHandle::from_raw_handle(lock));
            let held = !lock.is_null()
                && matches!(
                    WaitForSingleObject(lock, 3000),
                    WAIT_OBJECT_0 | WAIT_ABANDONED
                );
            let tray = (!activate_existing(background)).then(Self::new);
            if held {
                ReleaseMutex(lock);
            }
            tray
        }
    }

    fn new() -> Self {
        let mut tray = Self {
            hwnd: null_mut(),
            hotkey: false,
            conflicts: false,
        };
        unsafe {
            // A message-only window would miss Explorer's TaskbarCreated broadcast.
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("QuickShell tray"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            if hwnd.is_null() {
                return tray;
            }
            if SetWindowSubclass(hwnd, Some(callback), ID, 0) == 0 {
                DestroyWindow(hwnd);
                return tray;
            }
            tray.hwnd = hwnd;
            SetPropW(hwnd, w!("QuickShell.Launcher.Window.v1"), hwnd);
            TASKBAR.store(RegisterWindowMessageW(w!("TaskbarCreated")), Relaxed);
            let cfg = crate::settings::Settings::load();
            tray.register(cfg.shortcut);
            tray.bind(&cfg.shortcuts);
            install_icon(hwnd);
        }
        tray
    }

    /// Block without polling or creating the renderer until the user requests the UI.
    pub fn wait_for_open(&self) -> bool {
        if self.hwnd.is_null() {
            return true;
        }
        wait_hidden(self.hwnd, 0);
        !EXIT.load(Relaxed)
    }

    pub fn suspended(&self) -> bool {
        SUSPENDING.swap(false, Relaxed) && !EXIT.load(Relaxed)
    }

    pub fn wait_for_resume(&self, seconds: u32) -> bool {
        seconds != 0 && wait_hidden(self.hwnd, seconds)
    }

    pub fn bind(&mut self, entries: &[crate::settings::Shortcut]) -> bool {
        if self.hwnd.is_null() {
            return false;
        }
        REQUEST.store(0, Relaxed);
        self.conflicts = false;
        unsafe {
            for i in 0..32 {
                UnregisterHotKey(self.hwnd, (BIND + i) as i32);
            }
            for (i, e) in entries.iter().enumerate() {
                if let Some(k) = e.key {
                    let k = match k {
                        0 => 0x320,
                        1 => 0x120,
                        2 => 0x620,
                        n => n,
                    };
                    if RegisterHotKey(
                        self.hwnd,
                        (BIND + i) as i32,
                        (k >> 8) as u32 | MOD_NOREPEAT,
                        (k & 255) as u32,
                    ) == 0
                    {
                        self.conflicts = true;
                    }
                }
            }
        }
        !self.conflicts
    }
    pub fn register(&mut self, slot: usize) -> bool {
        if self.hwnd.is_null() {
            return false;
        }
        let (mods, key) = match slot {
            n if n > 2 && crate::settings::valid_hotkey(n) => ((n >> 8) as u32, (n & 255) as u16),
            1 => (MOD_ALT, VK_SPACE),
            2 => (MOD_CONTROL | MOD_SHIFT, VK_SPACE),
            _ => (MOD_CONTROL | MOD_ALT, VK_SPACE),
        };
        unsafe {
            if self.hotkey {
                UnregisterHotKey(self.hwnd, ID as i32);
                RemovePropW(self.hwnd, w!("QuickShell.Hotkey"));
            }
            self.hotkey =
                RegisterHotKey(self.hwnd, ID as i32, mods | MOD_NOREPEAT, key.into()) != 0;
            if self.hotkey {
                SetPropW(self.hwnd, w!("QuickShell.Hotkey"), self.hwnd);
            }
        }
        self.hotkey
    }
    pub fn attach(&self, cc: &winit::window::Window) {
        if self.hwnd.is_null() {
            return;
        }
        let Ok(handle) = cc.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(win) = handle.as_raw() else {
            return;
        };
        let hwnd = win.hwnd.get() as HWND;
        unsafe {
            if SetWindowSubclass(hwnd, Some(ui_callback), ID, self.hwnd as usize) != 0 {
                UI.store(hwnd, Relaxed);
                SetPropW(self.hwnd, w!("QuickShell.UI"), hwnd);
            }
        }
    }
    pub fn hide(&self, ctx: &Context, close: bool) {
        if READY.load(Relaxed) && !UI.load(Relaxed).is_null() {
            OPEN_REQUESTED.store(false, Relaxed);
            SUSPENDING.store(true, Relaxed);
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else if close {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
    }
    pub fn quit(&self, ctx: &Context) {
        EXIT.store(true, Relaxed);
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
}

#[test]
#[ignore = "Run on a Windows desktop with QuickShell in the tray"]
fn live_background() {
    let hwnd = owner();
    assert!(!hwnd.is_null(), "No tray instance registered");
    unsafe {
        assert_eq!(IsWindowVisible(hwnd), 0);
        let ui = GetPropW(hwnd, w!("QuickShell.UI"));
        assert!(ui.is_null() || IsWindowVisible(ui) == 0, "Launcher visible");
        assert!(
            !GetPropW(hwnd, w!("QuickShell.Hotkey")).is_null(),
            "Hotkey not registered"
        );
        let icon = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: hwnd,
            uID: ID as u32,
            ..Default::default()
        };
        let mut rect = RECT::default();
        let status = Shell_NotifyIconGetRect(&icon, &mut rect);
        assert!(
            status >= 0,
            "Explorer cannot find the tray icon: {status:#x}"
        );
        assert_ne!(
            SendMessageTimeoutW(hwnd, WM_NULL, 0, 0, SMTO_ABORTIFHUNG, 2000, null_mut()),
            0,
            "Tray not responding"
        );
        println!(
            "Tray icon present, window hidden, hotkey registered, message loop responsive. UI initialized: {}",
            !ui.is_null()
        );
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        if !self.hwnd.is_null() {
            unsafe {
                DestroyWindow(self.hwnd);
            }
        }
    }
}

fn install_icon(hwnd: HWND) {
    let ok = add_icon(hwnd);
    READY.store(ok, Relaxed);
    unsafe {
        if ok {
            KillTimer(hwnd, RETRY);
            RETRIES.store(0, Relaxed);
        } else if RETRIES.fetch_add(1, Relaxed) >= 30 || SetTimer(hwnd, RETRY, 1000, None) == 0 {
            // Never strand an invisible app if the shell cannot host the icon.
            KillTimer(hwnd, RETRY);
            RETRIES.store(0, Relaxed);
            restore();
        }
    }
}

fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ID as u32,
        ..Default::default()
    }
}

fn add_icon(hwnd: HWND) -> bool {
    let mut info = data(hwnd);
    info.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    info.uCallbackMessage = TRAY;
    for (out, c) in info
        .szTip
        .iter_mut()
        .zip("QuickShell · Right-click for options".encode_utf16())
    {
        *out = c;
    }
    // Use the same multi-resolution icon as Explorer and the task switcher.
    unsafe {
        let module = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null());
        info.hIcon = LoadImageW(
            module,
            std::ptr::without_provenance(1),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_DEFAULTCOLOR,
        );
        if info.hIcon.is_null() {
            return false;
        }
        let ok =
            Shell_NotifyIconW(NIM_ADD, &info) != 0 || Shell_NotifyIconW(NIM_MODIFY, &info) != 0;
        DestroyIcon(info.hIcon);
        ok
    }
}

// Wait for tray input without polling. A one-shot timeout gives frequently
// reopened launchers a warm index, then lets the owner reclaim that memory.
fn wait_hidden(hwnd: HWND, seconds: u32) -> bool {
    let timer = seconds > 0 && unsafe { SetTimer(hwnd, IDLE, seconds * 1000, None) } != 0;
    let mut msg = MSG::default();
    while !OPEN_REQUESTED.load(Relaxed) && !EXIT.load(Relaxed) {
        unsafe {
            match GetMessageW(&mut msg, null_mut(), 0, 0) {
                0 => {
                    EXIT.store(true, Relaxed);
                    PostQuitMessage(msg.wParam as i32);
                    break;
                }
                -1 => {
                    restore();
                    break;
                }
                _ if timer && msg.hwnd == hwnd && msg.message == WM_TIMER && msg.wParam == IDLE => {
                    break;
                }
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }
    if timer {
        unsafe {
            KillTimer(hwnd, IDLE);
        }
    }
    OPEN_REQUESTED.load(Relaxed) && !EXIT.load(Relaxed)
}

fn restore() {
    OPEN_REQUESTED.store(true, Relaxed);
    let hwnd = UI.load(Relaxed);
    if hwnd.is_null() {
        return;
    }
    unsafe {
        ShowWindow(hwnd, SW_RESTORE);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
    }
}

fn menu(hwnd: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            restore();
            return;
        }
        let state = startup::enabled();
        let check = match state {
            Ok(true) => MF_CHECKED,
            Ok(false) => MF_UNCHECKED,
            Err(_) => MF_GRAYED,
        };
        AppendMenuW(menu, MF_STRING, OPEN, w!("Open QuickShell"));
        AppendMenuW(menu, MF_STRING | check, START, w!("Start at sign-in"));
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, QUIT, w!("Quit QuickShell"));
        let mut pos = POINT::default();
        GetCursorPos(&mut pos);
        SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
            pos.x,
            pos.y,
            0,
            hwnd,
            null(),
        );
        DestroyMenu(menu);
        PostMessageW(hwnd, WM_NULL, 0, 0);
        match choice as usize {
            OPEN => restore(),
            START => {
                if let Ok(active) = state
                    && startup::set(!active).is_err()
                {
                    MessageBoxW(
                        hwnd,
                        w!("Could not update the Windows sign-in setting."),
                        w!("QuickShell"),
                        MB_OK | MB_ICONERROR,
                    );
                }
            }
            QUIT => {
                EXIT.store(true, Relaxed);
                let ui = UI.load(Relaxed);
                if !ui.is_null() {
                    // winit processes close requests during redraw.
                    restore();
                    PostMessageW(ui, WM_CLOSE, 0, 0);
                }
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn callback(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    // The subclass owns no borrowed Rust state and is detached with its native window.
    unsafe {
        match msg {
            SHOW => {
                restore();
                return 0;
            }
            WM_HOTKEY if (BIND..BIND + 32).contains(&wp) => {
                REQUEST.store((wp - BIND + 1) as u32, Relaxed);
                restore();
                let ui = UI.load(Relaxed);
                if !ui.is_null() {
                    PostMessageW(ui, WM_PAINT, 0, 0);
                }
                return 0;
            }
            WM_HOTKEY if wp == ID => {
                restore();
                return 0;
            }
            WM_TIMER if wp == RETRY => {
                install_icon(hwnd);
                return 0;
            }
            TRAY => {
                match lp as u32 {
                    WM_LBUTTONUP => restore(),
                    WM_RBUTTONUP => menu(hwnd),
                    _ => {}
                }
                return 0;
            }
            WM_NCDESTROY => {
                READY.store(false, Relaxed);
                KillTimer(hwnd, RETRY);
                Shell_NotifyIconW(NIM_DELETE, &data(hwnd));
                UnregisterHotKey(hwnd, ID as i32);
                RemovePropW(hwnd, w!("QuickShell.Hotkey"));
                RemovePropW(hwnd, w!("QuickShell.UI"));
                RemovePropW(hwnd, w!("QuickShell.Launcher.Window.v1"));
                RemoveWindowSubclass(hwnd, Some(callback), ID);
            }
            m if m != 0 && m == TASKBAR.load(Relaxed) => {
                install_icon(hwnd);
                return 0;
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}

unsafe extern "system" fn ui_callback(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _id: usize,
    tray: usize,
) -> LRESULT {
    unsafe {
        if msg == WM_NCDESTROY {
            UI.store(null_mut(), Relaxed);
            RemovePropW(tray as HWND, w!("QuickShell.UI"));
            RemoveWindowSubclass(hwnd, Some(ui_callback), ID);
        } else if (msg == WM_CLOSE || (msg == WM_SYSCOMMAND && wp as u32 & 0xfff0 == SC_MINIMIZE))
            && !EXIT.load(Relaxed)
            && READY.load(Relaxed)
        {
            if msg == WM_SYSCOMMAND {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
                return 0;
            }
            OPEN_REQUESTED.store(false, Relaxed);
            SUSPENDING.store(true, Relaxed);
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}
