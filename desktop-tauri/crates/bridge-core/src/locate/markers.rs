//! Fiducial markers: four small QR codes flashed in the corners of each monitor.
//! The phone's camera frame is matched to them, which works on blank or dark screens
//! where image matching has nothing to hold on to. (The plan names AprilTags for this
//! fallback; QR codes do the same job and decode with a pure-Rust library, `rqrr`.)

use image::GrayImage;
use serde::Serialize;

use super::homography::Pt;

/// A monitor in global physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Monitor {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Physical pixels per logical point (2.0 on a Retina display).
    pub scale: f64,
}

/// One marker as the overlay must draw it.
#[derive(Debug, Clone, Serialize)]
pub struct Marker {
    /// Text encoded in the QR code; identifies the marker.
    pub content: String,
    /// Index into the monitor list.
    pub monitor: usize,
    /// QR symbol (no quiet zone) in monitor-relative physical pixels: x, y, side.
    pub x: f64,
    pub y: f64,
    pub size: f64,
    /// Modules per side of the QR symbol.
    pub modules: usize,
    /// SVG of the symbol without quiet zone; the overlay pads it with white.
    pub svg: String,
}

impl Marker {
    /// Symbol corners in global physical pixels: top-left, top-right, bottom-right,
    /// bottom-left (the order `rqrr` reports bounds in).
    pub fn global_quad(&self, monitors: &[Monitor]) -> [Pt; 4] {
        let m = monitors[self.monitor];
        let (x0, y0) = (m.x as f64 + self.x, m.y as f64 + self.y);
        // rqrr reports bounds one module past the last module on the right and bottom.
        let s = self.size * (self.modules as f64 + 1.0) / self.modules as f64;
        [(x0, y0), (x0 + s, y0), (x0 + s, y0 + s), (x0, y0 + s)]
    }
}

pub const PREFIX: &str = "USB";

/// Lays out four markers per monitor, inset from the corners. Side is 20% of the
/// monitor's shorter edge, with a white margin of 10% of the side around it.
pub fn layout(monitors: &[Monitor]) -> Vec<Marker> {
    let mut out = Vec::new();
    for (mi, m) in monitors.iter().enumerate() {
        let size = (m.width.min(m.height) as f64 * 0.2).round();
        let inset = (size * 0.25).round();
        let corners = [
            (inset, inset),
            (m.width as f64 - inset - size, inset),
            (m.width as f64 - inset - size, m.height as f64 - inset - size),
            (inset, m.height as f64 - inset - size),
        ];
        for (ci, (x, y)) in corners.into_iter().enumerate() {
            let content = format!("{PREFIX}{}", mi * 4 + ci);
            let modules = symbol(&content).width();
            out.push(Marker {
                svg: symbol_svg(&content),
                content,
                monitor: mi,
                x,
                y,
                size,
                modules,
            });
        }
    }
    out
}

fn symbol(content: &str) -> qrcode::QrCode {
    qrcode::QrCode::with_error_correction_level(content.as_bytes(), qrcode::EcLevel::M).expect("short content fits")
}

fn symbol_svg(content: &str) -> String {
    symbol(content)
        .render::<qrcode::render::svg::Color>()
        .quiet_zone(false)
        .min_dimensions(64, 64)
        .build()
}

/// Draws the markers into a grayscale screenshot-like image (white margins included),
/// as the overlay would show them. Used by tests and the headless simulator.
pub fn draw(img: &mut GrayImage, markers: &[Marker], monitors: &[Monitor], origin: (i32, i32)) {
    for mk in markers {
        let code = symbol(&mk.content);
        let n = code.width();
        let colors = code.to_colors();
        let m = monitors[mk.monitor];
        let (gx, gy) = (m.x as f64 + mk.x - origin.0 as f64, m.y as f64 + mk.y - origin.1 as f64);
        let pad = mk.size * 0.1;
        for py in (gy - pad) as i64..(gy + mk.size + pad) as i64 {
            for px in (gx - pad) as i64..(gx + mk.size + pad) as i64 {
                if px < 0 || py < 0 || px >= img.width() as i64 || py >= img.height() as i64 {
                    continue;
                }
                let (fx, fy) = ((px as f64 + 0.5 - gx) / mk.size, (py as f64 + 0.5 - gy) / mk.size);
                let dark = (0.0..1.0).contains(&fx)
                    && (0.0..1.0).contains(&fy)
                    && colors[(fy * n as f64) as usize * n + (fx * n as f64) as usize] == qrcode::Color::Dark;
                img.put_pixel(px as u32, py as u32, image::Luma([if dark { 0 } else { 255 }]));
            }
        }
    }
}

/// Finds markers in a camera frame and returns (frame point, global screen point)
/// pairs, four per marker found, plus how many markers were found.
pub fn detect(frame: &GrayImage, markers: &[Marker], monitors: &[Monitor]) -> (Vec<(Pt, Pt)>, usize) {
    let mut prepared = rqrr::PreparedImage::prepare(frame.clone());
    let mut pairs = Vec::new();
    let mut found = 0;
    for grid in prepared.detect_grids() {
        let Ok((_, content)) = grid.decode() else { continue };
        let Some(mk) = markers.iter().find(|m| m.content == content) else {
            continue;
        };
        let quad = mk.global_quad(monitors);
        for (b, q) in grid.bounds.iter().zip(quad) {
            pairs.push(((b.x as f64, b.y as f64), q));
        }
        found += 1;
    }
    (pairs, found)
}
