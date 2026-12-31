//! Ask Explorer for icons only when rows become visible. Shell extensions may block.
use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::{
    collections::HashMap,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::null_mut,
    sync::mpsc::{self, Receiver, SyncSender},
};
use windows_sys::Win32::{
    Graphics::Gdi::*,
    System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
    UI::{Shell::*, WindowsAndMessaging::*},
};

const SIZE: i32 = 32;
type Reply = (PathBuf, Option<ColorImage>);

pub struct Icons {
    queue: SyncSender<PathBuf>,
    ready: Receiver<Reply>,
    cache: HashMap<PathBuf, Option<TextureHandle>>,
}

impl Icons {
    pub fn new(ctx: Context) -> Self {
        let (queue, jobs) = mpsc::sync_channel::<PathBuf>(24);
        let (tx, ready) = mpsc::channel();
        std::thread::spawn(move || {
            // This thread owns its apartment and every native icon and bitmap.
            let initialized =
                unsafe { CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32) } >= 0;
            for path in jobs {
                let image = extract(&path);
                if tx.send((path, image)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
            if initialized {
                unsafe {
                    CoUninitialize();
                }
            }
        });
        Self {
            queue,
            ready,
            cache: HashMap::new(),
        }
    }

    pub fn update(&mut self, ctx: &Context) {
        for (path, image) in self.ready.try_iter() {
            if let Some(slot) = self.cache.get_mut(&path) {
                *slot = image.map(|img| ctx.load_texture("shell", img, TextureOptions::LINEAR));
            }
        }
    }

    pub fn get(&mut self, path: &Path) -> Option<&TextureHandle> {
        if !self.cache.contains_key(path) && self.queue.try_send(path.to_owned()).is_ok() {
            if self.cache.len() >= 256 {
                self.cache.clear();
            }
            self.cache.insert(path.to_owned(), None);
        }
        self.cache.get(path)?.as_ref()
    }
}

fn extract(path: &Path) -> Option<ColorImage> {
    let id = if crate::windows::registered(path) {
        Some(crate::windows::Pidl::parse(path)?)
    } else {
        None
    };
    let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut info = SHFILEINFOW::default();
    // SHGFI_ICON returns an owned HICON. Release it even if rasterization fails.
    unsafe {
        if SHGetFileInfoW(
            id.as_ref().map_or(path.as_ptr(), |p| p.as_ptr().cast()),
            0,
            &mut info,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON | if id.is_some() { SHGFI_PIDL } else { 0 },
        ) == 0
            || info.hIcon.is_null()
        {
            return None;
        }
        let image = rasterize(info.hIcon);
        DestroyIcon(info.hIcon);
        image
    }
}

#[test]
#[ignore = "Set QS_TEST_APP to the display name of an installed packaged app"]
fn registered_app_search_and_icon() {
    use crate::{
        search::{Kind, Query},
        windows,
    };
    let name = std::env::var("QS_TEST_APP").expect("Set QS_TEST_APP");
    let catalog = windows::programs(&std::sync::atomic::AtomicBool::new(false));
    for filter in [None, Some(Kind::App)] {
        let hits = catalog
            .index
            .search(&Query::parse(&name.to_lowercase(), filter));
        let first = hits.get(0).expect("missing packaged app");
        assert_eq!(first.title, name);
        assert!(windows::registered(&first.path));
        assert_eq!(
            catalog.index.recent_app(&first.path).as_deref(),
            Some(first.as_ref())
        );
        assert!(unsafe { CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32) } >= 0);
        let icon = extract(&first.path);
        unsafe { CoUninitialize() };
        assert!(icon.is_some_and(|img| img.pixels.iter().any(|p| p.a() != 0)));
    }
}

fn rasterize(icon: HICON) -> Option<ColorImage> {
    let format = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIZE,
            biHeight: -SIZE,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    // A top-down, 32-bit DIB has exactly SIZE * SIZE * 4 bytes, with no row padding.
    // Flush GDI before reading it. Restore the DC before freeing the selected bitmap.
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &format, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, bitmap);
        let draw = |background: u8| {
            let len = (SIZE * SIZE * 4) as usize;
            std::ptr::write_bytes(bits.cast::<u8>(), background, len);
            if DrawIconEx(dc, 0, 0, icon, SIZE, SIZE, 0, null_mut(), DI_NORMAL) == 0 {
                return None;
            }
            GdiFlush();
            Some(std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec())
        };
        let pixels = if old.is_null() || bits.is_null() {
            None
        } else {
            draw(0).zip(draw(255))
        };
        if !old.is_null() {
            SelectObject(dc, old);
        }
        DeleteObject(bitmap);
        DeleteDC(dc);
        let (mut black, white) = pixels?;
        // Difference between white and black backgrounds recovers transparency
        // for both mask-based legacy icons and alpha-blended icons.
        for (b, w) in black
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(white.as_chunks::<4>().0)
        {
            b[3] = 255 - w[0].saturating_sub(b[0]);
            b.swap(0, 2);
        }
        Some(ColorImage::from_rgba_premultiplied(
            [SIZE as usize; 2],
            &black,
        ))
    }
}
