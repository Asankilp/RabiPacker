//! 读取 .kanobi：解析索引、还原路径、解出单个文件。
use crate::crypt::{derive_key, make_file_key, xor_cycle, SIGNATURE};
use crate::huffman;
use crate::lzss;
use crate::util::{HEADER_SIZE, BLOCK_EXP};
use crate::validate::is_complete;

pub const ENTRY_SIZE: usize = 72;
pub const DIRNODE_SIZE: usize = 32;
pub const NO_COMPRESS: u64 = 0xFFFF_FFFF_FFFF_FFFF;
pub const FLAG_ROOT: u32 = 0x10;
pub const FLAG_DIR: u32 = 0x30;
pub const FLAG_FILE: u32 = 0x20;
pub const BLOCK_HALF: usize = 10240;

#[derive(Clone, Debug)]
pub struct Entry {
    pub index: usize,
    pub name: String,
    pub flags: u32,
    pub data_off: u64,
    pub raw_size: u64,
    pub stored: u64,
    pub chunk: u64,
    pub parts: Vec<String>,
}

#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub struct DirNode {
    pub self_off: u64,
    pub parent: u64,
    pub n: u32,
    pub first_child: u64,
}

#[allow(dead_code)]
pub struct Kanobi {
    pub path: String,
    pub name: String,
    pub data: Vec<u8>,
    pub version: u16,
    pub index_raw_size: u32,
    pub header_size: u32,
    pub index_off: u64,
    pub entry_off: u32,
    pub dir_off: u32,
    pub codepage: u32,
    pub flags: u8,
    pub no_crypt: bool,
    pub index_raw: bool,
    pub block_size: u32,
    pub index: Vec<u8>,
    pub entries: Vec<Entry>,
    pub dirs: Vec<DirNode>,
}

impl Kanobi {
    pub fn open(path: &str) -> Result<Self, String> {
        let data = std::fs::read(path).map_err(|e| {
            crate::t!("读取失败 {}: {}", "failed to read {}: {}", path, e).to_string()
        })?;
        if data.len() < HEADER_SIZE || &data[0..2] != b"DX" {
            return Err(crate::t!(
                "不是 .kanobi 容器: {}",
                "not a .kanobi container: {}",
                path
            )
            .to_string());
        }
        let u16le = |o: usize| u16::from_le_bytes([data[o], data[o + 1]]);
        let u32le = |o: usize| {
            u32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]])
        };
        let u64le = |o: usize| {
            u64::from_le_bytes([
                data[o],
                data[o + 1],
                data[o + 2],
                data[o + 3],
                data[o + 4],
                data[o + 5],
                data[o + 6],
                data[o + 7],
            ])
        };
        let flags = data[0x2C];
        let mut k = Kanobi {
            path: path.to_string(),
            name: std::path::Path::new(path)
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| path.to_string()),
            version: u16le(2),
            index_raw_size: u32le(4),
            header_size: u32le(8),
            index_off: u64le(0x10),
            entry_off: u32le(0x18),
            dir_off: u32le(0x20),
            codepage: u32le(0x28),
            flags,
            no_crypt: flags & 1 != 0,
            index_raw: flags & 2 != 0,
            block_size: if data.len() > 0x30 {
                (data[0x30] as u32) << 11
            } else {
                (BLOCK_EXP as u32) << 11
            },
            data,
            index: Vec::new(),
            entries: Vec::new(),
            dirs: Vec::new(),
        };
        k.load_index()?;
        Ok(k)
    }

    fn load_index(&mut self) -> Result<(), String> {
        let off = self.index_off as usize;
        if off > self.data.len() {
            return Err(crate::t!("索引偏移越界", "index offset out of range").to_string());
        }
        let tail = &self.data[off..];
        let dec = if self.no_crypt {
            tail.to_vec()
        } else {
            xor_cycle(tail, &derive_key(&crate::crypt::latin1(SIGNATURE)))
        };
        self.index = if self.index_raw {
            let n = (self.index_raw_size as usize).min(dec.len());
            dec[..n].to_vec()
        } else {
            let h = huffman::decode_block(&dec);
            if h.len() >= 9 {
                let osz = u32::from_le_bytes([h[0], h[1], h[2], h[3]]) as usize;
                let blk = u32::from_le_bytes([h[4], h[5], h[6], h[7]]) as usize;
                let esc = h[8];
                lzss::decompress(&h, osz, blk, esc)
            } else {
                h
            }
        };

        let n_ent = (self.dir_off as usize).saturating_sub(self.entry_off as usize)
            / ENTRY_SIZE;
        for i in 0..n_ent {
            let base = self.entry_off as usize + i * ENTRY_SIZE;
            if base + ENTRY_SIZE > self.index.len() {
                break;
            }
            let mut v = [0u32; 18];
            for (j, slot) in v.iter_mut().enumerate() {
                let o = base + j * 4;
                *slot = u32::from_le_bytes([
                    self.index[o],
                    self.index[o + 1],
                    self.index[o + 2],
                    self.index[o + 3],
                ]);
            }
            let no = v[0] as usize;
            let mut name = String::new();
            if no > 0 && no < self.index.len() {
                let end = (no + 4 + 260).min(self.index.len());
                let slice = &self.index[no + 4..end];
                let cut = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
                name = slice[..cut].iter().map(|&b| b as char).collect();
            }
            self.entries.push(Entry {
                index: i,
                name,
                flags: v[2],
                data_off: v[10] as u64 | ((v[11] as u64) << 32),
                raw_size: v[12] as u64 | ((v[13] as u64) << 32),
                stored: v[14] as u64 | ((v[15] as u64) << 32),
                chunk: v[16] as u64 | ((v[17] as u64) << 32),
                parts: Vec::new(),
            });
        }

        let n_dir = (self.index.len().saturating_sub(self.dir_off as usize)) / DIRNODE_SIZE;
        for i in 0..n_dir {
            let o = self.dir_off as usize + i * DIRNODE_SIZE;
            if o + DIRNODE_SIZE > self.index.len() {
                break;
            }
            let rd64 = |p: usize| {
                u64::from_le_bytes([
                    self.index[p],
                    self.index[p + 1],
                    self.index[p + 2],
                    self.index[p + 3],
                    self.index[p + 4],
                    self.index[p + 5],
                    self.index[p + 6],
                    self.index[p + 7],
                ])
            };
            let rd32 = |p: usize| {
                u32::from_le_bytes([
                    self.index[p],
                    self.index[p + 1],
                    self.index[p + 2],
                    self.index[p + 3],
                ])
            };
            self.dirs.push(DirNode {
                self_off: rd64(o),
                parent: rd64(o + 8),
                n: rd32(o + 16),
                first_child: rd64(o + 24),
            });
        }
        self.assign_paths();
        Ok(())
    }

    fn assign_paths(&mut self) {
        use std::collections::HashMap;
        let mut node_of_entry: HashMap<usize, usize> = HashMap::new();
        for (i, nd) in self.dirs.iter().enumerate() {
            let ei = (nd.self_off as usize) / ENTRY_SIZE;
            if ei < self.entries.len() {
                node_of_entry.insert(ei, i);
            }
        }
        let mut stack: Vec<(usize, Vec<String>)> = Vec::new();
        if let Some(&root) = node_of_entry.get(&0) {
            stack.push((root, Vec::new()));
        }
        while let Some((ni, prefix)) = stack.pop() {
            let nd = self.dirs[ni];
            let start = (nd.first_child as usize) / ENTRY_SIZE;
            for k in 0..nd.n as usize {
                let ei = start + k;
                if ei >= self.entries.len() {
                    break;
                }
                let mut parts = prefix.clone();
                parts.push(self.entries[ei].name.clone());
                self.entries[ei].parts = parts.clone();
                if self.entries[ei].flags == FLAG_DIR {
                    if let Some(&sub) = node_of_entry.get(&ei) {
                        stack.push((sub, parts));
                    }
                }
            }
        }
    }

    pub fn files(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|e| e.flags == FLAG_FILE)
    }

    pub fn file_count(&self) -> usize {
        self.entries.iter().filter(|e| e.flags == FLAG_FILE).count()
    }

    pub fn dir_count(&self) -> usize {
        self.entries.iter().filter(|e| e.flags == FLAG_DIR).count()
    }

    pub fn full_path(&self, e: &Entry) -> String {
        e.parts
            .iter()
            .filter(|s| !s.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join("\\")
    }

    pub fn find(&self, want: &str) -> Option<&Entry> {
        let w = want.replace('/', "\\").to_ascii_uppercase();
        if let Some(e) = self
            .files()
            .find(|e| self.full_path(e).to_ascii_uppercase() == w)
        {
            return Some(e);
        }
        let base = w.rsplit('\\').next().unwrap_or(&w).to_string();
        self.files().find(|e| e.name.to_ascii_uppercase() == base)
    }

    fn slice(&self, start: usize, len: usize) -> &[u8] {
        let end = (start + len).min(self.data.len());
        if start >= end {
            return &[];
        }
        &self.data[start..end]
    }

    pub fn read_entry(&self, e: &Entry) -> Vec<u8> {
        let real = (e.data_off as usize).saturating_add(self.header_size as usize);
        let (key, _) = make_file_key(&e.parts, e.raw_size);
        let dx = |b: &[u8]| -> Vec<u8> {
            if self.no_crypt {
                b.to_vec()
            } else {
                xor_cycle(b, &key)
            }
        };

        if e.chunk == NO_COMPRESS {
            if e.stored == NO_COMPRESS {
                return dx(self.slice(real, e.raw_size as usize));
            }
            let dec = dx(self.slice(real, e.stored as usize));
            if dec.len() < 9 {
                return Vec::new();
            }
            let rs = u32::from_le_bytes([dec[0], dec[1], dec[2], dec[3]]) as usize;
            let ss = u32::from_le_bytes([dec[4], dec[5], dec[6], dec[7]]) as usize;
            let esc = dec[8];
            return lzss::decompress(&dec, rs, ss, esc);
        }

        let raw = e.raw_size as usize;
        let chunk = e.chunk as usize;
        let head = huffman::decode_block(&dx(self.slice(real, chunk)));
        if raw <= head.len() {
            return head[..raw].to_vec();
        }

        let r = chunk % 7;
        let mut rot = [0u8; 7];
        for i in 0..7 {
            rot[i] = key[(r + i) % 7];
        }
        let read_mid = |n: usize, delta: i64| -> Option<Vec<u8>> {
            let start = real as i64 + chunk as i64 + delta;
            if start < 0 {
                return None;
            }
            let start = start as usize;
            if start + n > self.data.len() {
                return None;
            }
            let blob = &self.data[start..start + n];
            Some(if self.no_crypt {
                blob.to_vec()
            } else {
                xor_cycle(blob, &rot)
            })
        };

        // 音频：块内是 LZSS 块，需先拼回再解压
        if head.len() >= 9 {
            let o0 = u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize;
            let s0 = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
            let esc = head[8];
            let ok = o0 > 0 && o0 <= (32 << 20) && s0 > 0 && s0 <= raw.saturating_mul(2).max(1 << 20);
            if ok {
                for total in [s0, s0 + 9] {
                    if total <= head.len() {
                        continue;
                    }
                    let mlen = total - head.len();
                    let mut delta = 0i64;
                    while delta >= -256 {
                        if let Some(mid) = read_mid(mlen, delta) {
                            let cut = BLOCK_HALF.min(head.len());
                            let mut a =
                                Vec::with_capacity(head.len() + mid.len());
                            a.extend_from_slice(&head[..cut]);
                            a.extend_from_slice(&mid);
                            a.extend_from_slice(&head[cut..]);
                            let res = lzss::decompress(&a, o0, s0, esc);
                            if res.len() == raw && is_complete(&res, &e.name) {
                                return res;
                            }
                            let mut b = Vec::with_capacity(head.len() + mid.len());
                            b.extend_from_slice(&head);
                            b.extend_from_slice(&mid);
                            let res = lzss::decompress(&b, o0, s0, esc);
                            if res.len() == raw && is_complete(&res, &e.name) {
                                return res;
                            }
                        }
                        delta -= 1;
                    }
                }
            }
        }

        let cut = BLOCK_HALF.min(head.len());
        let mut out = Vec::with_capacity(raw);
        out.extend_from_slice(&head[..cut]);
        if let Some(mid) = read_mid(raw - head.len(), 0) {
            out.extend_from_slice(&mid);
        }
        out.extend_from_slice(&head[cut..]);
        out
    }
}
