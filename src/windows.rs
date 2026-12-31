//! Windows folders and launching indexed items. Dev commands are handled separately.
mod apps;
use crate::catalog::Catalog;
pub(crate) use apps::{Pidl, registered};

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::AtomicBool;
use windows_sys::{
    Win32::{
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
        UI::{Shell::*, WindowsAndMessaging::*},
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
    use windows_sys::Win32::{
        Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives},
        System::WindowsProgramming::DRIVE_FIXED,
    };
    let mask = unsafe { GetLogicalDrives() };
    let mut roots = Vec::new();
    for n in 0..26 {
        if mask & (1 << n) == 0 {
            continue;
        }
        let letter = b'A' + n;
        let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
        if unsafe { GetDriveTypeW(root.as_ptr()) } == DRIVE_FIXED {
            roots.push(PathBuf::from(OsString::from_wide(&root[..3])));
        }
    }
    // Keep redirected Desktop/Documents/Downloads available, including on OneDrive.
    roots.extend(
        [FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Desktop]
            .iter()
            .filter_map(folder),
    );
    roots
}

#[cfg(test)]
pub fn cache_path() -> Option<PathBuf> {
    index_file(crate::settings::Settings::load().portable)
}
pub fn index_file(portable: bool) -> Option<PathBuf> {
    if portable {
        crate::data::path("files-v2.bin").ok()
    } else {
        folder(&FOLDERID_LocalAppData).map(|p| p.join("QuickShell").join("files-v2.bin"))
    }
}
pub mod desktop;

pub fn windows_dir() -> Option<PathBuf> {
    folder(&FOLDERID_Windows)
}

pub fn system_dir() -> std::io::Result<PathBuf> {
    folder(&FOLDERID_System).ok_or_else(|| std::io::Error::other("System directory unavailable"))
}

pub fn profile_dir() -> std::io::Result<PathBuf> {
    folder(&FOLDERID_Profile).ok_or_else(|| std::io::Error::other("Profile directory unavailable"))
}

pub fn menu_roots() -> Vec<PathBuf> {
    [FOLDERID_CommonPrograms, FOLDERID_Programs]
        .iter()
        .filter_map(folder)
        .collect()
}

pub fn programs(cancel: &AtomicBool) -> Catalog {
    let mut catalog = Catalog::default();
    add_places(&mut catalog.index);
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
    catalog.scan(menu_roots(), true, cancel);
    catalog.visited.clear();
    apps::discover(&mut catalog, cancel);
    catalog
}

// Register destinations without traversing hidden folders or expanding arbitrary variables.
fn add_places(index: &mut crate::search::Index) {
    let known: &[(GUID, &'static [&'static str])] = &[
        (
            FOLDERID_RoamingAppData,
            &["Roaming", "%appdata%", "appdata roaming"],
        ),
        (
            FOLDERID_LocalAppData,
            &[
                "Local AppData",
                "localappdata",
                "%localappdata%",
                "appdata local",
            ],
        ),
        (FOLDERID_LocalAppDataLow, &["LocalLow", "appdata locallow"]),
        (
            FOLDERID_Profile,
            &["Home", "~", "userprofile", "%userprofile%"],
        ),
        (FOLDERID_ProgramData, &["ProgramData", "%programdata%"]),
        (FOLDERID_Startup, &["Startup", "shell:startup"]),
        (FOLDERID_StartMenu, &["Start Menu", "startmenu"]),
        (FOLDERID_Desktop, &["Desktop"]),
        (FOLDERID_Documents, &["Documents", "docs"]),
        (FOLDERID_Downloads, &["Downloads"]),
        (FOLDERID_Pictures, &["Pictures", "photos"]),
        (FOLDERID_Music, &["Music"]),
        (FOLDERID_Videos, &["Videos"]),
        (FOLDERID_Screenshots, &["Screenshots"]),
        (FOLDERID_SavedGames, &["Saved Games", "savedgames"]),
        (
            FOLDERID_ProgramFiles,
            &["Program Files", "programfiles", "%programfiles%"],
        ),
        (FOLDERID_Windows, &["Windows", "%windir%"]),
        (FOLDERID_System, &["System32"]),
    ];
    if let Some(profile) = folder(&FOLDERID_Profile) {
        let path = profile.join("AppData");
        if path.is_dir() {
            index.place(path, &["AppData", "app data"]);
        }
    }
    let temp = std::env::temp_dir();
    if temp.is_absolute() && temp.is_dir() {
        index.place(temp, &["Temp", "%temp%", "%tmp%"]);
    }
    for (id, aliases) in known {
        if let Some(path) = folder(id)
            && path.is_dir()
        {
            index.place(path, aliases);
        }
    }
}

#[test]
fn local_shortcuts_point_to_the_current_windows_profile() {
    use crate::search::{Index, Query};
    let mut index = Index::default();
    add_places(&mut index);
    for (text, path) in [
        (
            "appdata",
            folder(&FOLDERID_Profile).unwrap().join("AppData"),
        ),
        ("%appdata%", folder(&FOLDERID_RoamingAppData).unwrap()),
        ("localappdata", folder(&FOLDERID_LocalAppData).unwrap()),
        ("downloads", folder(&FOLDERID_Downloads).unwrap()),
        ("temp", std::env::temp_dir()),
    ] {
        let hits = index.search(&Query::parse(text, None));
        assert_eq!(hits.items[0].path, path);
        assert!(hits.items[0].path.is_dir());
    }
}

pub fn launch(path: &Path, reveal: bool, admin: bool) -> Result<(), &'static str> {
    if registered(path) {
        if admin {
            return Err("Elevation requires an executable.");
        }
        return apps::open(path, reveal);
    }
    if admin
        && !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    {
        return Err("Elevation requires an executable.");
    }
    if !path.exists() {
        return Err("Item unavailable. Press F5 to refresh.");
    }
    let working_dir = path
        .parent()
        .filter(|_| {
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        })
        .map(|dir| dir.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>());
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
                if admin { w!("runas") } else { w!("open") },
                path.as_ptr(),
                null(),
                working_dir.as_ref().map_or(null(), |dir| dir.as_ptr()),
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

// Expand a named variable only when the resulting string is a local drive path.
// Never evaluate shell syntax or turn a variable into a command.
pub fn browse_path(input: &str) -> Option<PathBuf> {
    let input = input.trim().trim_matches('"');
    let expanded;
    let text = if let Some(rest) = input.strip_prefix('%') {
        let (key, tail) = rest.split_once('%')?;
        if key.is_empty()
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_()-".contains(&b))
        {
            return None;
        }
        expanded = format!("{}{tail}", std::env::var(key).ok()?);
        &expanded
    } else {
        input
    };
    let bytes = text.as_bytes();
    if bytes.len() < 3
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || !matches!(bytes[2], b'/' | b'\\')
        || text[2..].contains([':', '\0', '"', ';'])
    {
        return None;
    }
    Some(text.replace('/', r"\").into())
}

pub fn browse(
    path: &Path,
    filter: Option<crate::search::Kind>,
    cancel: impl Fn() -> bool,
) -> Option<crate::search::Results> {
    use crate::search::{Index, Kind, Query, Results};
    use std::os::windows::fs::MetadataExt;
    use std::sync::Arc;
    let listing = path.as_os_str().as_encoded_bytes().ends_with(b"\\");
    let mut index = Index::default();
    if !listing && let Ok(meta) = path.metadata() {
        if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
            let kind = path_kind(path, meta.is_dir());
            if filter.is_none_or(|k| k == kind || (k == Kind::File && kind == Kind::App)) {
                index.add_sized(path.parent()?, name, kind, meta.len());
            }
        }
    } else {
        let dir = if listing {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Some(Results::default());
        };
        let parent: Arc<Path> = Arc::from(dir);
        for e in entries.flatten() {
            if cancel() {
                return None;
            }
            let Ok(m) = e.metadata() else { continue };
            if m.file_attributes() & (0x2 | 0x4 | 0x400) != 0 {
                continue;
            }
            let name = e.file_name();
            let Some(name) = name.to_str() else { continue };
            index.add_shared(
                &parent,
                name,
                path_kind(Path::new(name), m.is_dir()),
                m.len(),
            );
        }
        index.compact_tail();
        if !listing {
            let term = path.file_name()?.to_str()?;
            let pat = if term.contains(['*', '?']) {
                term.to_owned()
            } else {
                format!("{term}*")
            };
            return index.search_until(&Query::parse(&format!("\"{pat}\""), filter), cancel);
        }
    }
    index.search_until(&Query::parse("*", filter), cancel)
}
fn path_kind(path: &Path, folder: bool) -> crate::search::Kind {
    use crate::search::Kind;
    if folder {
        Kind::Folder
    } else if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("lnk"))
    {
        Kind::App
    } else {
        Kind::File
    }
}
fn terminal_command(path: &Path, powershell: bool) -> std::io::Result<std::process::Command> {
    let dir = if path.is_dir() {
        path
    } else {
        path.parent().ok_or(std::io::ErrorKind::NotFound)?
    };
    let (exe, flag) = if powershell {
        (r"WindowsPowerShell\v1.0\powershell.exe", "-NoProfile")
    } else {
        ("cmd.exe", "/D")
    };
    let mut command = std::process::Command::new(system_dir()?.join(exe));
    command.arg(flag).current_dir(dir);
    Ok(command)
}
pub fn terminal(path: &Path, powershell: bool) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    terminal_command(path, powershell)?
        .creation_flags(windows_sys::Win32::System::Threading::CREATE_NEW_CONSOLE)
        .spawn()?;
    Ok(())
}

#[test]
fn local_navigation_expands_paths_and_filters_direct_children() {
    assert!(browse_path("%USERPROFILE%").unwrap().is_absolute());
    assert!(browse_path(r"\\host\share").is_none());
    assert!(browse_path("cmd echo %USERPROFILE%").is_none());
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    for suffix in [r"\", r"\*.rs", r"\mai", r"\main.rs"] {
        let path = browse_path(&format!("{}{suffix}", dir.display())).unwrap();
        let hits = browse(&path, None, || false).unwrap();
        assert!(hits.position(&dir.join("main.rs")).is_some(), "{suffix}");
        assert!(hits.position(&dir.join(r"ui\theme.rs")).is_none());
    }
}

#[test]
fn terminals_use_selected_directory_without_interpreting_path() {
    use std::os::windows::process::CommandExt;
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    for ps in [false, true] {
        let file = dir.join("main.rs");
        let mut cmd = terminal_command(if ps { &dir } else { &file }, ps).unwrap();
        assert_eq!(cmd.get_current_dir(), Some(dir.as_path()));
        let args = if ps {
            ["-Command", "(Get-Location).Path"]
        } else {
            ["/C", "cd"]
        };
        let out = cmd
            .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success());
        assert!(
            String::from_utf8_lossy(&out.stdout)
                .trim()
                .eq_ignore_ascii_case(&dir.to_string_lossy())
        );
    }
}
