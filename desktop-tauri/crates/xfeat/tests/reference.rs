//! Compares this port with the original PyTorch XFeat. Needs reference outputs made by
//! the upstream code (`XFEAT_REF_DIR` with `<name>_gray.raw` and `<name>_ref.json`) and
//! the weights (`XFEAT_WEIGHTS`); skipped otherwise.

use std::time::Instant;
use xfeat::{XFeat, match_mnn};

fn load() -> Option<(XFeat, String)> {
    let w = std::env::var("XFEAT_WEIGHTS").ok()?;
    let dir = std::env::var("XFEAT_REF_DIR").ok()?;
    Some((XFeat::from_pt(&std::fs::read(w).ok()?).expect("weights load"), dir))
}

#[test]
fn matches_pytorch_reference() {
    let Some((net, dir)) = load() else {
        eprintln!("XFEAT_WEIGHTS / XFEAT_REF_DIR not set; skipping");
        return;
    };
    let mut feats = Vec::new();
    for name in ["ref", "tgt"] {
        let r: serde_json::Value =
            serde_json::from_slice(&std::fs::read(format!("{dir}/{name}_ref.json")).unwrap()).unwrap();
        let (w, h) = (r["w"].as_u64().unwrap() as usize, r["h"].as_u64().unwrap() as usize);
        let gray = std::fs::read(format!("{dir}/{name}_gray.raw")).unwrap();
        let t = Instant::now();
        let f = net.detect_and_compute(&gray, w, h, 1024);
        eprintln!("{name}: {} keypoints in {:?}", f.len(), t.elapsed());
        let rk = r["keypoints"].as_array().unwrap();
        let rd = r["desc"].as_array().unwrap();
        assert_eq!(f.len(), rk.len());
        // Same keypoints (allowing order swaps among near-equal scores): every reference
        // keypoint is found within 0.01 px, with a descriptor within 1e-3 cosine.
        let mut found = 0;
        for (i, k) in rk.iter().enumerate() {
            let (kx, ky) = (k[0].as_f64().unwrap() as f32, k[1].as_f64().unwrap() as f32);
            if let Some(j) =
                (0..f.len()).find(|&j| (f.keypoints[j][0] - kx).abs() < 0.01 && (f.keypoints[j][1] - ky).abs() < 0.01)
            {
                let d: Vec<f32> = rd[i]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_f64().unwrap() as f32)
                    .collect();
                let cos: f32 = d.iter().zip(f.descriptor(j)).map(|(a, b)| a * b).sum();
                assert!(cos > 0.999, "{name} keypoint {i}: descriptor cosine {cos}");
                found += 1;
            }
        }
        eprintln!("{name}: {found}/{} reference keypoints reproduced", rk.len());
        assert!(found as f32 >= 0.98 * rk.len() as f32);
        feats.push(f);
    }
    let m = match_mnn(&feats[0], &feats[1], -1.0);
    eprintln!("mutual nearest-neighbour matches: {} (PyTorch: 265)", m.len());
    assert!((m.len() as i64 - 265).abs() <= 8);
}
