//! 内容完整性校验：用来判断解出来的数据是否真的可用。

const PNG_MAGIC: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];

pub fn png_valid(b: &[u8]) -> bool {
    if b.len() < 8 || b[..8] != PNG_MAGIC {
        return false;
    }
    let mut p = 8usize;
    let n = b.len();
    while p + 12 <= n {
        let ln = u32::from_be_bytes([b[p], b[p + 1], b[p + 2], b[p + 3]]) as usize;
        let typ = &b[p + 4..p + 8];
        let nxt = p + 12 + ln;
        if typ == b"IEND" {
            return nxt == n;
        }
        if nxt > n {
            return false;
        }
        p = nxt;
    }
    false
}

pub fn is_complete(data: &[u8], name: &str) -> bool {
    let up = name.to_ascii_uppercase();
    if up.ends_with(".PNG") {
        return png_valid(data);
    }
    if up.ends_with(".JPG") || up.ends_with(".JPEG") {
        return data.len() >= 4
            && data[..3] == [0xFF, 0xD8, 0xFF]
            && data[data.len() - 2..] == [0xFF, 0xD9];
    }
    if up.ends_with(".WAV") {
        if data.len() < 12 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
            return false;
        }
        let sz = u32::from_le_bytes([data[4], data[5], data[6], data[7]]) as usize;
        return sz + 8 == data.len();
    }
    if up.ends_with(".OGG") {
        return data.len() > 27 && &data[0..4] == b"OggS";
    }
    !data.is_empty()
}
