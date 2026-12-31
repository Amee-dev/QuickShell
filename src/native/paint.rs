//! Rasterize egui's premultiplied triangles into a reusable top-down BGRA bitmap.
//! One GDI transfer per invalidated frame, no continuous refresh.
use egui::{
    Color32, ColorImage, TextureId, TexturesDelta,
    epaint::{ClippedPrimitive, Primitive, Vertex},
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{collections::HashMap, sync::Arc};
use windows_sys::Win32::Graphics::Gdi::*;

#[derive(Default)]
pub struct Canvas {
    textures: HashMap<TextureId, Arc<ColorImage>>,
    pixels: Vec<u32>,
    blur: Option<bool>,
    transparent: bool,
}
impl Canvas {
    pub fn draw(
        &mut self,
        window: &winit::window::Window,
        scale: f32,
        meshes: Vec<ClippedPrimitive>,
        delta: TexturesDelta,
        glass: Option<crate::ui::GlassFrame>,
    ) {
        for (id, patch) in delta.set {
            let egui::ImageData::Color(image) = patch.image;
            if let Some([x, y]) = patch.pos {
                if let Some(base) = self.textures.get_mut(&id) {
                    let base = Arc::make_mut(base);
                    for (row, line) in image.pixels.chunks_exact(image.width()).enumerate() {
                        let start = (row + y) * base.width() + x;
                        base.pixels[start..start + line.len()].copy_from_slice(line);
                    }
                }
            } else {
                self.textures.insert(id, image);
            }
        }
        let size = window.inner_size();
        let (w, h) = (size.width as usize, size.height as usize);
        if w == 0 || h == 0 || w * h > 32_000_000 {
            return;
        }
        self.pixels.resize(w * h, 0);
        let Ok(handle) = window.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(win) = handle.as_raw() else {
            return;
        };
        let hwnd = win.hwnd.get() as _;
        let blur = glass.map(|f| f.blur);
        if self.blur != blur {
            self.transparent = backdrop(hwnd, self.blur, blur);
            self.blur = blur;
        }
        if let Some(frame) = glass {
            shade(&mut self.pixels, w, frame.colors, self.transparent);
        } else {
            self.pixels.fill(0xff101317);
        }
        for clipped in meshes {
            let Primitive::Mesh(mesh) = clipped.primitive else {
                continue;
            };
            let Some(image) = self.textures.get(&mesh.texture_id) else {
                continue;
            };
            let r = clipped.clip_rect;
            let clip = [
                (r.min.x * scale).round() as usize,
                (r.min.y * scale).round() as usize,
                w.min((r.max.x * scale).round() as usize),
                h.min((r.max.y * scale).round() as usize),
            ];
            for tri in mesh.indices.as_chunks::<3>().0 {
                let vertices = tri.map(|i| {
                    let mut v = mesh.vertices[i as usize];
                    v.pos *= scale;
                    v
                });
                triangle(&mut self.pixels, w, clip, image, vertices);
            }
        }
        for id in delta.free {
            self.textures.remove(&id);
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        // The buffer covers exactly w*h 32-bit pixels and the DC belongs to this window.
        unsafe {
            let dc = GetDC(hwnd);
            if !dc.is_null() {
                SetDIBitsToDevice(
                    dc,
                    0,
                    0,
                    w as u32,
                    h as u32,
                    0,
                    0,
                    0,
                    h as u32,
                    self.pixels.as_ptr().cast(),
                    &info,
                    DIB_RGB_COLORS,
                );
                ReleaseDC(hwnd, dc);
            }
        }
    }
}
// Keep the ordinary GDI window. Ask DWM for a transient acrylic backdrop
// only on transitions. Older Windows versions reject the attribute.
fn backdrop(
    hwnd: windows_sys::Win32::Foundation::HWND,
    previous: Option<bool>,
    blur: Option<bool>,
) -> bool {
    use windows_sys::Win32::{Graphics::Dwm::*, UI::Controls::MARGINS};
    let set = |attr: i32, value: i32| unsafe {
        DwmSetWindowAttribute(
            hwnd,
            attr as u32,
            (&value as *const i32).cast(),
            size_of::<i32>() as u32,
        ) >= 0
    };
    // winit retains WS_CAPTION for its custom frame. On translucent
    // surfaces DWM otherwise draws a second set of window buttons.
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let caption = |visible: bool| unsafe {
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let updated = if visible {
            style | WS_CAPTION
        } else {
            style & !WS_CAPTION
        };
        if updated != style {
            SetWindowLongW(hwnd, GWL_STYLE, updated as i32);
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    };
    if previous == Some(false) {
        let off = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE,
            ..Default::default()
        };
        unsafe {
            DwmEnableBlurBehindWindow(hwnd, &off);
        }
    }
    if blur == Some(false) {
        set(DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_NONE);
        unsafe {
            DwmExtendFrameIntoClientArea(hwnd, &MARGINS::default());
        }
        caption(false);
        // Like winit's transparent window, use an empty blur region to
        // composite the bitmap alpha directly over the desktop.
        unsafe {
            let region = CreateRectRgn(0, 0, -1, -1);
            if !region.is_null() {
                let clear = DWM_BLURBEHIND {
                    dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
                    fEnable: 1,
                    hRgnBlur: region,
                    fTransitionOnMaximized: 0,
                };
                let ok = DwmEnableBlurBehindWindow(hwnd, &clear) >= 0;
                DeleteObject(region);
                if ok {
                    set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);
                    return true;
                }
            }
        }
    }
    if blur == Some(true) {
        set(DWMWA_USE_IMMERSIVE_DARK_MODE, 1);
        if set(DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW) {
            caption(false);
            let margins = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            if unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) } >= 0 {
                set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);
                return true;
            }
        }
    }
    caption(true);
    set(DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_NONE);
    set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DEFAULT);
    unsafe {
        DwmExtendFrameIntoClientArea(hwnd, &MARGINS::default());
    }
    false
}

// Interpolate once per scanline directly into the existing bitmap.
fn shade(pixels: &mut [u32], width: usize, [top, bottom]: [Color32; 2], transparent: bool) {
    let span = (pixels.len() / width).saturating_sub(1).max(1) as f32;
    for (y, row) in pixels.chunks_exact_mut(width).enumerate() {
        let c = packed(top.lerp_to_gamma(bottom, y as f32 / span));
        if transparent {
            row.fill(c);
        } else {
            let mut opaque = 0xff161820;
            over(&mut opaque, c);
            row.fill(opaque);
        }
    }
}
fn packed(c: Color32) -> u32 {
    u32::from_le_bytes([c.b(), c.g(), c.r(), c.a()])
}
fn over(dst: &mut u32, src: u32) {
    let k = 255 - (src >> 24);
    if k == 0 {
        *dst = src;
        return;
    }
    let rb = (((*dst & 0xff00ff) * k + 0x800080) >> 8) & 0xff00ff;
    let g = (((*dst & 0xff00) * k + 0x8000) >> 8) & 0xff00;
    // DWM consumes the premultiplied alpha too. Dropping destination
    // coverage here makes glyph edges and translucent controls see-through.
    let a = ((*dst >> 24) * k + 127) / 255;
    *dst = src.wrapping_add(rb | g | (a << 24));
}

// Scan pixel centers with half-open edge intervals so adjacent triangles share no pixels.
fn triangle(
    pixels: &mut [u32],
    width: usize,
    clip: [usize; 4],
    tex: &ColorImage,
    mut v: [Vertex; 3],
) {
    v.sort_unstable_by(|a, b| a.pos.y.total_cmp(&b.pos.y));
    let [a, b, c] = v;
    let ab = b.pos - a.pos;
    let ac = c.pos - a.pos;
    let area = ab.x * ac.y - ab.y * ac.x;
    if area.abs() < 1e-6 {
        return;
    }
    let inv = area.recip();
    let solid = a.uv == egui::epaint::WHITE_UV && b.uv == a.uv && c.uv == a.uv;
    let flat = a.color == b.color && b.color == c.color;
    let color = packed(a.color);
    let bound = |n: f32| (n - 0.5).ceil() as usize;
    for y in clip[1].max(bound(a.pos.y))..clip[3].min(bound(c.pos.y)) {
        let py = y as f32 + 0.5;
        let edge = |s: Vertex, t: Vertex| {
            s.pos.x + (t.pos.x - s.pos.x) * ((py - s.pos.y) / (t.pos.y - s.pos.y))
        };
        let x0 = bound(edge(a, c));
        let x1 = bound(if py < b.pos.y { edge(a, b) } else { edge(b, c) });
        let left = clip[0].max(x0.min(x1));
        let right = clip[2].min(x0.max(x1));
        if left >= right {
            continue;
        }
        let row = &mut pixels[y * width + left..y * width + right];
        if solid && flat {
            if a.color.a() == 255 {
                row.fill(color);
            } else {
                for dst in row {
                    over(dst, color);
                }
            }
            continue;
        }
        let dy = py - a.pos.y;
        for (i, dst) in row.iter_mut().enumerate() {
            let dx = (left + i) as f32 + 0.5 - a.pos.x;
            let p = (dx * ac.y - dy * ac.x) * inv;
            let q = (dy * ab.x - dx * ab.y) * inv;
            let mut col = a.color.to_array();
            if !flat {
                for (n, ch) in col.iter_mut().enumerate() {
                    *ch = (*ch as f32 * (1. - p - q)
                        + b.color[n] as f32 * p
                        + c.color[n] as f32 * q
                        + 0.5) as u8;
                }
            }
            if !solid {
                let uv = a.uv + (b.uv - a.uv) * p + (c.uv - a.uv) * q;
                let x = ((uv.x * tex.width() as f32) as usize).min(tex.width() - 1);
                let y = ((uv.y * tex.height() as f32) as usize).min(tex.height() - 1);
                let t = tex.pixels[y * tex.width() + x];
                if t == Color32::TRANSPARENT {
                    continue;
                }
                for (n, ch) in col.iter_mut().enumerate() {
                    *ch = ((*ch as u16 * t[n] as u16 + 127) / 255) as u8;
                }
            }
            over(dst, u32::from_le_bytes([col[2], col[1], col[0], col[3]]));
        }
    }
}

#[test]
fn adjacent_triangles_blend_once_and_obey_scissor() {
    let img = ColorImage::filled([1, 1], Color32::WHITE);
    let mut dst = [0u32; 16];
    let [a, b, c, d] = [(0., 0.), (4., 0.), (4., 4.), (0., 4.)].map(|(x, y)| Vertex {
        pos: egui::pos2(x, y),
        uv: egui::epaint::WHITE_UV,
        color: Color32::from_white_alpha(128),
    });
    for v in [[a, b, c], [a, c, d]] {
        triangle(&mut dst, 4, [1, 0, 4, 4], &img, v);
    }
    for row in dst.chunks(4) {
        assert_eq!(row, &[0, 0x80808080, 0x80808080, 0x80808080]);
    }
}

#[test]
fn glass_preserves_coverage_and_has_an_opaque_fallback() {
    let colors = [
        Color32::from_black_alpha(124),
        Color32::from_black_alpha(179),
    ];
    let mut buf = [0; 6];
    shade(&mut buf, 2, colors, true);
    assert_eq!(buf[0] >> 24, 124);
    assert_eq!(buf[5] >> 24, 179);
    over(&mut buf[0], 0x80808080);
    assert_eq!(buf[0], 0xbe808080);
    shade(&mut buf, 2, colors, false);
    assert!(buf.iter().all(|pixel| pixel >> 24 == 255));
    over(&mut buf[0], 0x66666666);
    assert_eq!(buf[0] >> 24, 255);
}
