//! LZSS 解码与"全字面量"编码。
//!
//! 块头 9 字节：{u32 解压长度, u32 块总长, u8 转义字节}；
//! 块总长是绝对偏移（含 9 字节头）。

/// 解压。src 必须包含 9 字节块头。
pub fn decompress(src: &[u8], out_size: usize, block_len: usize, esc: u8) -> Vec<u8> {
    if src.len() < 9 {
        return Vec::new();
    }
    let mut p = 9usize;
    let bl = if block_len == 0 || block_len > src.len() {
        src.len()
    } else {
        block_len
    };
    let mut out: Vec<u8> = Vec::with_capacity(out_size);
    while p < bl && out.len() < out_size {
        let c = src[p];
        if c != esc {
            out.push(c);
            p += 1;
            continue;
        }
        if p + 1 >= src.len() {
            break;
        }
        let nx = src[p + 1];
        if nx == esc {
            out.push(esc);
            p += 2;
            continue;
        }
        let n = if nx > esc { nx - 1 } else { nx } as usize;
        p += 2;
        let mut bits = n >> 3;
        if n & 4 != 0 {
            if p >= src.len() {
                break;
            }
            bits |= 32 * src[p] as usize;
            p += 1;
        }
        let mode = n & 3;
        let d: usize = match mode {
            0 => {
                if p + 1 > src.len() {
                    return out;
                }
                let v = src[p] as usize;
                p += 1;
                v
            }
            1 => {
                if p + 2 > src.len() {
                    return out;
                }
                let v = src[p] as usize | ((src[p + 1] as usize) << 8);
                p += 2;
                v
            }
            _ => {
                if p + 3 > src.len() {
                    return out;
                }
                let v = src[p] as usize
                    | ((src[p + 1] as usize) << 8)
                    | ((src[p + 2] as usize) << 16);
                p += 3;
                v
            }
        };
        let mut ln = bits + 4;
        let dd = d + 1;
        while ln > 0 {
            if dd > out.len() {
                return out;
            }
            let base = out.len() - dd;
            let t = ln.min(dd);
            for k in 0..t {
                let b = out[base + k];
                out.push(b);
            }
            ln -= t;
        }
    }
    out
}

/// 在少量候选里挑出现最少的字节作为转义字节
pub fn pick_escape(data: &[u8]) -> u8 {
    let mut best = 0u8;
    let mut best_n = usize::MAX;
    let mut v = 0usize;
    while v < 256 {
        let cnt = data.iter().filter(|&&b| b as usize == v).count();
        if cnt < best_n {
            best_n = cnt;
            best = v as u8;
        }
        v += 16;
    }
    best
}

/// 全字面量编码（合法但不压缩）
pub fn wrap(data: &[u8]) -> Vec<u8> {
    let esc = pick_escape(data);
    let mut pay = Vec::with_capacity(data.len() + data.len() / 64 + 16);
    for &b in data {
        if b == esc {
            pay.push(esc);
            pay.push(esc);
        } else {
            pay.push(b);
        }
    }
    let total = 9 + pay.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.push(esc);
    out.extend_from_slice(&pay);
    out
}
