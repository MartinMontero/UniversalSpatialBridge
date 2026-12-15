//! Screenshots of each monitor, for locating the phone's view by image matching.
//! Linux: X11 (`GetImage` on the root window; under Wayland only XWayland windows show,
//! so matching may fail and the markers take over). Windows: GDI `BitBlt` from the
//! screen. macOS: not yet (it needs ScreenCaptureKit and the Screen Recording
//! permission), so the markers are used there.

use image::GrayImage;

use crate::locate::Monitor;
use crate::locate::screen::{ScreenCapture, Screenshot};

/// The platform's screen capture.
#[derive(Default)]
pub struct SystemCapture;

#[inline]
fn luma(r: u8, g: u8, b: u8) -> u8 {
    ((r as u32 * 77 + g as u32 * 150 + b as u32 * 29) >> 8) as u8
}

#[cfg(target_os = "linux")]
impl ScreenCapture for SystemCapture {
    fn capture(&self, monitors: &[Monitor]) -> Vec<Screenshot> {
        use x11rb::connection::Connection;
        use x11rb::protocol::xproto::{ConnectionExt, ImageFormat};
        let Ok((conn, screen_num)) = x11rb::connect(None) else {
            tracing::info!("no X11 display; screen matching unavailable");
            return Vec::new();
        };
        let screen = &conn.setup().roots[screen_num];
        let root = screen.root;
        let mut out = Vec::new();
        for (i, m) in monitors.iter().enumerate() {
            let (Ok(x), Ok(y), Ok(w), Ok(h)) = (
                i16::try_from(m.x),
                i16::try_from(m.y),
                u16::try_from(m.width),
                u16::try_from(m.height),
            ) else {
                continue;
            };
            let reply = conn
                .get_image(ImageFormat::Z_PIXMAP, root, x, y, w, h, !0)
                .ok()
                .and_then(|c| c.reply().ok());
            let Some(reply) = reply else {
                tracing::warn!(monitor = i, "X11 GetImage failed");
                continue;
            };
            // 24/32-bit TrueColor: 4 bytes per pixel, B G R X on little-endian servers.
            let n = w as usize * h as usize;
            if reply.depth < 24 || reply.data.len() < n * 4 {
                tracing::warn!(monitor = i, depth = reply.depth, "unsupported X11 pixel format");
                continue;
            }
            let gray: Vec<u8> = reply
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .take(n)
                .map(|p| luma(p[2], p[1], p[0]))
                .collect();
            if let Some(image) = GrayImage::from_raw(w as u32, h as u32, gray) {
                out.push(Screenshot { monitor: i, image });
            }
        }
        out
    }
}

#[cfg(windows)]
impl ScreenCapture for SystemCapture {
    fn capture(&self, monitors: &[Monitor]) -> Vec<Screenshot> {
        use windows_sys::Win32::Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleBitmap, CreateCompatibleDC,
            DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject,
        };
        let mut out = Vec::new();
        // The app is per-monitor DPI aware, so screen coordinates are physical pixels,
        // the same frame as `Monitor`.
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            if screen.is_null() {
                tracing::warn!("GetDC failed; screen matching unavailable");
                return out;
            }
            for (i, m) in monitors.iter().enumerate() {
                let (w, h) = (m.width as i32, m.height as i32);
                let mem = CreateCompatibleDC(screen);
                let bmp = CreateCompatibleBitmap(screen, w, h);
                let old = SelectObject(mem, bmp);
                let ok = BitBlt(mem, 0, 0, w, h, screen, m.x, m.y, SRCCOPY | CAPTUREBLT) != 0;
                SelectObject(mem, old);
                let mut info: BITMAPINFO = std::mem::zeroed();
                info.bmiHeader = BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // top-down rows
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..std::mem::zeroed()
                };
                let mut bgra = vec![0u8; m.width as usize * m.height as usize * 4];
                let rows = if ok {
                    GetDIBits(
                        mem,
                        bmp,
                        0,
                        h as u32,
                        bgra.as_mut_ptr().cast(),
                        &mut info,
                        DIB_RGB_COLORS,
                    )
                } else {
                    0
                };
                DeleteObject(bmp);
                DeleteDC(mem);
                if rows != h {
                    tracing::warn!(monitor = i, "screen capture failed");
                    continue;
                }
                let gray: Vec<u8> = bgra.as_chunks::<4>().0.iter().map(|p| luma(p[2], p[1], p[0])).collect();
                if let Some(image) = GrayImage::from_raw(m.width, m.height, gray) {
                    out.push(Screenshot { monitor: i, image });
                }
            }
            ReleaseDC(std::ptr::null_mut(), screen);
        }
        out
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
impl ScreenCapture for SystemCapture {
    fn capture(&self, _monitors: &[Monitor]) -> Vec<Screenshot> {
        Vec::new()
    }
}
