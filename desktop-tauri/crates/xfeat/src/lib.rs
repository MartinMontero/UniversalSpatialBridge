//! XFeat (Potje et al., CVPR 2024; github.com/verlab/accelerated_features, Apache-2.0)
//! sparse keypoints and descriptors, in plain Rust on the CPU, plus mutual-nearest-
//! neighbour matching. Used to find where a phone camera frame shows the computer
//! screen. Loads the original `xfeat.pt` weights; see `compliance/model-registry.toml`.

pub mod nn;
pub mod pt;

use nn::{Map, avg_pool, batchnorm_relu, conv2d, instance_norm, resize_bilinear, unfold};

pub use pt::PtError;

/// Upstream weight file: verlab/accelerated_features@e92685f weights/xfeat.pt.
pub const WEIGHTS_URL: &str = "https://raw.githubusercontent.com/verlab/accelerated_features/e92685f57f8318b18725c5c8c0bd28c7fe188d9a/weights/xfeat.pt";
pub const WEIGHTS_SHA256: &str = "0f5187fd7bedd26c7fe6acc9685444493a165a35ecc087b33c2db3627f3ea10b";

/// The weights, compiled in (unmodified upstream file; see weights/README.md).
pub static BUNDLED_WEIGHTS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/xfeat.pt"));

/// The network with the bundled weights.
pub fn bundled() -> Result<XFeat, LoadError> {
    XFeat::from_pt(BUNDLED_WEIGHTS)
}

/// Sparse features of one image, in that image's pixel coordinates.
#[derive(Clone, Debug, Default)]
pub struct Features {
    pub keypoints: Vec<[f32; 2]>,
    pub scores: Vec<f32>,
    /// 64 floats per keypoint, L2-normalised.
    pub descriptors: Vec<f32>,
}

impl Features {
    pub fn len(&self) -> usize {
        self.keypoints.len()
    }
    pub fn is_empty(&self) -> bool {
        self.keypoints.is_empty()
    }
    pub fn descriptor(&self, i: usize) -> &[f32] {
        &self.descriptors[i * 64..(i + 1) * 64]
    }
}

struct Basic {
    w: Vec<f32>,
    mean: Vec<f32>,
    var: Vec<f32>,
    out: usize,
    k: usize,
    stride: usize,
    pad: usize,
}

impl Basic {
    fn run(&self, x: &Map) -> Map {
        batchnorm_relu(
            conv2d(x, &self.w, None, self.out, self.k, self.stride, self.pad),
            &self.mean,
            &self.var,
        )
    }
}

struct Conv {
    w: Vec<f32>,
    b: Vec<f32>,
    out: usize,
}

impl Conv {
    fn run(&self, x: &Map) -> Map {
        conv2d(x, &self.w, Some(&self.b), self.out, 1, 1, 0)
    }
}

/// The XFeat backbone and heads (no fine matcher: sparse matching does not use it).
pub struct XFeat {
    skip1: Conv,
    block1: Vec<Basic>,
    block2: Vec<Basic>,
    block3: Vec<Basic>,
    block4: Vec<Basic>,
    block5: Vec<Basic>,
    fusion: Vec<Basic>,
    fusion_out: Conv,
    heatmap: Vec<Basic>,
    heatmap_out: Conv,
    keypoint: Vec<Basic>,
    keypoint_out: Conv,
}

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error(transparent)]
    Pt(#[from] PtError),
    #[error("weights: missing or misshapen tensor {0}")]
    Tensor(String),
}

impl XFeat {
    /// Builds the network from the bytes of `xfeat.pt`.
    pub fn from_pt(bytes: &[u8]) -> Result<Self, LoadError> {
        let mut sd = pt::load_state_dict(bytes)?;
        let mut take = |name: &str, len: usize| -> Result<Vec<f32>, LoadError> {
            match sd.remove(name) {
                Some(t) if t.data.len() == len => Ok(t.data),
                _ => Err(LoadError::Tensor(name.to_string())),
            }
        };
        let mut basic = |p: &str, i: usize, o: usize, k: usize, stride: usize| -> Result<Basic, LoadError> {
            Ok(Basic {
                w: take(&format!("{p}.layer.0.weight"), o * i * k * k)?,
                mean: take(&format!("{p}.layer.1.running_mean"), o)?,
                var: take(&format!("{p}.layer.1.running_var"), o)?,
                out: o,
                k,
                stride,
                pad: if k == 3 { 1 } else { 0 },
            })
        };
        let block1 = vec![
            basic("block1.0", 1, 4, 3, 1)?,
            basic("block1.1", 4, 8, 3, 2)?,
            basic("block1.2", 8, 8, 3, 1)?,
            basic("block1.3", 8, 24, 3, 2)?,
        ];
        let block2 = vec![basic("block2.0", 24, 24, 3, 1)?, basic("block2.1", 24, 24, 3, 1)?];
        let block3 = vec![
            basic("block3.0", 24, 64, 3, 2)?,
            basic("block3.1", 64, 64, 3, 1)?,
            basic("block3.2", 64, 64, 1, 1)?,
        ];
        let block4 = vec![
            basic("block4.0", 64, 64, 3, 2)?,
            basic("block4.1", 64, 64, 3, 1)?,
            basic("block4.2", 64, 64, 3, 1)?,
        ];
        let block5 = vec![
            basic("block5.0", 64, 128, 3, 2)?,
            basic("block5.1", 128, 128, 3, 1)?,
            basic("block5.2", 128, 128, 3, 1)?,
            basic("block5.3", 128, 64, 1, 1)?,
        ];
        let fusion = vec![
            basic("block_fusion.0", 64, 64, 3, 1)?,
            basic("block_fusion.1", 64, 64, 3, 1)?,
        ];
        let heatmap = vec![
            basic("heatmap_head.0", 64, 64, 1, 1)?,
            basic("heatmap_head.1", 64, 64, 1, 1)?,
        ];
        let keypoint = vec![
            basic("keypoint_head.0", 64, 64, 1, 1)?,
            basic("keypoint_head.1", 64, 64, 1, 1)?,
            basic("keypoint_head.2", 64, 64, 1, 1)?,
        ];
        let mut conv = |p: &str, i: usize, o: usize| -> Result<Conv, LoadError> {
            Ok(Conv {
                w: take(&format!("{p}.weight"), o * i)?,
                b: take(&format!("{p}.bias"), o)?,
                out: o,
            })
        };
        Ok(XFeat {
            skip1: conv("skip1.1", 1, 24)?,
            fusion_out: conv("block_fusion.2", 64, 64)?,
            heatmap_out: conv("heatmap_head.2", 64, 1)?,
            keypoint_out: conv("keypoint_head.3", 64, 65)?,
            block1,
            block2,
            block3,
            block4,
            block5,
            fusion,
            heatmap,
            keypoint,
        })
    }

    /// Network forward pass on a (1, H, W) grayscale map with H and W multiples of 32.
    /// Returns (feats 64 x H/8 x W/8, keypoint logits 65 x H/8 x W/8, heatmap 1 x H/8 x W/8).
    pub fn forward(&self, gray: Map) -> (Map, Map, Map) {
        let seq = |layers: &[Basic], x: Map| layers.iter().fold(x, |acc, l| l.run(&acc));
        let x = instance_norm(gray);
        let x1 = seq(&self.block1, x.clone());
        let skip = self.skip1.run(&avg_pool(&x, 4));
        let x2 = seq(&self.block2, x1.plus(&skip));
        let x3 = seq(&self.block3, x2);
        let x4 = seq(&self.block4, x3.clone());
        let x5 = seq(&self.block5, x4.clone());
        let x4u = resize_bilinear(&x4, x3.h, x3.w);
        let x5u = resize_bilinear(&x5, x3.h, x3.w);
        let fused = x3.plus(&x4u).plus(&x5u);
        let feats = self.fusion_out.run(&seq(&self.fusion, fused));
        let mut heat = self.heatmap_out.run(&seq(&self.heatmap, feats.clone()));
        for v in &mut heat.data {
            *v = 1.0 / (1.0 + (-*v).exp());
        }
        let kpts = self.keypoint_out.run(&seq(&self.keypoint, unfold(&x, 8)));
        (feats, kpts, heat)
    }

    /// Keypoints and descriptors of an 8-bit grayscale image (width x height, row-major),
    /// keeping the `top_k` best. Mirrors `XFeat.detectAndCompute` (threshold 0.05).
    pub fn detect_and_compute(&self, gray: &[u8], width: usize, height: usize, top_k: usize) -> Features {
        let (h32, w32) = ((height / 32) * 32, (width / 32) * 32);
        if h32 == 0 || w32 == 0 {
            return Features::default();
        }
        let src = Map {
            c: 1,
            h: height,
            w: width,
            data: gray.iter().map(|&v| v as f32).collect(),
        };
        let x = if (h32, w32) == (height, width) {
            src
        } else {
            resize_bilinear(&src, h32, w32)
        };
        let (rh, rw) = (height as f32 / h32 as f32, width as f32 / w32 as f32);
        let (mut feats, logits, heat) = self.forward(x);
        normalize_channels(&mut feats);
        let k1h = keypoint_heatmap(&logits);
        let kps = nms(&k1h, 0.05, 5);
        let mut scored: Vec<(f32, [f32; 2])> = kps
            .into_iter()
            .map(|(x, y)| {
                let p = [x as f32, y as f32];
                let s = sample_nearest(&k1h, p, h32, w32) * sample_bilinear(&heat, 0, p, h32, w32);
                (s, p)
            })
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        scored.truncate(top_k);
        scored.retain(|s| s.0 > 0.0);
        let mut out = Features::default();
        for (s, p) in scored {
            let mut d: Vec<f32> = (0..64).map(|c| sample_bicubic(&feats, c, p, h32, w32)).collect();
            let n = d.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-12);
            d.iter_mut().for_each(|v| *v /= n);
            out.descriptors.extend_from_slice(&d);
            out.keypoints.push([p[0] * rw, p[1] * rh]);
            out.scores.push(s);
        }
        out
    }
}

fn normalize_channels(m: &mut Map) {
    let n = m.h * m.w;
    for i in 0..n {
        let norm = (0..m.c)
            .map(|c| m.data[c * n + i].powi(2))
            .sum::<f32>()
            .sqrt()
            .max(1e-12);
        for c in 0..m.c {
            m.data[c * n + i] /= norm;
        }
    }
}

/// Softmax over the 65 logit channels, drop the "no keypoint" bin, and rearrange the
/// 64 cell scores into a full-resolution (1, 8h, 8w) heatmap.
fn keypoint_heatmap(logits: &Map) -> Map {
    let (h, w) = (logits.h, logits.w);
    let n = h * w;
    let mut out = Map::zeros(1, h * 8, w * 8);
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let max = (0..65).map(|c| logits.data[c * n + i]).fold(f32::MIN, f32::max);
            let sum: f32 = (0..65).map(|c| (logits.data[c * n + i] - max).exp()).sum();
            for c in 0..64 {
                let v = (logits.data[c * n + i] - max).exp() / sum;
                let (dy, dx) = (c / 8, c % 8);
                out.data[(y * 8 + dy) * (w * 8) + x * 8 + dx] = v;
            }
        }
    }
    out
}

/// Positions (x, y) that equal the maximum of their k x k window and exceed `threshold`.
fn nms(m: &Map, threshold: f32, k: usize) -> Vec<(usize, usize)> {
    let r = (k / 2) as isize;
    let mut out = Vec::new();
    for y in 0..m.h {
        for x in 0..m.w {
            let v = m.at(0, y, x);
            if v <= threshold {
                continue;
            }
            let mut is_max = true;
            'win: for dy in -r..=r {
                for dx in -r..=r {
                    let (yy, xx) = (y as isize + dy, x as isize + dx);
                    if yy >= 0
                        && xx >= 0
                        && (yy as usize) < m.h
                        && (xx as usize) < m.w
                        && m.at(0, yy as usize, xx as usize) > v
                    {
                        is_max = false;
                        break 'win;
                    }
                }
            }
            if is_max {
                out.push((x, y));
            }
        }
    }
    out
}

/// grid_sample source coordinate (align_corners=False) for a position given in a
/// (H, W) pixel frame, on a map of size `len`.
#[inline]
fn src_coord(p: f32, full: usize, len: usize) -> f32 {
    let g = 2.0 * p / (full as f32 - 1.0) - 1.0;
    ((g + 1.0) * len as f32 - 1.0) / 2.0
}

#[inline]
fn tap(m: &Map, c: usize, y: isize, x: isize) -> f32 {
    if y < 0 || x < 0 || y as usize >= m.h || x as usize >= m.w {
        0.0
    } else {
        m.at(c, y as usize, x as usize)
    }
}

fn sample_nearest(m: &Map, p: [f32; 2], h: usize, w: usize) -> f32 {
    let x = src_coord(p[0], w, m.w).round_ties_even() as isize;
    let y = src_coord(p[1], h, m.h).round_ties_even() as isize;
    tap(m, 0, y, x)
}

fn sample_bilinear(m: &Map, c: usize, p: [f32; 2], h: usize, w: usize) -> f32 {
    let x = src_coord(p[0], w, m.w);
    let y = src_coord(p[1], h, m.h);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (x0, y0) = (x0 as isize, y0 as isize);
    let a = tap(m, c, y0, x0) * (1.0 - fx) + tap(m, c, y0, x0 + 1) * fx;
    let b = tap(m, c, y0 + 1, x0) * (1.0 - fx) + tap(m, c, y0 + 1, x0 + 1) * fx;
    a * (1.0 - fy) + b * fy
}

fn cubic_weights(t: f32) -> [f32; 4] {
    const A: f32 = -0.75;
    let near = |x: f32| ((A + 2.0) * x - (A + 3.0)) * x * x + 1.0;
    let far = |x: f32| ((A * x - 5.0 * A) * x + 8.0 * A) * x - 4.0 * A;
    [far(t + 1.0), near(t), near(1.0 - t), far(2.0 - t)]
}

fn sample_bicubic(m: &Map, c: usize, p: [f32; 2], h: usize, w: usize) -> f32 {
    let x = src_coord(p[0], w, m.w);
    let y = src_coord(p[1], h, m.h);
    let (x0, y0) = (x.floor(), y.floor());
    let wx = cubic_weights(x - x0);
    let wy = cubic_weights(y - y0);
    let (x0, y0) = (x0 as isize, y0 as isize);
    let mut s = 0.0;
    for (j, wyj) in wy.iter().enumerate() {
        let mut row = 0.0;
        for (i, wxi) in wx.iter().enumerate() {
            row += wxi * tap(m, c, y0 - 1 + j as isize, x0 - 1 + i as isize);
        }
        s += wyj * row;
    }
    s
}

/// Mutual nearest neighbours by cosine similarity; pairs (index in a, index in b)
/// whose best similarity also exceeds `min_cossim`.
pub fn match_mnn(a: &Features, b: &Features, min_cossim: f32) -> Vec<(usize, usize)> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let (na, nb) = (a.len(), b.len());
    let mut sim = vec![0.0f32; na * nb];
    unsafe {
        matrixmultiply::sgemm(
            na,
            64,
            nb,
            1.0,
            a.descriptors.as_ptr(),
            64,
            1,
            b.descriptors.as_ptr(),
            1,
            64,
            0.0,
            sim.as_mut_ptr(),
            nb as isize,
            1,
        );
    }
    let best_b: Vec<usize> = (0..na)
        .map(|i| {
            (0..nb)
                .max_by(|&x, &y| sim[i * nb + x].total_cmp(&sim[i * nb + y]))
                .unwrap_or(0)
        })
        .collect();
    let best_a: Vec<usize> = (0..nb)
        .map(|j| {
            (0..na)
                .max_by(|&x, &y| sim[x * nb + j].total_cmp(&sim[y * nb + j]))
                .unwrap_or(0)
        })
        .collect();
    (0..na)
        .filter(|&i| best_a[best_b[i]] == i && sim[i * nb + best_b[i]] > min_cossim)
        .map(|i| (i, best_b[i]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn bundled_weights_are_the_upstream_file() {
        let hex: String = Sha256::digest(BUNDLED_WEIGHTS)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(hex, WEIGHTS_SHA256);
    }

    #[test]
    fn bundled_weights_load_and_run() {
        let net = bundled().expect("load");
        // Random 6-pixel blocks: plenty of corners.
        let (w, h) = (128usize, 96usize);
        let block = |bx: usize, by: usize| ((bx * 7919 + by * 104_729) % 251) as u8;
        let img: Vec<u8> = (0..w * h).map(|i| block((i % w) / 6, (i / w) / 6)).collect();
        let f = net.detect_and_compute(&img, w, h, 256);
        assert!(f.len() > 10, "{} keypoints", f.len());
        assert_eq!(f.descriptors.len(), f.len() * 64);
    }
}
