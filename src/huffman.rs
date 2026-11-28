//! Huffman 解码（对应游戏的解压例程）。
//!
//! 块头为 MSB-first 位流：out_size、256 个权重（差分编码）；
//! 负载从字节边界开始，为 LSB-first 位流，child[0] 对应 bit=0。

pub const NNODE: usize = 511;

pub struct BitR<'a> {
    d: &'a [u8],
    p: usize,
}

impl<'a> BitR<'a> {
    pub fn new(d: &'a [u8]) -> Self {
        Self { d, p: 0 }
    }

    pub fn get(&mut self, n: usize) -> u64 {
        let mut v: u64 = 0;
        for _ in 0..n {
            let idx = self.p >> 3;
            let byte = if idx < self.d.len() { self.d[idx] } else { 0 };
            let bit = ((byte >> (7 - (self.p & 7))) & 1) as u64;
            v = (v << 1) | bit;
            self.p += 1;
        }
        v
    }
}

/// 返回 (输出长度, 权重表, 头部占用位数)
pub fn parse_header(dec: &[u8]) -> Option<(usize, [i64; 256], usize)> {
    let mut br = BitR::new(dec);
    let n1 = br.get(6) as usize;
    let out_size = br.get(n1 + 1) as usize;
    let n2 = br.get(6) as usize;
    br.get(n2 + 1);
    let nb = 2 * (br.get(3) as usize + 1);
    br.get(1);
    let mut w = [0i64; 256];
    w[0] = br.get(nb) as i64;
    for i in 1..256 {
        let nb = 2 * (br.get(3) as usize + 1);
        let sign = br.get(1);
        let v = br.get(nb) as i64;
        w[i] = if sign != 0 { w[i - 1] - v } else { w[i - 1] + v };
    }
    Some((out_size, w, br.p))
}

pub fn build_tree(w: &[i64; 256]) -> ([i32; NNODE], [i32; NNODE], i32) {
    let mut wt = [0i64; NNODE];
    let mut nxt = [-1i32; NNODE];
    let mut ch0 = [-1i32; NNODE];
    let mut ch1 = [-1i32; NNODE];
    wt[..256].copy_from_slice(&w[..]);
    let mut rem = 256usize;
    let mut new = 256usize;
    while rem > 1 {
        let mut b1: i32 = -1;
        let mut b2: i32 = -1;
        let mut found = 0usize;
        for i in 0..NNODE {
            if nxt[i] != -1 {
                continue;
            }
            found += 1;
            if b1 == -1 {
                b1 = i as i32;
            } else if wt[i] < wt[b1 as usize] {
                b2 = b1;
                b1 = i as i32;
            } else if b2 == -1 {
                b2 = i as i32;
            } else if wt[i] < wt[b2 as usize] {
                b2 = i as i32;
            }
            if found >= rem {
                break;
            }
        }
        if b1 < 0 || b2 < 0 {
            break;
        }
        wt[new] = wt[b1 as usize] + wt[b2 as usize];
        ch0[new] = b1;
        ch1[new] = b2;
        nxt[b1 as usize] = new as i32;
        nxt[b2 as usize] = new as i32;
        rem -= 1;
        new += 1;
    }
    (ch0, ch1, (new - 1) as i32)
}

pub fn decode_block(buf: &[u8]) -> Vec<u8> {
    let (out_size, w, bits) = match parse_header(buf) {
        Some(v) => v,
        None => return Vec::new(),
    };
    let (ch0, ch1, root) = build_tree(&w);
    let start = ((bits + 7) / 8) * 8;
    let total = buf.len() * 8;
    let mut pos = start;
    let mut out = Vec::with_capacity(out_size.min(1 << 26));
    while pos < total && out.len() < out_size {
        let mut node = root;
        while node > 255 {
            if pos >= total {
                return out;
            }
            let bit = (buf[pos >> 3] >> (pos & 7)) & 1;
            pos += 1;
            let nxt = if bit == 0 {
                ch0[node as usize]
            } else {
                ch1[node as usize]
            };
            if nxt < 0 {
                return out;
            }
            node = nxt;
        }
        out.push(node as u8);
    }
    out
}
