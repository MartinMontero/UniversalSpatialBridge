//! Reads a PyTorch `state_dict` saved with `torch.save` (a ZIP of a pickle plus raw
//! tensor storages) without Python. Supports what such files use: protocol-2 pickles
//! of an `OrderedDict` of `torch._utils._rebuild_tensor_v2` calls over float32
//! storages. Anything else is reported as an error rather than guessed at.

use std::collections::HashMap;

#[derive(Debug, thiserror::Error)]
pub enum PtError {
    #[error("not a ZIP archive: {0}")]
    Zip(&'static str),
    #[error("ZIP entry {0} is compressed; torch.save writes stored entries")]
    Compressed(String),
    #[error("missing ZIP entry {0}")]
    Missing(String),
    #[error("pickle: {0}")]
    Pickle(String),
}

/// A float32 tensor: shape and contiguous row-major data.
#[derive(Debug, Clone)]
pub struct Tensor {
    pub shape: Vec<usize>,
    pub data: Vec<f32>,
}

fn u16le(b: &[u8], at: usize) -> usize {
    u16::from_le_bytes([b[at], b[at + 1]]) as usize
}
fn u32le(b: &[u8], at: usize) -> usize {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize
}

/// Stored (uncompressed) entries of a ZIP file, by name.
fn zip_entries(b: &[u8]) -> Result<HashMap<String, &[u8]>, PtError> {
    // End of central directory record: signature 0x06054b50 within the last 64 KiB + 22.
    let start = b.len().saturating_sub(65_557);
    let eocd = (start..b.len().saturating_sub(21))
        .rev()
        .find(|&i| b[i..i + 4] == [0x50, 0x4b, 0x05, 0x06])
        .ok_or(PtError::Zip("no end-of-central-directory record"))?;
    let count = u16le(b, eocd + 10);
    let mut at = u32le(b, eocd + 16);
    let mut out = HashMap::new();
    for _ in 0..count {
        if at + 46 > b.len() || b[at..at + 4] != [0x50, 0x4b, 0x01, 0x02] {
            return Err(PtError::Zip("bad central directory entry"));
        }
        let method = u16le(b, at + 10);
        let size = u32le(b, at + 20);
        let name_len = u16le(b, at + 28);
        let extra_len = u16le(b, at + 30);
        let comment_len = u16le(b, at + 32);
        let local = u32le(b, at + 42);
        let name = String::from_utf8_lossy(&b[at + 46..at + 46 + name_len]).into_owned();
        if method != 0 {
            return Err(PtError::Compressed(name));
        }
        if local + 30 > b.len() {
            return Err(PtError::Zip("local header out of range"));
        }
        let data_at = local + 30 + u16le(b, local + 26) + u16le(b, local + 28);
        let data = b
            .get(data_at..data_at + size)
            .ok_or(PtError::Zip("entry out of range"))?;
        out.insert(name, data);
        at += 46 + name_len + extra_len + comment_len;
    }
    Ok(out)
}

/// A tensor as the pickle describes it: storage key, dtype, offset, shape, stride.
#[derive(Debug, Clone)]
struct TensorRef {
    key: String,
    dtype: String,
    offset: usize,
    shape: Vec<usize>,
    stride: Vec<usize>,
}

#[derive(Debug, Clone)]
enum V {
    None,
    Bool,
    Int(i64),
    Str(String),
    Tuple(Vec<V>),
    Dict(Vec<(V, V)>),
    Global(String),
    /// Persistent id of a storage: (key, dtype name).
    Storage(String, String),
    Tensor(Box<TensorRef>),
    Mark,
}

fn p_err<T>(m: impl Into<String>) -> Result<T, PtError> {
    Err(PtError::Pickle(m.into()))
}

/// Parses the state-dict pickle into (name, tensor reference) pairs.
fn unpickle(p: &[u8]) -> Result<Vec<(String, TensorRef)>, PtError> {
    let mut stack: Vec<V> = Vec::new();
    let mut memo: HashMap<usize, V> = HashMap::new();
    let mut i = 0usize;
    let take = |i: &mut usize, n: usize| -> Result<&[u8], PtError> {
        let s = p.get(*i..*i + n).ok_or(PtError::Pickle("truncated".into()))?;
        *i += n;
        Ok(s)
    };
    let pop_mark = |stack: &mut Vec<V>| -> Result<Vec<V>, PtError> {
        let at = stack
            .iter()
            .rposition(|v| matches!(v, V::Mark))
            .ok_or(PtError::Pickle("no MARK".into()))?;
        let items = stack.split_off(at + 1);
        stack.pop();
        Ok(items)
    };
    loop {
        let op = take(&mut i, 1)?[0];
        match op {
            0x80 => {
                take(&mut i, 1)?;
            } // PROTO
            b'.' => break, // STOP
            b'}' => stack.push(V::Dict(Vec::new())),
            b')' => stack.push(V::Tuple(Vec::new())),
            b'(' => stack.push(V::Mark),
            b'N' => stack.push(V::None),
            0x88 => stack.push(V::Bool),
            0x89 => stack.push(V::Bool),
            b'K' => stack.push(V::Int(take(&mut i, 1)?[0] as i64)),
            b'M' => {
                let b = take(&mut i, 2)?;
                stack.push(V::Int(u16::from_le_bytes([b[0], b[1]]) as i64))
            }
            b'J' => {
                let b = take(&mut i, 4)?;
                stack.push(V::Int(i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as i64))
            }
            b'X' => {
                let b = take(&mut i, 4)?;
                let n = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
                stack.push(V::Str(String::from_utf8_lossy(take(&mut i, n)?).into_owned()))
            }
            b'c' => {
                let rest = &p[i..];
                let nl1 = rest
                    .iter()
                    .position(|&c| c == b'\n')
                    .ok_or(PtError::Pickle("GLOBAL".into()))?;
                let nl2 = rest[nl1 + 1..]
                    .iter()
                    .position(|&c| c == b'\n')
                    .ok_or(PtError::Pickle("GLOBAL".into()))?;
                let module = String::from_utf8_lossy(&rest[..nl1]);
                let name = String::from_utf8_lossy(&rest[nl1 + 1..nl1 + 1 + nl2]);
                i += nl1 + nl2 + 2;
                stack.push(V::Global(format!("{module}.{name}")));
            }
            b'q' => {
                let k = take(&mut i, 1)?[0] as usize;
                memo.insert(k, stack.last().cloned().ok_or(PtError::Pickle("BINPUT".into()))?);
            }
            b'r' => {
                let b = take(&mut i, 4)?;
                let k = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
                memo.insert(k, stack.last().cloned().ok_or(PtError::Pickle("LONG_BINPUT".into()))?);
            }
            b'h' => {
                let k = take(&mut i, 1)?[0] as usize;
                stack.push(memo.get(&k).cloned().ok_or(PtError::Pickle("BINGET".into()))?)
            }
            b'j' => {
                let b = take(&mut i, 4)?;
                let k = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
                stack.push(memo.get(&k).cloned().ok_or(PtError::Pickle("LONG_BINGET".into()))?)
            }
            b't' => {
                let items = pop_mark(&mut stack)?;
                stack.push(V::Tuple(items))
            }
            0x85..=0x87 => {
                let n = (op - 0x84) as usize;
                if stack.len() < n {
                    return p_err("TUPLEn underflow");
                }
                let items = stack.split_off(stack.len() - n);
                stack.push(V::Tuple(items))
            }
            b'Q' => {
                // BINPERSID: ('storage', <dtype global>, key, location, numel)
                match stack.pop() {
                    Some(V::Tuple(t)) if t.len() >= 3 => {
                        let dtype = match &t[1] {
                            V::Global(g) => g.clone(),
                            _ => return p_err("storage dtype"),
                        };
                        let key = match &t[2] {
                            V::Str(s) => s.clone(),
                            _ => return p_err("storage key"),
                        };
                        stack.push(V::Storage(key, dtype))
                    }
                    _ => return p_err("BINPERSID"),
                }
            }
            b'R' => {
                let args = match stack.pop() {
                    Some(V::Tuple(t)) => t,
                    _ => return p_err("REDUCE args"),
                };
                let f = match stack.pop() {
                    Some(V::Global(g)) => g,
                    _ => return p_err("REDUCE callable"),
                };
                match f.as_str() {
                    "collections.OrderedDict" => stack.push(V::Dict(Vec::new())),
                    "torch._utils._rebuild_tensor_v2" => {
                        let ints = |v: &V| -> Result<Vec<usize>, PtError> {
                            match v {
                                V::Tuple(t) => t
                                    .iter()
                                    .map(|x| match x {
                                        V::Int(n) if *n >= 0 => Ok(*n as usize),
                                        _ => p_err("tensor size"),
                                    })
                                    .collect(),
                                _ => p_err("tensor size tuple"),
                            }
                        };
                        let (key, dtype) = match args.first() {
                            Some(V::Storage(k, d)) => (k.clone(), d.clone()),
                            _ => return p_err("tensor storage"),
                        };
                        let offset = match args.get(1) {
                            Some(V::Int(n)) if *n >= 0 => *n as usize,
                            _ => return p_err("tensor offset"),
                        };
                        let shape = ints(args.get(2).unwrap_or(&V::None))?;
                        let stride = ints(args.get(3).unwrap_or(&V::None))?;
                        stack.push(V::Tensor(Box::new(TensorRef {
                            key,
                            dtype,
                            offset,
                            shape,
                            stride,
                        })))
                    }
                    other => return p_err(format!("unsupported callable {other}")),
                }
            }
            b's' => {
                let v = stack.pop();
                let k = stack.pop();
                match (stack.last_mut(), k, v) {
                    (Some(V::Dict(d)), Some(k), Some(v)) => d.push((k, v)),
                    _ => return p_err("SETITEM"),
                }
            }
            b'u' => {
                let items = pop_mark(&mut stack)?;
                match stack.last_mut() {
                    Some(V::Dict(d)) => {
                        let mut it = items.into_iter();
                        while let (Some(k), Some(v)) = (it.next(), it.next()) {
                            d.push((k, v));
                        }
                    }
                    _ => return p_err("SETITEMS"),
                }
            }
            b'b' => {
                // BUILD: state (here the OrderedDict's _metadata); ignore it.
                stack.pop();
            }
            other => return p_err(format!("unsupported opcode 0x{other:02x} at {}", i - 1)),
        }
    }
    let mut out = Vec::new();
    match stack.pop() {
        Some(V::Dict(d)) => {
            for (k, v) in d {
                if let (V::Str(name), V::Tensor(t)) = (k, v) {
                    out.push((name, *t));
                }
            }
        }
        _ => return p_err("top level is not a dict"),
    }
    Ok(out)
}

/// Loads every float32 tensor of a `torch.save`d state dict.
pub fn load_state_dict(bytes: &[u8]) -> Result<HashMap<String, Tensor>, PtError> {
    let entries = zip_entries(bytes)?;
    let (pkl_name, pkl) = entries
        .iter()
        .find(|(n, _)| n.ends_with("/data.pkl"))
        .ok_or_else(|| PtError::Missing("*/data.pkl".into()))?;
    let prefix = pkl_name.trim_end_matches("data.pkl").to_string();
    let mut out = HashMap::new();
    for (
        name,
        TensorRef {
            key,
            dtype,
            offset,
            shape,
            stride,
        },
    ) in unpickle(pkl)?
    {
        if dtype != "torch.FloatStorage" {
            continue; // e.g. num_batches_tracked (LongStorage)
        }
        let path = format!("{prefix}data/{key}");
        let raw = entries.get(&path).ok_or_else(|| PtError::Missing(path.clone()))?;
        let numel: usize = shape.iter().product();
        // Only contiguous tensors (what state dicts hold).
        let mut expect = 1usize;
        for (d, s) in shape.iter().zip(&stride).rev() {
            if *d > 1 && *s != expect {
                return Err(PtError::Pickle(format!("{name}: non-contiguous tensor")));
            }
            expect *= d;
        }
        let bytes = raw
            .get(offset * 4..(offset + numel) * 4)
            .ok_or_else(|| PtError::Pickle(format!("{name}: storage too short")))?;
        let data = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .collect();
        out.insert(name, Tensor { shape, data });
    }
    Ok(out)
}
