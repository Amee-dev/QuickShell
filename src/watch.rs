//! A single sleeping worker waits for all volumes and a cancellation event.
//! Native buffers stay allocated until Windows completes the pending read.
use std::{
    collections::HashSet,
    ffi::OsString,
    fs::{File, OpenOptions},
    os::windows::{
        ffi::OsStringExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::Arc,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Storage::FileSystem::*,
    System::{IO::*, Threading::*},
};

#[derive(Clone)]
pub struct Stop(Arc<OwnedHandle>);
fn event() -> Option<OwnedHandle> {
    let h = unsafe { CreateEventW(null(), 1, 0, null()) };
    (!h.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(h) })
}
impl Stop {
    pub fn new() -> Option<Self> {
        event().map(|e| Self(Arc::new(e)))
    }
    pub fn signal(&self) {
        unsafe {
            SetEvent(self.0.as_raw_handle());
        }
    }
}
struct Listener {
    folder: PathBuf,
    file: File,
    event: OwnedHandle,
    op: Box<OVERLAPPED>,
    data: Box<[u32]>,
    pending: bool,
}
impl Listener {
    fn new(path: &Path) -> Option<Self> {
        let file = OpenOptions::new()
            .access_mode(FILE_LIST_DIRECTORY)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED)
            .open(path)
            .ok()?;
        let event = event()?;
        let op = Box::new(OVERLAPPED {
            hEvent: event.as_raw_handle(),
            ..Default::default()
        });
        let mut listener = Self {
            folder: path.into(),
            file,
            event,
            op,
            data: vec![0u32; 16384].into_boxed_slice(),
            pending: false,
        };
        listener.arm().then_some(listener)
    }
    fn arm(&mut self) -> bool {
        unsafe {
            ResetEvent(self.event.as_raw_handle());
            self.pending = ReadDirectoryChangesW(
                self.file.as_raw_handle(),
                self.data.as_mut_ptr().cast(),
                size_of_val(&*self.data) as u32,
                1,
                FILE_NOTIFY_CHANGE_DIR_NAME
                    | FILE_NOTIFY_CHANGE_FILE_NAME
                    | FILE_NOTIFY_CHANGE_SIZE,
                null_mut(),
                &mut *self.op,
                None,
            ) != 0
                || GetLastError() == ERROR_IO_PENDING;
        }
        self.pending
    }
    fn drain(&mut self, changes: &mut Changes) -> bool {
        let mut n = 0;
        let ok = unsafe { GetOverlappedResult(self.file.as_raw_handle(), &*self.op, &mut n, 1) };
        self.pending = false;
        if ok == 0 || n == 0 {
            changes.overflow = true;
        } else {
            let mut at = 0;
            let n = n as usize;
            while at + 12 <= n {
                let next = self.data[at / 4] as usize;
                let len = self.data[at / 4 + 2] as usize;
                if at + 12 + len > n || !len.is_multiple_of(2) {
                    changes.overflow = true;
                    break;
                }
                // FILE_NOTIFY_INFORMATION contains a byte-counted UTF-16 relative name.
                let words = unsafe {
                    std::slice::from_raw_parts(
                        self.data.as_ptr().add(at / 4 + 3).cast::<u16>(),
                        len / 2,
                    )
                };
                if changes.paths.len() >= 4096 {
                    changes.overflow = true;
                    break;
                }
                changes
                    .paths
                    .insert(self.folder.join(OsString::from_wide(words)));
                if next == 0 {
                    break;
                }
                if !next.is_multiple_of(4) || next < 12 {
                    changes.overflow = true;
                    break;
                }
                at += next;
            }
        }
        self.arm()
    }
}
impl Drop for Listener {
    fn drop(&mut self) {
        if self.pending {
            unsafe {
                CancelIoEx(self.file.as_raw_handle(), &*self.op);
                let mut n = 0;
                GetOverlappedResult(self.file.as_raw_handle(), &*self.op, &mut n, 1);
            }
        }
    }
}
#[derive(Default)]
pub struct Changes {
    pub paths: HashSet<PathBuf>,
    pub overflow: bool,
}
pub struct Watch {
    stop: Stop,
    dirs: Vec<Listener>,
}
impl Watch {
    pub fn new(roots: &[PathBuf], stop: Stop) -> Self {
        let mut dirs = Vec::<Listener>::new();
        for root in roots {
            if dirs.len() >= 62 || dirs.iter().any(|d| root.starts_with(&d.folder)) {
                continue;
            }
            if let Some(d) = Listener::new(root) {
                dirs.push(d);
            }
        }
        Self { stop, dirs }
    }
    pub fn next(&mut self) -> Option<Changes> {
        let mut changed = Changes::default();
        let mut deadline = None;
        while !self.dirs.is_empty() {
            let handles: Vec<_> = std::iter::once(self.stop.0.as_raw_handle())
                .chain(self.dirs.iter().map(|d| d.event.as_raw_handle()))
                .collect();
            let timeout = deadline.map_or(INFINITE, |t: Instant| {
                t.saturating_duration_since(Instant::now()).as_millis() as u32
            });
            if timeout == 0 {
                return Some(changed);
            }
            let status = unsafe {
                WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, timeout)
            };
            match status {
                WAIT_OBJECT_0 | WAIT_FAILED => return None,
                WAIT_TIMEOUT => return Some(changed),
                n => {
                    let idx = n as usize - 1;
                    if !self.dirs.get_mut(idx)?.drain(&mut changed) {
                        self.dirs.swap_remove(idx);
                    }
                    deadline.get_or_insert_with(|| Instant::now() + Duration::from_millis(650));
                }
            }
        }
        None
    }
}
