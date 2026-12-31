//! On-demand desktop operations. No polling thread, window-title log or shell parser.
use super::*;
use win_shell::{
    Win32::{System::Com::*, UI::Shell as sh},
    core::{HSTRING, PCWSTR},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{
        Power::SetSuspendState, ProcessStatus::*, Shutdown::LockWorkStation,
        Threading::GetCurrentProcess,
    },
};

pub fn placement(pointer: bool, w: i32, h: i32) -> Option<(i32, i32)> {
    unsafe {
        let mut p = POINT::default();
        let m = if pointer && GetCursorPos(&mut p) != 0 {
            MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST)
        } else {
            MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY)
        };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(m, &mut info) == 0 {
            return None;
        }
        let r = info.rcWork;
        Some((
            r.left + (r.right - r.left - w).max(0) / 2,
            r.top + (r.bottom - r.top - h).max(0) / 3,
        ))
    }
}
pub fn memory() -> Option<usize> {
    let mut m = PROCESS_MEMORY_COUNTERS::default();
    let n = size_of_val(&m) as u32;
    m.cb = n;
    (unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut m, n) } != 0)
        .then_some(m.WorkingSetSize)
}

#[derive(Clone)]
pub struct Window {
    pub title: String,
    hwnd: usize,
    pid: u32,
}
pub fn windows() -> Vec<Window> {
    unsafe extern "system" fn collect(hwnd: HWND, arg: LPARAM) -> i32 {
        // EnumWindows invokes this synchronously on the calling thread.
        unsafe {
            let list = &mut *(arg as *mut Vec<Window>);
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == std::process::id()
                || IsWindowVisible(hwnd) == 0
                || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
            {
                return 1;
            }
            let mut cloak = 0u32;
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED as u32,
                (&mut cloak as *mut u32).cast(),
                4,
            );
            if cloak != 0 {
                return 1;
            }
            let mut buf = [0; 512];
            let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), 512);
            if n > 0 {
                list.push(Window {
                    title: String::from_utf16_lossy(&buf[..n as usize]),
                    hwnd: hwnd as usize,
                    pid,
                });
            }
            1
        }
    }
    let mut list = Vec::new();
    unsafe {
        EnumWindows(Some(collect), (&mut list as *mut Vec<Window>) as isize);
    }
    list
}
impl Window {
    pub fn activate(&self) -> bool {
        unsafe {
            let h = self.hwnd as HWND;
            let mut pid = 0;
            GetWindowThreadProcessId(h, &mut pid);
            if pid != self.pid || IsWindowVisible(h) == 0 {
                return false;
            }
            if IsIconic(h) != 0 {
                ShowWindowAsync(h, SW_RESTORE);
            }
            SetForegroundWindow(h) != 0
        }
    }
}
pub fn url(target: &str) -> bool {
    if !(target.starts_with("https://") || target == "ms-settings:")
        || target.contains(['\0', '\r', '\n'])
    {
        return false;
    }
    let wide: Vec<_> = target.encode_utf16().chain([0]).collect();
    unsafe {
        ShellExecuteW(
            null_mut(),
            w!("open"),
            wide.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        ) as isize
            > 32
    }
}
pub const POWER: [&str; 5] = [
    "Windows Settings",
    "Lock PC",
    "Sleep",
    "Restart",
    "Shut down",
];
pub fn power(n: usize) -> bool {
    match n {
        0 => url("ms-settings:"),
        1 => unsafe { LockWorkStation() != 0 },
        2 => unsafe { SetSuspendState(false, false, false) },
        3 | 4 => system_dir().is_ok_and(|dir| {
            std::process::Command::new(dir.join("shutdown.exe"))
                .args([if n == 3 { "/r" } else { "/s" }, "/t", "0"])
                .spawn()
                .is_ok()
        }),
        _ => false,
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Copy,
    Move,
    Rename,
    Recycle,
}
impl Op {
    pub fn title(self) -> &'static str {
        match self {
            Self::Copy => "Copy to folder",
            Self::Move => "Move to folder",
            Self::Rename => "Rename",
            Self::Recycle => "Move to Recycle Bin",
        }
    }
}
pub fn valid_leaf(s: &str) -> bool {
    let stem = s
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    !s.is_empty()
        && !s.ends_with([' ', '.'])
        && !s.contains(['/', '\\', ':', '?', '*', '<', '>', '|', '"'])
        && !s.contains(char::is_control)
        && !matches!(stem.as_str(), "CON" | "NUL" | "AUX" | "PRN")
        && !(stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit())
}
/// Use Explorer's confirmation, collision and undo behavior. Never fall back to permanent deletion.
pub fn file_op(op: Op, path: &Path, dest: &Path) -> bool {
    if !path.is_absolute() || path.file_name().is_none() || !path.exists() {
        return false;
    }
    if op == Op::Rename && !dest.to_str().is_some_and(valid_leaf) {
        return false;
    }
    if matches!(op, Op::Copy | Op::Move) && (!dest.is_absolute() || !dest.is_dir()) {
        return false;
    }
    if op == Op::Recycle && path.to_string_lossy().starts_with(r"\\") {
        return false;
    }
    unsafe {
        let Ok(()) = win_shell::Win32::System::Com::CoInitializeEx(
            None,
            win_shell::Win32::System::Com::COINIT_APARTMENTTHREADED,
        )
        .ok() else {
            return false;
        };
        let result = (|| -> win_shell::core::Result<bool> {
            let fo: sh::IFileOperation =
                CoCreateInstance(&sh::FileOperation, None, CLSCTX_INPROC_SERVER)?;
            let source: sh::IShellItem =
                sh::SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None)?;
            let mut flags = sh::FOF_ALLOWUNDO | sh::FOFX_ADDUNDORECORD;
            if op == Op::Recycle {
                flags |= sh::FOFX_RECYCLEONDELETE;
            }
            fo.SetOperationFlags(flags)?;
            match op {
                Op::Recycle => fo.DeleteItem(&source, None)?,
                Op::Rename => fo.RenameItem(&source, &HSTRING::from(dest.as_os_str()), None)?,
                Op::Copy | Op::Move => {
                    let folder: sh::IShellItem =
                        sh::SHCreateItemFromParsingName(&HSTRING::from(dest.as_os_str()), None)?;
                    if op == Op::Copy {
                        fo.CopyItem(&source, &folder, PCWSTR::null(), None)?
                    } else {
                        fo.MoveItem(&source, &folder, PCWSTR::null(), None)?
                    }
                }
            }
            fo.PerformOperations()?;
            Ok(!fo.GetAnyOperationsAborted()?.as_bool())
        })();
        win_shell::Win32::System::Com::CoUninitialize();
        result.unwrap_or(false)
    }
}
#[test]
#[ignore = "Exercises Explorer operations on a temporary file in target"]
fn file_operation_roundtrip() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!("file-test-{}", std::process::id()));
    let dest = root.join("dest");
    let first = root.join("one.txt");
    let renamed = dest.join("two.txt");
    let last = root.join("two.txt");
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir(&dest).unwrap();
    std::fs::write(&first, "fixture").unwrap();
    assert!(file_op(Op::Copy, &first, &dest));
    assert!(file_op(
        Op::Rename,
        &dest.join("one.txt"),
        Path::new("two.txt")
    ));
    assert!(file_op(Op::Move, &renamed, &root));
    assert_eq!(std::fs::read_to_string(&last).unwrap(), "fixture");
    assert!(!renamed.exists());
    std::fs::remove_file(first).unwrap();
    std::fs::remove_file(last).unwrap();
    std::fs::remove_dir(dest).unwrap();
    std::fs::remove_dir(root).unwrap();
}
#[test]
fn safe_names() {
    for n in [
        "..", "..\\file", "COM1.log", "CON", "a:b", "test.", "NUL.txt",
    ] {
        assert!(!valid_leaf(n));
    }
    assert!(valid_leaf("My notes 2.md"));
    assert!(!url("file:///C:/example"));
    assert!(!power(99));
}
