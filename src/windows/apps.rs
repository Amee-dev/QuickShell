//! Registered applications have a shell identity, not a filesystem executable.
use super::*;
use std::sync::atomic::Ordering;
use win_shell::Win32::UI::Shell as shell;

const PREFIX: &str = r"shell:AppsFolder\";

fn valid_id(id: &str) -> bool {
    let Some((family, app)) = id.split_once('!') else {
        return false;
    };
    let Some((name, publisher)) = family.rsplit_once('_') else {
        return false;
    };
    !name.is_empty()
        && publisher.len() == 13
        && !app.is_empty()
        && id.len() <= 130
        && publisher.bytes().all(|b| b.is_ascii_alphanumeric())
        && name
            .bytes()
            .chain(app.bytes())
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

pub fn registered(path: &Path) -> bool {
    path.to_str()
        .and_then(|s| s.strip_prefix(PREFIX))
        .is_some_and(valid_id)
}

struct Apartment;
impl Apartment {
    fn enter() -> Option<Self> {
        (unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) } >= 0).then(|| Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

fn display(item: &shell::IShellItem, kind: shell::SIGDN) -> Option<String> {
    // GetDisplayName allocates a string owned by the caller.
    unsafe {
        let ptr = item.GetDisplayName(kind).ok()?;
        let text = ptr.to_string().ok();
        CoTaskMemFree(ptr.0.cast());
        text
    }
}

pub(super) fn discover(catalog: &mut Catalog, cancel: &AtomicBool) {
    if cancel.load(Ordering::Relaxed) {
        return;
    }
    let Some(_apartment) = Apartment::enter() else {
        return;
    };
    // The index worker releases the enumerator and all items before leaving COM.
    let Ok(folder) = (unsafe {
        shell::SHGetKnownFolderItem::<shell::IShellItem>(
            &shell::FOLDERID_AppsFolder,
            shell::KF_FLAG_DEFAULT,
            None,
        )
    }) else {
        return;
    };
    let Ok(entries) = (unsafe {
        folder.BindToHandler::<_, shell::IEnumShellItems>(None, &shell::BHID_EnumItems)
    }) else {
        return;
    };
    while !cancel.load(Ordering::Relaxed) {
        let mut next = [None];
        if unsafe { entries.Next(&mut next, None) }.is_err() {
            break;
        }
        let Some(item) = next[0].take() else { break };
        if let Some(id) = display(&item, shell::SIGDN_PARENTRELATIVEPARSING)
            && valid_id(&id)
            && let Some(title) = display(&item, shell::SIGDN_NORMALDISPLAY)
            && !title.trim().is_empty()
            && !title.contains(['\r', '\n', '\t'])
        {
            catalog.app(title, format!("{PREFIX}{id}").into());
        }
    }
}

// Resolve the same identity for Explorer, launch and icon lookup. No command line.
pub(crate) struct Pidl(pub(super) *mut Common::ITEMIDLIST);
impl Pidl {
    pub(crate) fn parse(path: &Path) -> Option<Self> {
        if !registered(path) {
            return None;
        }
        let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut id = null_mut();
        if unsafe { SHParseDisplayName(wide.as_ptr(), null_mut(), &mut id, 0, null_mut()) } < 0
            || id.is_null()
        {
            return None;
        }
        Some(Self(id))
    }
    pub(crate) fn as_ptr(&self) -> *const Common::ITEMIDLIST {
        self.0
    }
}
impl Drop for Pidl {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(self.0.cast()) }
    }
}

pub(super) fn open(path: &Path, reveal: bool) -> Result<(), &'static str> {
    let _apartment = Apartment::enter();
    let id = Pidl::parse(path).ok_or("App unavailable. Press F5 to refresh.")?;
    let ok = unsafe {
        if reveal {
            SHOpenFolderAndSelectItems(id.0, 0, null(), 0) >= 0
        } else {
            let mut action = SHELLEXECUTEINFOW {
                cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_IDLIST | SEE_MASK_FLAG_NO_UI,
                lpIDList: id.0.cast(),
                nShow: SW_SHOWNORMAL,
                ..Default::default()
            };
            ShellExecuteExW(&mut action) != 0
        }
    };
    ok.then_some(()).ok_or("Windows could not open this app.")
}

#[test]
fn only_packaged_app_targets_are_accepted() {
    for id in [
        "",
        "bad!App",
        "Desktop",
        "Example_1234567890123!App /x",
        "Example_1234567890123!App!Other",
        "Example_1234567890123!App\\file",
    ] {
        assert!(!registered(Path::new(&format!("{PREFIX}{id}"))));
    }
    assert!(registered(Path::new(
        r"shell:AppsFolder\Example_1234567890123!App"
    )));
}
