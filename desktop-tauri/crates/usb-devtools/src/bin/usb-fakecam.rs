//! Stand-in for the phone camera in tests: renders what a phone would see when
//! pointed at a screenshot, with perspective, and prints where on the screen the
//! frame's centre (the reticle) lands.
//!
//!   usb-fakecam SCREENSHOT.png OUT.jpg [ORIGIN_X ORIGIN_Y]
//!
//! The view is fixed: a 1080x1920 portrait frame looking at the screenshot from the
//! lower left, so the screen appears as a tilted quadrilateral. ORIGIN is the
//! screenshot's top-left in global screen coordinates (default 0 0).
//! Prints `X Y`, the expected global screen point.

use bridge_core::locate::Homography;
use image::{GrayImage, Luma};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("usage: usb-fakecam SCREENSHOT.png OUT.jpg [ORIGIN_X ORIGIN_Y]");
        std::process::exit(2);
    }
    let screen = image::open(&args[0])?.to_luma8();
    let origin: (f64, f64) = if args.len() >= 4 {
        (args[2].parse()?, args[3].parse()?)
    } else {
        (0.0, 0.0)
    };
    let (sw, sh) = (screen.width() as f64, screen.height() as f64);
    let (fw, fh) = (1080.0, 1920.0);
    // Where the frame's corners fall on the screen (screen pixels): the screen fills
    // most of the frame's width, seen at an angle.
    let quad = [
        (-0.06 * sw, 0.5 * sh - 1.02 * sw * fh / fw / 2.0),
        (1.04 * sw, 0.5 * sh - 0.92 * sw * fh / fw / 2.0),
        (1.08 * sw, 0.5 * sh + 0.95 * sw * fh / fw / 2.0),
        (-0.10 * sw, 0.5 * sh + 1.08 * sw * fh / fw / 2.0),
    ];
    let corners = [(0.0, 0.0), (fw, 0.0), (fw, fh), (0.0, fh)];
    let h = Homography::fit(&corners.into_iter().zip(quad).collect::<Vec<_>>()).ok_or("bad view")?;
    let frame = GrayImage::from_fn(fw as u32, fh as u32, |x, y| {
        match h.map((x as f64 + 0.5, y as f64 + 0.5)) {
            Some((sx, sy)) if sx >= 0.0 && sy >= 0.0 && sx < sw && sy < sh => *screen.get_pixel(sx as u32, sy as u32),
            _ => Luma([70]),
        }
    });
    image::DynamicImage::ImageLuma8(frame).to_rgb8().save(&args[1])?;
    let (ex, ey) = h.map((fw / 2.0, fh / 2.0)).ok_or("bad view")?;
    println!("{} {}", (ex + origin.0).round(), (ey + origin.1).round());
    Ok(())
}
