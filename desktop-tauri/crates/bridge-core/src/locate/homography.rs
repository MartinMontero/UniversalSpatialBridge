//! Planar homography: fitting from point pairs (normalized DLT, optionally inside
//! RANSAC) and mapping points.

use nalgebra::{DMatrix, Matrix3, Vector3};

pub type Pt = (f64, f64);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Homography(pub Matrix3<f64>);

impl Homography {
    pub fn map(&self, p: Pt) -> Option<Pt> {
        let v = self.0 * Vector3::new(p.0, p.1, 1.0);
        if v.z.abs() < 1e-12 {
            return None;
        }
        Some((v.x / v.z, v.y / v.z))
    }

    /// Least-squares fit (normalized DLT) from at least 4 pairs `src -> dst`.
    pub fn fit(pairs: &[(Pt, Pt)]) -> Option<Self> {
        if pairs.len() < 4 {
            return None;
        }
        let (ts, src) = normalize(pairs.iter().map(|p| p.0));
        let (td, dst) = normalize(pairs.iter().map(|p| p.1));
        let mut a = DMatrix::<f64>::zeros(2 * pairs.len(), 9);
        for (i, (s, d)) in src.iter().zip(dst.iter()).enumerate() {
            let (x, y) = *s;
            let (u, v) = *d;
            a.row_mut(2 * i)
                .copy_from_slice(&[-x, -y, -1.0, 0.0, 0.0, 0.0, u * x, u * y, u]);
            a.row_mut(2 * i + 1)
                .copy_from_slice(&[0.0, 0.0, 0.0, -x, -y, -1.0, v * x, v * y, v]);
        }
        // The solution is the right singular vector of the smallest singular value,
        // i.e. the eigenvector of AᵀA with the smallest eigenvalue.
        let ata = a.transpose() * &a;
        let eig = nalgebra::SymmetricEigen::new(ata);
        let (idx, _) = eig
            .eigenvalues
            .iter()
            .enumerate()
            .min_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))?;
        let h = eig.eigenvectors.column(idx);
        let hn = Matrix3::new(h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7], h[8]);
        let full = td.try_inverse()? * hn * ts;
        if !full.iter().all(|v| v.is_finite()) || full[(2, 2)].abs() < 1e-15 {
            return None;
        }
        Some(Self(full / full[(2, 2)]))
    }

    /// RANSAC over 4-point samples, then a refit on all inliers. Returns the model and
    /// the inlier count. Deterministic (fixed seed) so results are reproducible.
    pub fn fit_ransac(pairs: &[(Pt, Pt)], threshold: f64, iterations: usize) -> Option<(Self, usize)> {
        if pairs.len() < 4 {
            return None;
        }
        let mut rng = SplitMix(0x5eed_1234_abcd_ef01);
        let mut best: Option<(Self, usize)> = None;
        let thr2 = threshold * threshold;
        for _ in 0..iterations {
            let mut idx = [0usize; 4];
            let mut n = 0;
            while n < 4 {
                let k = (rng.next() % pairs.len() as u64) as usize;
                if !idx[..n].contains(&k) {
                    idx[n] = k;
                    n += 1;
                }
            }
            let sample: Vec<_> = idx.iter().map(|&k| pairs[k]).collect();
            let Some(h) = Self::fit(&sample) else { continue };
            let inliers = count_inliers(&h, pairs, thr2);
            if best.as_ref().is_none_or(|b| inliers > b.1) {
                best = Some((h, inliers));
            }
        }
        let (h, _) = best?;
        let inl: Vec<_> = pairs.iter().copied().filter(|p| err2(&h, p) < thr2).collect();
        let refit = Self::fit(&inl).unwrap_or(h);
        let n = count_inliers(&refit, pairs, thr2);
        Some((refit, n))
    }
}

fn err2(h: &Homography, p: &(Pt, Pt)) -> f64 {
    match h.map(p.0) {
        Some(q) => (q.0 - p.1.0).powi(2) + (q.1 - p.1.1).powi(2),
        None => f64::INFINITY,
    }
}

fn count_inliers(h: &Homography, pairs: &[(Pt, Pt)], thr2: f64) -> usize {
    pairs.iter().filter(|p| err2(h, p) < thr2).count()
}

/// Hartley normalization: centroid to origin, mean distance √2.
fn normalize(points: impl Iterator<Item = Pt> + Clone) -> (Matrix3<f64>, Vec<Pt>) {
    let pts: Vec<Pt> = points.collect();
    let n = pts.len() as f64;
    let (cx, cy) = pts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
    let (cx, cy) = (cx / n, cy / n);
    let mean_d = pts
        .iter()
        .map(|p| ((p.0 - cx).powi(2) + (p.1 - cy).powi(2)).sqrt())
        .sum::<f64>()
        / n;
    let s = if mean_d > 1e-12 {
        std::f64::consts::SQRT_2 / mean_d
    } else {
        1.0
    };
    let t = Matrix3::new(s, 0.0, -s * cx, 0.0, s, -s * cy, 0.0, 0.0, 1.0);
    let out = pts.iter().map(|p| (s * (p.0 - cx), s * (p.1 - cy))).collect();
    (t, out)
}

struct SplitMix(u64);
impl SplitMix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known() -> Homography {
        Homography(Matrix3::new(0.9, 0.12, 30.0, -0.05, 1.1, 12.0, 0.0002, -0.0001, 1.0))
    }

    #[test]
    fn recovers_known_homography() {
        let h = known();
        let pairs: Vec<_> = [(0.0, 0.0), (640.0, 0.0), (640.0, 480.0), (0.0, 480.0), (320.0, 240.0)]
            .into_iter()
            .map(|p| (p, h.map(p).unwrap()))
            .collect();
        let fit = Homography::fit(&pairs).unwrap();
        for x in [10.0, 300.0, 600.0] {
            let a = h.map((x, x / 2.0)).unwrap();
            let b = fit.map((x, x / 2.0)).unwrap();
            assert!((a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6);
        }
    }

    #[test]
    fn ransac_ignores_outliers() {
        let h = known();
        let mut pairs: Vec<_> = (0..60)
            .map(|i| {
                let p = ((i * 37 % 640) as f64, (i * 53 % 480) as f64);
                (p, h.map(p).unwrap())
            })
            .collect();
        for i in 0..25 {
            pairs.push((
                ((i * 11) as f64, (i * 7) as f64),
                ((i * 97 % 500) as f64, (i * 31 % 400) as f64),
            ));
        }
        let (fit, inliers) = Homography::fit_ransac(&pairs, 2.0, 500).unwrap();
        assert!(inliers >= 60, "inliers {inliers}");
        let a = h.map((320.0, 240.0)).unwrap();
        let b = fit.map((320.0, 240.0)).unwrap();
        assert!((a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5);
    }
}
