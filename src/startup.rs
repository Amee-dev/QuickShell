//! Opt-in per-user Windows sign-in registration. Never write a setting on a normal launch.
use std::{io, os::windows::ffi::OsStrExt, path::Path, ptr::null_mut};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
        Globalization::{CSTR_EQUAL, CompareStringOrdinal},
        System::Registry::*,
    },
    core::{PCWSTR, w},
};

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const NAME: PCWSTR = w!("QuickShell");

fn command(path: &Path) -> Vec<u16> {
    let mut value = vec![b'"' as u16];
    value.extend(path.as_os_str().encode_wide());
    value.extend("\" --background\0".encode_utf16());
    value
}

fn value() -> io::Result<Option<Vec<u16>>> {
    let mut data = vec![0u16; 32768];
    let mut bytes = (data.len() * 2) as u32;
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            RRF_RT_REG_SZ,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    match code {
        ERROR_FILE_NOT_FOUND => Ok(None),
        ERROR_SUCCESS => {
            data.truncate(bytes as usize / 2);
            Ok(Some(data))
        }
        _ => Err(io::Error::from_raw_os_error(code as i32)),
    }
}

fn owns_entry(data: &[u16], path: &Path) -> bool {
    // Windows launchers may normalize path case. Compare only the quoted
    // executable case-insensitively and require the exact background arguments.
    let expected = command(path);
    let n = path.as_os_str().encode_wide().count() + 2;
    if data.len() != expected.len() || data[n..] != expected[n..] {
        return false;
    }
    // Explicit lengths preserve embedded zeroes in a malformed registry value.
    unsafe {
        CompareStringOrdinal(data.as_ptr(), n as i32, expected.as_ptr(), n as i32, 1) == CSTR_EQUAL
    }
}

pub fn enabled() -> io::Result<bool> {
    let Some(data) = value()? else {
        return Ok(false);
    };
    if !owns_entry(&data, &std::env::current_exe()?) {
        return Err(io::Error::other(
            "Another QuickShell installation owns this startup entry.",
        ));
    }
    Ok(true)
}

pub fn set(enable: bool) -> io::Result<()> {
    if enabled()? == enable {
        return Ok(());
    }
    let data = command(&std::env::current_exe()?);
    let code = unsafe {
        if enable {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            )
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME)
        }
    };
    if code != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(code as i32));
    }
    if enabled()? != enable {
        return Err(io::Error::other("Could not verify startup setting."));
    }
    Ok(())
}

#[test]
fn startup_quotes_the_entire_path_and_disables_command_input() {
    let path = Path::new(r"D:\My Apps\QuickShell.exe");
    assert_eq!(
        String::from_utf16(&command(path)).unwrap(),
        "\"D:\\My Apps\\QuickShell.exe\" --background\0"
    );
}

#[test]
fn startup_accepts_case_changes_but_rejects_another_install_or_arguments() {
    let path = Path::new(r"D:\My Apps\QuickShell.exe");
    assert!(owns_entry(
        &command(Path::new(r"d:\my apps\quickshell.EXE")),
        path
    ));
    assert!(!owns_entry(
        &command(Path::new(r"C:\My Apps\QuickShell.exe")),
        path
    ));
    let mut entry = command(path);
    entry.pop();
    entry.extend(" extra\0".encode_utf16());
    assert!(!owns_entry(&entry, path));
}
