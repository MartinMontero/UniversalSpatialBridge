//! The few CPU operations XFeat needs, on channel-major (C, H, W) float maps. Each one
//! follows PyTorch's definition (padding, rounding, `align_corners=False`) so the
//! weights behave as they were trained.

/// A (C, H, W) float32 feature map, channel-major.
#[derive(Clone, Debug)]
pub struct Map {
    pub c: usize,
    pub h: usize,
    pub w: usize,
    pub data: Vec<f32>,
}

impl Map {
    pub fn zeros(c: usize, h: usize, w: usize) -> Self {
        Map {
            c,
            h,
            w,
            data: vec![0.0; c * h * w],
        }
    }
    #[inline]
    pub fn at(&self, c: usize, y: usize, x: usize) -> f32 {
        self.data[(c * self.h + y) * self.w + x]
    }
    pub fn plane(&self, c: usize) -> &[f32] {
        &self.data[c * self.h * self.w..(c + 1) * self.h * self.w]
    }
    pub fn plus(mut self, other: &Map) -> Map {
        debug_assert_eq!((self.c, self.h, self.w), (other.c, other.h, other.w));
        for (a, b) in self.data.iter_mut().zip(&other.data) {
            *a += b;
        }
        self
    }
}

/// 2-D convolution: weight (O, I, k, k) row-major, optional bias (O).
pub fn conv2d(x: &Map, weight: &[f32], bias: Option<&[f32]>, out_c: usize, k: usize, stride: usize, pad: usize) -> Map {
    let ho = (x.h + 2 * pad - k) / stride + 1;
    let wo = (x.w + 2 * pad - k) / stride + 1;
    let n = ho * wo;
    let kk = x.c * k * k;
    assert_eq!(weight.len(), out_c * kk, "conv weight shape");
    let cols_owned;
    let cols: &[f32] = if k == 1 && stride == 1 && pad == 0 {
        &x.data
    } else {
        // im2col: row (ci, ky, kx), column (oy, ox).
        let mut cols = vec![0.0f32; kk * n];
        for ci in 0..x.c {
            for ky in 0..k {
                for kx in 0..k {
                    let row = (ci * k + ky) * k + kx;
                    let dst = &mut cols[row * n..(row + 1) * n];
                    for oy in 0..ho {
                        let iy = (oy * stride + ky) as isize - pad as isize;
                        if iy < 0 || iy >= x.h as isize {
                            continue;
                        }
                        let src = &x.data[(ci * x.h + iy as usize) * x.w..][..x.w];
                        let drow = &mut dst[oy * wo..(oy + 1) * wo];
                        for (ox, d) in drow.iter_mut().enumerate() {
                            let ix = (ox * stride + kx) as isize - pad as isize;
                            if ix >= 0 && (ix as usize) < x.w {
                                *d = src[ix as usize];
                            }
                        }
                    }
                }
            }
        }
        cols_owned = cols;
        &cols_owned
    };
    let mut out = Map::zeros(out_c, ho, wo);
    if let Some(b) = bias {
        for (o, &bv) in b.iter().enumerate() {
            out.data[o * n..(o + 1) * n].fill(bv);
        }
    }
    let beta = if bias.is_some() { 1.0 } else { 0.0 };
    // out (O x n) = weight (O x kk) * cols (kk x n)
    unsafe {
        matrixmultiply::sgemm(
            out_c,
            kk,
            n,
            1.0,
            weight.as_ptr(),
            kk as isize,
            1,
            cols.as_ptr(),
            n as isize,
            1,
            beta,
            out.data.as_mut_ptr(),
            n as isize,
            1,
        );
    }
    out
}

/// BatchNorm in eval mode without affine parameters (eps 1e-5), then ReLU.
pub fn batchnorm_relu(mut x: Map, mean: &[f32], var: &[f32]) -> Map {
    let n = x.h * x.w;
    for c in 0..x.c {
        let inv = 1.0 / (var[c] + 1e-5).sqrt();
        let m = mean[c];
        for v in &mut x.data[c * n..(c + 1) * n] {
            *v = ((*v - m) * inv).max(0.0);
        }
    }
    x
}

/// InstanceNorm2d (no affine, eps 1e-5) of a single-channel map.
pub fn instance_norm(mut x: Map) -> Map {
    let n = (x.h * x.w) as f64;
    for c in 0..x.c {
        let p = &mut x.data[c * x.h * x.w..(c + 1) * x.h * x.w];
        let mean = p.iter().map(|&v| v as f64).sum::<f64>() / n;
        let var = p.iter().map(|&v| (v as f64 - mean).powi(2)).sum::<f64>() / n;
        let inv = 1.0 / (var + 1e-5).sqrt();
        for v in p.iter_mut() {
            *v = ((*v as f64 - mean) * inv) as f32;
        }
    }
    x
}

/// AvgPool2d(k, stride=k) with no padding.
pub fn avg_pool(x: &Map, k: usize) -> Map {
    let (ho, wo) = (x.h / k, x.w / k);
    let mut out = Map::zeros(x.c, ho, wo);
    let inv = 1.0 / (k * k) as f32;
    for c in 0..x.c {
        for oy in 0..ho {
            for ox in 0..wo {
                let mut s = 0.0;
                for dy in 0..k {
                    for dx in 0..k {
                        s += x.at(c, oy * k + dy, ox * k + dx);
                    }
                }
                out.data[(c * ho + oy) * wo + ox] = s * inv;
            }
        }
    }
    out
}

/// Source coordinate and weights for bilinear resizing with `align_corners=False`.
fn lin_taps(out_len: usize, in_len: usize) -> Vec<(usize, usize, f32)> {
    let scale = in_len as f32 / out_len as f32;
    (0..out_len)
        .map(|o| {
            let src = ((o as f32 + 0.5) * scale - 0.5).max(0.0);
            let i0 = (src.floor() as usize).min(in_len - 1);
            let i1 = (i0 + 1).min(in_len - 1);
            (i0, i1, src - i0 as f32)
        })
        .collect()
}

/// F.interpolate(mode='bilinear', align_corners=False) to (h, w).
pub fn resize_bilinear(x: &Map, h: usize, w: usize) -> Map {
    let ty = lin_taps(h, x.h);
    let tx = lin_taps(w, x.w);
    let mut out = Map::zeros(x.c, h, w);
    for c in 0..x.c {
        for (oy, &(y0, y1, fy)) in ty.iter().enumerate() {
            for (ox, &(x0, x1, fx)) in tx.iter().enumerate() {
                let a = x.at(c, y0, x0) * (1.0 - fx) + x.at(c, y0, x1) * fx;
                let b = x.at(c, y1, x0) * (1.0 - fx) + x.at(c, y1, x1) * fx;
                out.data[(c * h + oy) * w + ox] = a * (1.0 - fy) + b * fy;
            }
        }
    }
    out
}

/// Space-to-depth with window `ws`: (1, H, W) to (ws*ws, H/ws, W/ws), channel = dy*ws+dx.
pub fn unfold(x: &Map, ws: usize) -> Map {
    assert_eq!(x.c, 1);
    let (ho, wo) = (x.h / ws, x.w / ws);
    let mut out = Map::zeros(ws * ws, ho, wo);
    for dy in 0..ws {
        for dx in 0..ws {
            let ch = dy * ws + dx;
            for oy in 0..ho {
                for ox in 0..wo {
                    out.data[(ch * ho + oy) * wo + ox] = x.at(0, oy * ws + dy, ox * ws + dx);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conv_3x3_padded_matches_direct_sum() {
        // 1 input channel 3x3, one output, all-ones kernel: each output = sum of the
        // in-bounds 3x3 neighbourhood.
        let x = Map {
            c: 1,
            h: 3,
            w: 3,
            data: (1..=9).map(|v| v as f32).collect(),
        };
        let out = conv2d(&x, &[1.0; 9], None, 1, 3, 1, 1);
        assert_eq!(out.data, vec![12., 21., 16., 27., 45., 33., 24., 39., 28.]);
        let s2 = conv2d(&x, &[1.0; 9], Some(&[1.0]), 1, 3, 2, 1);
        assert_eq!((s2.h, s2.w), (2, 2));
        assert_eq!(s2.data, vec![13., 17., 25., 29.]);
    }

    #[test]
    fn bilinear_matches_pytorch_half_pixel_rule() {
        // torch.nn.functional.interpolate([[0, 1]], size=4, mode='bilinear') along x:
        // [0, 0.25, 0.75, 1].
        let x = Map {
            c: 1,
            h: 1,
            w: 2,
            data: vec![0.0, 1.0],
        };
        let out = resize_bilinear(&x, 1, 4);
        assert_eq!(out.data, vec![0.0, 0.25, 0.75, 1.0]);
    }

    #[test]
    fn unfold_orders_channels_row_major_within_window() {
        let x = Map {
            c: 1,
            h: 2,
            w: 4,
            data: vec![0., 1., 2., 3., 4., 5., 6., 7.],
        };
        let u = unfold(&x, 2);
        assert_eq!((u.c, u.h, u.w), (4, 1, 2));
        assert_eq!(u.data, vec![0., 2., 1., 3., 4., 6., 5., 7.]);
    }
}
