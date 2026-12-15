//! Locating the phone's view by matching it against screenshots with XFeat
//! (approved in compliance/model-registry.toml). No markers, no flash.

use std::sync::OnceLock;
use std::time::Instant;

use image::GrayImage;
use image::imageops::FilterType;
use xfeat::{Features, XFeat, match_mnn};

use super::{Homography, Location, Monitor, Pt, to_screen};

/// Images are matched at most this many pixels on their long side.
const MAX_SIDE: u32 = 1280;
const TOP_K: usize = 2048;
/// Fewer matches than this that agree on one homography is not trusted.
const MIN_INLIERS: usize = 25;

/// A screenshot of one monitor at its physical pixel size.
pub struct Screenshot {
    /// Index into the monitor list it was taken for.
    pub monitor: usize,
    pub image: GrayImage,
}

/// Grabs screenshots. Implemented per platform in `crate::capture`; tests inject their own.
pub trait ScreenCapture: Send + Sync + 'static {
    fn capture(&self, monitors: &[Monitor]) -> Vec<Screenshot>;
}

/// XFeat features of one monitor's screenshot.
pub struct ScreenFeatures {
    pub monitor: usize,
    /// Screenshot pixels per matched-image pixel (>= 1 when downscaled).
    pub upscale: f64,
    pub features: Features,
}

/// Features of every monitor, taken at one moment.
pub struct ScreenSet {
    pub taken: Instant,
    pub monitors: Vec<Monitor>,
    pub screens: Vec<ScreenFeatures>,
}

/// The network, loaded once from the weights compiled into the app.
pub fn net() -> Option<&'static XFeat> {
    static NET: OnceLock<Option<XFeat>> = OnceLock::new();
    NET.get_or_init(|| match xfeat::bundled() {
        Ok(n) => Some(n),
        Err(e) => {
            tracing::error!("XFeat weights failed to load: {e}");
            None
        }
    })
    .as_ref()
}

fn features(net: &XFeat, img: &GrayImage) -> (Features, f64) {
    let long = img.width().max(img.height());
    let (small, upscale) = if long > MAX_SIDE {
        let s = MAX_SIDE as f64 / long as f64;
        let (w, h) = (
            (img.width() as f64 * s).round() as u32,
            (img.height() as f64 * s).round() as u32,
        );
        (image::imageops::resize(img, w, h, FilterType::Triangle), 1.0 / s)
    } else {
        (img.clone(), 1.0)
    };
    let f = net.detect_and_compute(small.as_raw(), small.width() as usize, small.height() as usize, TOP_K);
    (f, upscale)
}

/// Screenshots every monitor and extracts their features.
pub fn prepare(capture: &dyn ScreenCapture, monitors: &[Monitor]) -> Option<ScreenSet> {
    let net = net()?;
    let started = Instant::now();
    let shots = capture.capture(monitors);
    let screens: Vec<ScreenFeatures> = shots
        .iter()
        .map(|s| {
            let (features, upscale) = features(net, &s.image);
            ScreenFeatures {
                monitor: s.monitor,
                upscale,
                features,
            }
        })
        .collect();
    tracing::info!(
        monitors = screens.len(),
        keypoints = screens.iter().map(|s| s.features.len()).sum::<usize>(),
        ms = started.elapsed().as_millis() as u64,
        "screen features ready"
    );
    if screens.is_empty() {
        return None;
    }
    Some(ScreenSet {
        taken: Instant::now(),
        monitors: monitors.to_vec(),
        screens,
    })
}

/// Refits on the matches that agree within `tolerance`, which sharpens the estimate
/// after RANSAC's looser first pass. Returns the homography and that count.
fn refine(h: Homography, pairs: &[(Pt, Pt)], tolerance: f64) -> (Homography, usize) {
    let close = |h: &Homography| -> Vec<(Pt, Pt)> {
        pairs
            .iter()
            .copied()
            .filter(|(a, b)| {
                h.map(*a)
                    .is_some_and(|m| (m.0 - b.0).powi(2) + (m.1 - b.1).powi(2) < tolerance * tolerance)
            })
            .collect()
    };
    let inl = close(&h);
    match Homography::fit(&inl) {
        Some(better) if inl.len() >= 4 => {
            let n = close(&better).len();
            (better, n)
        }
        _ => (h, inl.len()),
    }
}

/// Finds where `point` in the camera frame lands on screen by matching the frame with
/// each monitor's screenshot and fitting a homography to the matches.
pub fn with_screens(frame: &GrayImage, point: Pt, set: &ScreenSet) -> Option<Location> {
    let net = net()?;
    let (frame_f, frame_up) = features(net, frame);
    if frame_f.len() < MIN_INLIERS {
        tracing::info!(keypoints = frame_f.len(), "too few features in the camera frame");
        return None;
    }
    let mut best: Option<(Homography, usize)> = None;
    for s in &set.screens {
        let m = &set.monitors[s.monitor];
        let matches = match_mnn(&frame_f, &s.features, 0.0);
        let pairs: Vec<(Pt, Pt)> = matches
            .iter()
            .map(|&(i, j)| {
                let a = frame_f.keypoints[i];
                let b = s.features.keypoints[j];
                (
                    (a[0] as f64 * frame_up, a[1] as f64 * frame_up),
                    (
                        m.x as f64 + b[0] as f64 * s.upscale,
                        m.y as f64 + b[1] as f64 * s.upscale,
                    ),
                )
            })
            .collect();
        // RANSAC decides whether this monitor matches at all, with a tolerance wide
        // enough for a hand-held, slightly blurred photo. The refit then uses only
        // the closest matches, which sharpens where the point lands.
        let side = m.width.max(m.height) as f64;
        if let Some((h, inliers)) = Homography::fit_ransac(&pairs, side * 0.012, 2000) {
            let (refined, close) = refine(h, &pairs, side * 0.004);
            let h = if close >= 8 { refined } else { h };
            tracing::info!(
                monitor = s.monitor,
                matches = pairs.len(),
                inliers,
                close,
                "screen match"
            );
            if inliers >= MIN_INLIERS && best.as_ref().is_none_or(|b| inliers > b.1) {
                best = Some((h, inliers));
            }
        }
    }
    let (h, inliers) = best?;
    to_screen(&h, point, &set.monitors, "screen", inliers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Luma;

    /// A made-up desktop: a gradient wallpaper, a few windows with title bars and rows
    /// of "text" (short dark blocks), deterministic.
    pub(crate) fn fake_desktop(w: u32, h: u32, seed: u32) -> GrayImage {
        let mut img = GrayImage::from_fn(w, h, |x, y| Luma([(60 + (x * 80 / w) + (y * 60 / h)) as u8]));
        let mut r = seed.wrapping_mul(2_654_435_761).max(1);
        let mut next = |n: u32| {
            r ^= r << 13;
            r ^= r >> 17;
            r ^= r << 5;
            r % n.max(1)
        };
        for _ in 0..7 {
            let (ww, wh) = (w / 5 + next(w / 3), h / 5 + next(h / 3));
            let (wx, wy) = (next(w - ww), next(h - wh));
            for y in wy..wy + wh {
                for x in wx..wx + ww {
                    let title = y < wy + 28;
                    img.put_pixel(x, y, Luma([if title { 40 } else { 245 }]));
                }
            }
            // Text lines.
            let mut ty = wy + 40;
            while ty + 12 < wy + wh {
                let mut tx = wx + 12;
                while tx + 10 < wx + ww - 12 {
                    let word = 8 + next(40);
                    for y in ty..ty + 10 {
                        for x in tx..(tx + word).min(wx + ww - 12) {
                            if next(5) > 0 {
                                img.put_pixel(x, y, Luma([20 + next(60) as u8]));
                            }
                        }
                    }
                    tx += word + 8;
                }
                ty += 22;
            }
        }
        img
    }

    struct FakeCapture(Vec<GrayImage>);
    impl ScreenCapture for FakeCapture {
        fn capture(&self, monitors: &[Monitor]) -> Vec<Screenshot> {
            self.0
                .iter()
                .take(monitors.len())
                .cloned()
                .enumerate()
                .map(|(monitor, image)| Screenshot { monitor, image })
                .collect()
        }
    }

    fn camera_view(screen: &GrayImage, frame_to_screen: &Homography, w: u32, h: u32) -> GrayImage {
        GrayImage::from_fn(w, h, |x, y| {
            match frame_to_screen.map((x as f64 + 0.5, y as f64 + 0.5)) {
                Some((sx, sy))
                    if sx >= 0.0 && sy >= 0.0 && sx < screen.width() as f64 && sy < screen.height() as f64 =>
                {
                    *screen.get_pixel(sx as u32, sy as u32)
                }
                _ => Luma([90]),
            }
        })
    }

    #[test]
    fn finds_point_by_matching_a_tilted_view_of_the_second_monitor() {
        let mons = [
            Monitor {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
                scale: 1.0,
            },
            Monitor {
                x: 1920,
                y: 100,
                width: 1920,
                height: 1080,
                scale: 1.0,
            },
        ];
        let screens = vec![fake_desktop(1920, 1080, 1), fake_desktop(1920, 1080, 2)];
        let set = prepare(&FakeCapture(screens.clone()), &mons).expect("features");
        // Portrait phone frame (720 x 1280) seeing part of monitor 1, off-axis.
        let corners = [(0.0, 0.0), (720.0, 0.0), (720.0, 1280.0), (0.0, 1280.0)];
        let quad = [(300.0, -300.0), (1500.0, -200.0), (1550.0, 1300.0), (250.0, 1400.0)];
        let h = Homography::fit(&corners.into_iter().zip(quad).collect::<Vec<_>>()).unwrap();
        let frame = camera_view(&screens[1], &h, 720, 1280);
        let reticle = (360.0, 640.0);
        let (ex, ey) = h.map(reticle).unwrap();
        let (ex, ey) = (ex + 1920.0, ey + 100.0);
        let started = Instant::now();
        let loc = with_screens(&frame, reticle, &set).expect("located");
        eprintln!("located in {:?} with {} inliers", started.elapsed(), loc.inliers);
        assert_eq!(loc.monitor, 1);
        assert_eq!(loc.method, "screen");
        let err = ((loc.x as f64 - ex).powi(2) + (loc.y as f64 - ey).powi(2)).sqrt();
        assert!(
            err < 15.0,
            "off by {err:.1}px: got ({}, {}), want ({ex:.0}, {ey:.0})",
            loc.x,
            loc.y
        );
    }

    #[test]
    fn unrelated_view_is_not_located() {
        let mons = [Monitor {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            scale: 1.0,
        }];
        let set = prepare(&FakeCapture(vec![fake_desktop(1920, 1080, 3)]), &mons).expect("features");
        let other = fake_desktop(720, 1280, 99);
        assert!(with_screens(&other, (360.0, 640.0), &set).is_none());
    }
}
