//! Working out where on the screen the phone is pointing.
//!
//! The phone sends its camera frame and the reticle position in that frame. A
//! homography from frame to screen maps the reticle to a global screen coordinate.
//! Two ways to get the homography:
//! - screen: XFeat features of the camera frame are matched against a screenshot of
//!   each monitor (nothing shown on screen; needs screen capture and some texture);
//! - markers: the desktop flashes QR markers in the monitor corners and they are found
//!   in a fresh frame (works on any screen content, costs a visible flash). Used when
//!   capture is unavailable or matching fails.

pub mod homography;
pub mod markers;
pub mod screen;

use image::GrayImage;
use serde::Serialize;

pub use homography::{Homography, Pt};
pub use markers::{Marker, Monitor};

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Location {
    /// Global physical pixel coordinates.
    pub x: i32,
    pub y: i32,
    /// Index of the monitor the point falls on.
    pub monitor: usize,
    /// That monitor's scale factor (macOS input events use logical points).
    pub scale: f64,
    pub method: &'static str,
    /// Matched point pairs that agree with the homography.
    pub inliers: usize,
}

/// Maps the frame point through a homography and checks it lands on a monitor.
pub fn to_screen(
    h: &Homography,
    point: Pt,
    monitors: &[Monitor],
    method: &'static str,
    inliers: usize,
) -> Option<Location> {
    let (x, y) = h.map(point)?;
    let monitor = monitors.iter().position(|m| {
        x >= m.x as f64 && y >= m.y as f64 && x < m.x as f64 + m.width as f64 && y < m.y as f64 + m.height as f64
    })?;
    let scale = monitors[monitor].scale;
    Some(Location {
        x: x.round() as i32,
        y: y.round() as i32,
        monitor,
        scale,
        method,
        inliers,
    })
}

/// Locates `point` (pixels in `frame`) using the flashed markers. Needs at least two
/// markers in view so the fit is not extrapolated from one small square.
pub fn with_markers(frame: &GrayImage, point: Pt, markers: &[Marker], monitors: &[Monitor]) -> Option<Location> {
    let (pairs, found) = markers::detect(frame, markers, monitors);
    if found < 2 {
        tracing::info!(found, "too few markers in the camera frame");
        return None;
    }
    // Corner positions are exact up to detection noise; RANSAC drops a misread corner.
    let tolerance = monitors.iter().map(|m| m.width.max(m.height)).max().unwrap_or(1000) as f64 * 0.01;
    let (h, inliers) = Homography::fit_ransac(&pairs, tolerance, 200)?;
    if inliers < 6 {
        return None;
    }
    to_screen(&h, point, monitors, "markers", inliers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nalgebra::Matrix3;

    /// Renders what a phone would see: each frame pixel samples the screen through a
    /// frame-to-screen homography (nearest neighbour), with grey outside the screen.
    fn camera_view(screen: &GrayImage, frame_to_screen: &Homography, w: u32, h: u32) -> GrayImage {
        GrayImage::from_fn(w, h, |x, y| {
            match frame_to_screen.map((x as f64 + 0.5, y as f64 + 0.5)) {
                Some((sx, sy))
                    if sx >= 0.0 && sy >= 0.0 && sx < screen.width() as f64 && sy < screen.height() as f64 =>
                {
                    *screen.get_pixel(sx as u32, sy as u32)
                }
                _ => image::Luma([90]),
            }
        })
    }

    fn view_homography(frame: (f64, f64), screen_quad: [Pt; 4]) -> Homography {
        let corners = [(0.0, 0.0), (frame.0, 0.0), (frame.0, frame.1), (0.0, frame.1)];
        Homography::fit(&corners.into_iter().zip(screen_quad).collect::<Vec<_>>()).unwrap()
    }

    fn check(screen_quad: [Pt; 4], monitors: &[Monitor], screen_index: usize) {
        let m = monitors[screen_index];
        let mks = markers::layout(monitors);
        let mut screen = GrayImage::from_pixel(m.width, m.height, image::Luma([235]));
        let on_this: Vec<_> = mks.iter().filter(|k| k.monitor == screen_index).cloned().collect();
        markers::draw(&mut screen, &on_this, monitors, (m.x, m.y));
        // The quad is in this monitor's local pixels.
        let h = view_homography((1080.0, 1920.0), screen_quad);
        let frame = camera_view(&screen, &h, 1080, 1920);
        if std::env::var_os("USB_SAVE_FRAMES").is_some() {
            frame
                .save(format!("/tmp/frame-{screen_index}-{}.png", screen_quad[0].0))
                .unwrap();
        }
        let reticle = (540.0, 960.0);
        let expected = h.map(reticle).unwrap();
        let loc = with_markers(&frame, reticle, &mks, monitors).expect("located");
        let (ex, ey) = (expected.0 + m.x as f64, expected.1 + m.y as f64);
        let err = ((loc.x as f64 - ex).powi(2) + (loc.y as f64 - ey).powi(2)).sqrt();
        assert_eq!(loc.monitor, screen_index);
        assert!(
            err < 12.0,
            "off by {err:.1}px: got ({}, {}), want ({ex:.0}, {ey:.0})",
            loc.x,
            loc.y
        );
    }

    #[test]
    fn finds_point_head_on() {
        let mons = [Monitor {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            scale: 1.0,
        }];
        // Phone held in portrait, seeing the whole 16:9 screen in the middle of its frame.
        // Frame corners land outside the screen; the screen fills the frame's width.
        check(
            [(-100.0, -1342.0), (2020.0, -1342.0), (2020.0, 2422.0), (-100.0, 2422.0)],
            &mons,
            0,
        );
    }

    #[test]
    fn finds_point_at_an_angle_on_second_monitor() {
        let mons = [
            Monitor {
                x: 0,
                y: 0,
                width: 2560,
                height: 1440,
                scale: 1.0,
            },
            Monitor {
                x: 2560,
                y: 200,
                width: 1920,
                height: 1080,
                scale: 1.0,
            },
        ];
        // Perspective: the phone is off to the left and tilted.
        check(
            [(-80.0, -1300.0), (2000.0, -1150.0), (2050.0, 2250.0), (-120.0, 2450.0)],
            &mons,
            1,
        );
    }

    #[test]
    fn no_markers_no_location() {
        let mons = [Monitor {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            scale: 1.0,
        }];
        let blank = GrayImage::from_pixel(720, 1280, image::Luma([200]));
        assert!(with_markers(&blank, (360.0, 640.0), &markers::layout(&mons), &mons).is_none());
        let _ = Matrix3::<f64>::identity();
    }
}
