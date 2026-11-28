//! 密钥派生与循环 XOR。
//!
//! - `derive_key`：偶数位字节 CRC32 取低 4 字节，奇数位字节 CRC32 取低 3 字节
//! - `make_file_key`：密钥串 = 签名 + 文件名 + 父目录 + …（由近到远，全大写）
//!   相位 = rawSize % 7
pub const SIGNATURE: &str = "A47ZZZKA1111";

/// 把字符串按 Latin-1 取字节（超过 0xFF 的字符截断）
pub fn latin1(s: &str) -> Vec<u8> {
    s.chars().map(|c| c as u32 as u8).collect()
}

pub fn derive_key(kb: &[u8]) -> [u8; 7] {
    let even: Vec<u8> = kb.iter().step_by(2).copied().collect();
    let odd: Vec<u8> = kb.iter().skip(1).step_by(2).copied().collect();
    let c1 = crate::crc::crc32(&even);
    let c2 = crate::crc::crc32(&odd);
    [
        (c1 & 0xFF) as u8,
        ((c1 >> 8) & 0xFF) as u8,
        ((c1 >> 16) & 0xFF) as u8,
        ((c1 >> 24) & 0xFF) as u8,
        (c2 & 0xFF) as u8,
        ((c2 >> 8) & 0xFF) as u8,
        ((c2 >> 16) & 0xFF) as u8,
    ]
}

/// parts 为自然顺序（根 → 文件），内部反转
pub fn make_file_key(parts: &[String], raw_size: u64) -> ([u8; 7], String) {
    let mut ks = String::from(SIGNATURE);
    for p in parts.iter().rev() {
        ks.push_str(&p.to_ascii_uppercase());
    }
    let raw = derive_key(&latin1(&ks));
    let ph = (raw_size % 7) as usize;
    let mut key = [0u8; 7];
    for i in 0..7 {
        key[i] = raw[(ph + i) % 7];
    }
    (key, ks)
}

pub fn xor_cycle(data: &[u8], key: &[u8; 7]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    for (i, &b) in data.iter().enumerate() {
        out.push(b ^ key[i % 7]);
    }
    out
}
