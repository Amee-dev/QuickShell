//! Windows boundaries. Search text never becomes a command line.
use crate::catalog::Catalog;
use eframe::egui::{Context, ViewportCommand};
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::AtomicBool;
use windows_sys::{
    Win32::{
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
        UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::{GUID, w},
};

fn folder(id: &GUID) -> Option<PathBuf> {
    let mut ptr = null_mut();
    // The shell allocates a NUL-terminated path with the COM allocator.
    unsafe {
        if SHGetKnownFolderPath(id, 0, null_mut(), &mut ptr) < 0 {
            return None;
        }
        let mut len = 0;
        while *ptr.add(len) != 0 {
            len += 1;
        }
        let path = OsString::from_wide(std::slice::from_raw_parts(ptr, len));
        CoTaskMemFree(ptr.cast());
        Some(path.into())
    }
}

pub fn default_roots() -> Vec<PathBuf> {
    [FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Desktop]
        .iter()
        .filter_map(folder)
        .collect()
}

pub fn programs(cancel: &AtomicBool) -> Catalog {
    let mut catalog = Catalog::default();
    for (id, file, title) in [
        (FOLDERID_System, "notepad.exe", "Notepad"),
        (FOLDERID_System, "calc.exe", "Calculator"),
        (FOLDERID_Windows, "explorer.exe", "File Explorer"),
        (FOLDERID_System, "mspaint.exe", "Paint"),
    ] {
        if let Some(dir) = folder(&id) {
            let path = dir.join(file);
            if path.is_file() {
                catalog.app(title.into(), path);
            }
        }
    }
    let roots = [FOLDERID_CommonPrograms, FOLDERID_Programs]
        .iter()
        .filter_map(folder)
        .collect();
    catalog.scan(roots, true, cancel);
    catalog
}

pub fn activate(path: &Path, reveal: bool) -> Result<(), &'static str> {
    if !path.exists() {
        return Err("Item unavailable. Press F5 to refresh.");
    }
    let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    // All pointers are valid for the calls. Release the PIDL and balance successful COM init.
    let ok = unsafe {
        let initialized = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) >= 0;
        let opened = if reveal {
            let pidl = ILCreateFromPathW(path.as_ptr());
            if pidl.is_null() {
                false
            } else {
                let result = SHOpenFolderAndSelectItems(pidl, 0, null(), 0);
                ILFree(pidl);
                result >= 0
            }
        } else {
            ShellExecuteW(
                null_mut(),
                w!("open"),
                path.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            ) as isize
                > 32
        };
        if initialized {
            CoUninitialize();
        }
        opened
    };
    ok.then_some(()).ok_or("Windows could not open this item.")
}

// A thread-owned hotkey is released by Windows when the process exits.
pub fn hotkey(ctx: Context) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        let ok = RegisterHotKey(
            null_mut(),
            1,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            VK_SPACE.into(),
        ) != 0;
        if tx.send(ok).is_err() || !ok {
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), WM_HOTKEY, WM_HOTKEY) > 0 {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            ctx.request_repaint();
        }
    });
    rx.recv().unwrap_or(false)
}
