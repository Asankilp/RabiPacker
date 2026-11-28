//! 写入：从目录构建、替换文件、新增文件。
use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use crate::archive::{Kanobi, DIRNODE_SIZE, ENTRY_SIZE, FLAG_DIR, FLAG_FILE,
                     FLAG_ROOT, NO_COMPRESS};
use crate::crypt::{derive_key, make_file_key, xor_cycle, SIGNATURE};
use crate::lzss;
use crate::t;
use crate::util::{align, name_block, prog_begin, prog_end, say, ALIGN,
                  BLOCK_EXP, CODEPAGE, HEADER_SIZE};

fn pack_key(no_crypt: bool) -> [u8; 7] {
    if no_crypt {
        [0u8; 7]
    } else {
        derive_key(&crate::crypt::latin1(SIGNATURE))
    }
}

fn put32(buf: &mut [u8], off: usize, v: u32) {
    buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

fn put64(buf: &mut [u8], off: usize, v: u64) {
    buf[off..off + 8].copy_from_slice(&v.to_le_bytes());
}

fn get32(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

// ============================================================ 就地改写
fn rewrite(
    src_bytes: &[u8],
    new_index: &[u8],
    extra: &[u8],
    src_index_off: usize,
    out_path: &str,
) -> Result<(u64, u64, usize), String> {
    let data_pos = align(src_index_off, ALIGN);
    let mut body: Vec<u8> = Vec::with_capacity(data_pos + extra.len() + new_index.len());
    body.extend_from_slice(&src_bytes[..src_index_off]);
    body.resize(data_pos, 0);
    let data_off = (data_pos - HEADER_SIZE) as u64;
    body.extend_from_slice(extra);

    let index_off = align(body.len(), ALIGN);
    body.resize(index_off, 0);
    body.extend_from_slice(&xor_cycle(new_index, &pack_key(false)));

    put32(&mut body, 4, new_index.len() as u32);
    put64(&mut body, 0x10, index_off as u64);
    body[0x2C] |= 2;

    std::fs::write(out_path, &body)
        .map_err(|e| t!("写入失败: {}", "failed to write: {}", e).to_string())?;
    Ok((data_off, index_off as u64, body.len()))
}

pub fn cmd_replace(
    src_pack: &str,
    inner: &str,
    local: &str,
    out_path: &str,
) -> Result<(), String> {
    let k = Kanobi::open(src_pack)?;
    let e = k
        .find(inner)
        .ok_or_else(|| t!("包内找不到: {}", "not found in pack: {}", inner).to_string())?
        .clone();
    let blob = std::fs::read(local).map_err(|e| {
        t!("读取失败 {}: {}", "failed to read {}: {}", local, e).to_string()
    })?;

    let mut idx = k.index.clone();
    let off = k.entry_off as usize + e.index * ENTRY_SIZE;
    let data_off = (align(k.index_off as usize, ALIGN) - HEADER_SIZE) as u64;
    let (key, ks) = make_file_key(&e.parts, blob.len() as u64);
    let enc = if k.no_crypt {
        blob.clone()
    } else {
        xor_cycle(&blob, &key)
    };

    put64(&mut idx, off + 40, data_off);
    put64(&mut idx, off + 48, blob.len() as u64);
    put64(&mut idx, off + 56, NO_COMPRESS);
    put64(&mut idx, off + 64, NO_COMPRESS);

    say(t!("替换 {}", "Replacing {}", k.full_path(&e)));
    say(t!(
        "  {} 字节  密钥串 {}  相位 {}",
        "  {} bytes  key {}  phase {}",
        blob.len(),
        ks,
        blob.len() % 7
    ));
    let (d, i, size) = rewrite(&k.data, &idx, &enc, k.index_off as usize, out_path)?;
    say(t!(
        "  数据 0x{:X}  索引 0x{:X}  大小 {}",
        "  data 0x{:X}  index 0x{:X}  size {}",
        d,
        i,
        size
    ));
    Ok(())
}

pub fn cmd_add(
    src_pack: &str,
    inner_dir: &str,
    local: &str,
    inner_name: &str,
    out_path: &str,
) -> Result<(), String> {
    let k = Kanobi::open(src_pack)?;
    let blob = std::fs::read(local).map_err(|e| {
        t!("读取失败 {}: {}", "failed to read {}: {}", local, e).to_string()
    })?;

    let want: Vec<String> = inner_dir
        .replace('/', "\\")
        .split('\\')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_uppercase())
        .collect();

    let dir_e = k
        .entries
        .iter()
        .find(|e| {
            e.flags == FLAG_DIR
                && e.parts
                    .iter()
                    .map(|p| p.to_ascii_uppercase())
                    .collect::<Vec<_>>()
                    == want
        })
        .ok_or_else(|| {
            t!(
                "目标目录不存在: {}",
                "target directory not found: {}",
                inner_dir
            )
            .to_string()
        })?
        .clone();

    for e in k.files() {
        if e.name.to_ascii_uppercase() == inner_name.to_ascii_uppercase() {
            let parent: Vec<String> = e.parts[..e.parts.len().saturating_sub(1)]
                .iter()
                .map(|p| p.to_ascii_uppercase())
                .collect();
            if parent == want {
                return Err(t!(
                    "该目录下已存在同名文件: {}",
                    "a file with the same name already exists: {}",
                    inner_name
                )
                .to_string());
            }
        }
    }

    let node_id = (dir_e.data_off / DIRNODE_SIZE as u64) as usize;
    let node = *k.dirs.get(node_id).ok_or_else(|| {
        t!(
            "找不到目录节点 {}",
            "directory node {} not found",
            node_id
        )
        .to_string()
    })?;
    let insert_byte = ((node.first_child / ENTRY_SIZE as u64) as usize + node.n as usize)
        * ENTRY_SIZE;

    let nb = name_block(inner_name);
    let old_entry_off = k.entry_off as usize;
    let old_dir_off = k.dir_off as usize;

    // 模板条目：优先取同目录已有文件
    let start = (node.first_child / ENTRY_SIZE as u64) as usize;
    let mut tmpl_idx: Option<usize> = None;
    for i in start..start + node.n as usize {
        if i < k.entries.len() && k.entries[i].flags == FLAG_FILE {
            tmpl_idx = Some(k.entries[i].index);
            break;
        }
    }
    let tmpl_idx = tmpl_idx.unwrap_or_else(|| k.files().next().map(|e| e.index).unwrap_or(0));

    let mut dw = [0u32; 18];
    let toff = old_entry_off + tmpl_idx * ENTRY_SIZE;
    for (j, slot) in dw.iter_mut().enumerate() {
        *slot = get32(&k.index, toff + j * 4);
    }

    let data_off = (align(k.index_off as usize, ALIGN) - HEADER_SIZE) as u64;
    let parts: Vec<String> = want
        .iter()
        .cloned()
        .chain(std::iter::once(inner_name.to_ascii_uppercase()))
        .collect();
    let (key, ks) = make_file_key(&parts, blob.len() as u64);
    let enc = if k.no_crypt {
        blob.clone()
    } else {
        xor_cycle(&blob, &key)
    };

    dw[0] = old_entry_off as u32;
    for slot in dw.iter_mut().take(10).skip(1) {
        *slot = 0;
    }
    dw[2] = FLAG_FILE;
    dw[10] = data_off as u32;
    dw[11] = (data_off >> 32) as u32;
    dw[12] = blob.len() as u32;
    dw[13] = ((blob.len() as u64) >> 32) as u32;
    dw[14] = NO_COMPRESS as u32;
    dw[15] = (NO_COMPRESS >> 32) as u32;
    dw[16] = NO_COMPRESS as u32;
    dw[17] = (NO_COMPRESS >> 32) as u32;

    let mut entry_bytes = Vec::with_capacity(ENTRY_SIZE);
    for v in dw.iter() {
        entry_bytes.extend_from_slice(&v.to_le_bytes());
    }

    let mut name_area = k.index[..old_entry_off].to_vec();
    name_area.extend_from_slice(&nb);
    let mut ent = k.index[old_entry_off..old_dir_off].to_vec();
    ent.splice(insert_byte..insert_byte, entry_bytes);
    let mut nodes = k.index[old_dir_off..].to_vec();

    let mut fixed = 0usize;
    let count = nodes.len() / DIRNODE_SIZE;
    for i in 0..count {
        let o = i * DIRNODE_SIZE;
        let mut so = u64::from_le_bytes(nodes[o..o + 8].try_into().unwrap());
        let par = u64::from_le_bytes(nodes[o + 8..o + 16].try_into().unwrap());
        let mut nn = u32::from_le_bytes(nodes[o + 16..o + 20].try_into().unwrap());
        let mid = u32::from_le_bytes(nodes[o + 20..o + 24].try_into().unwrap());
        let mut fc = u64::from_le_bytes(nodes[o + 24..o + 32].try_into().unwrap());
        if so >= insert_byte as u64 {
            so += ENTRY_SIZE as u64;
            fixed += 1;
        }
        if fc >= insert_byte as u64 {
            fc += ENTRY_SIZE as u64;
        }
        if i == node_id {
            nn += 1;
        }
        nodes[o..o + 8].copy_from_slice(&so.to_le_bytes());
        nodes[o + 8..o + 16].copy_from_slice(&par.to_le_bytes());
        nodes[o + 16..o + 20].copy_from_slice(&nn.to_le_bytes());
        nodes[o + 20..o + 24].copy_from_slice(&mid.to_le_bytes());
        nodes[o + 24..o + 32].copy_from_slice(&fc.to_le_bytes());
    }

    let mut new_index = Vec::with_capacity(name_area.len() + ent.len() + nodes.len());
    new_index.extend_from_slice(&name_area);
    new_index.extend_from_slice(&ent);
    new_index.extend_from_slice(&nodes);

    let new_entry_off = old_entry_off + nb.len();
    let new_dir_off = old_dir_off + nb.len() + ENTRY_SIZE;

    say(t!(
        "新增 {}\\{}",
        "Adding {}\\{}",
        k.full_path(&dir_e),
        inner_name
    ));
    say(t!(
        "  {} 字节  密钥串 {}  相位 {}",
        "  {} bytes  key {}  phase {}",
        blob.len(),
        ks,
        blob.len() % 7
    ));
    say(t!(
        "  条目表 0x{:X}->0x{:X}  目录表 0x{:X}->0x{:X}  位移节点 {}",
        "  entry table 0x{:X}->0x{:X}  dir table 0x{:X}->0x{:X}  shifted nodes {}",
        old_entry_off,
        new_entry_off,
        old_dir_off,
        new_dir_off,
        fixed
    ));

    let (d, i, size) = rewrite(&k.data, &new_index, &enc, k.index_off as usize, out_path)?;
    // 回填条目表 / 目录表偏移
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .open(out_path)
        .map_err(|e| t!("打开输出失败: {}", "failed to open output: {}", e).to_string())?;
    use std::io::{Seek, SeekFrom, Write};
    f.seek(SeekFrom::Start(0x18)).map_err(|e| e.to_string())?;
    f.write_all(&(new_entry_off as u32).to_le_bytes())
        .map_err(|e| e.to_string())?;
    f.seek(SeekFrom::Start(0x20)).map_err(|e| e.to_string())?;
    f.write_all(&(new_dir_off as u32).to_le_bytes())
        .map_err(|e| e.to_string())?;
    drop(f);
    say(t!(
        "  数据 0x{:X}  索引 0x{:X}  大小 {}",
        "  data 0x{:X}  index 0x{:X}  size {}",
        d,
        i,
        size
    ));
    Ok(())
}

// ============================================================ 从目录打包
struct Node {
    name: String,
    path: String,
    is_dir: bool,
    children: Vec<usize>,
    index: usize,
    node_id: usize,
    parent_id: Option<usize>,
    first_child: u64,
    data_off: u64,
    stored: u64,
    size: u64,
    name_off: u32,
}

fn scan_into(arena: &mut Vec<Node>, node_idx: usize, fs_path: &Path, rel: &str) {
    let rd = match std::fs::read_dir(fs_path) {
        Ok(v) => v,
        Err(e) => {
            say(t!(
                "跳过目录 {}: {}",
                "skipped directory {}: {}",
                fs_path.display(),
                e
            ));
            return;
        }
    };
    let mut items: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|x| x.path())).collect();
    items.sort_by_key(|p| {
        p.file_name()
            .map(|s| s.to_string_lossy().to_ascii_uppercase())
            .unwrap_or_default()
    });
    for p in items {
        let name = match p.file_name() {
            Some(n) => n.to_string_lossy().to_string(),
            None => continue,
        };
        let sub = if rel.is_empty() {
            name.clone()
        } else {
            format!("{}\\{}", rel, name)
        };
        let is_dir = p.is_dir();
        let idx = arena.len();
        arena.push(Node {
            name,
            path: sub.clone(),
            is_dir,
            children: Vec::new(),
            index: 0,
            node_id: 0,
            parent_id: None,
            first_child: 0,
            data_off: 0,
            stored: NO_COMPRESS,
            size: 0,
            name_off: 0,
        });
        arena[node_idx].children.push(idx);
        if is_dir {
            scan_into(arena, idx, &p, &sub);
        }
    }
}

pub fn cmd_pack(
    src_dir: &str,
    out_path: &str,
    lzss_ext: &[String],
    no_crypt: bool,
) -> Result<(), String> {
    let mut arena: Vec<Node> = vec![Node {
        name: String::new(),
        path: String::new(),
        is_dir: true,
        children: Vec::new(),
        index: 0,
        node_id: 0,
        parent_id: None,
        first_child: 0,
        data_off: 0,
        stored: NO_COMPRESS,
        size: 0,
        name_off: 0,
    }];
    scan_into(&mut arena, 0, Path::new(src_dir), "");

    // BFS 分配条目序号与节点序号
    let mut order: Vec<usize> = vec![0];
    let mut nodes: Vec<usize> = vec![0];
    let mut queue: VecDeque<usize> = VecDeque::new();
    queue.push_back(0);
    let mut nxt = 1usize;
    let mut nfile = 0usize;
    while let Some(d) = queue.pop_front() {
        arena[d].first_child = (nxt * ENTRY_SIZE) as u64;
        let children = arena[d].children.clone();
        for ch in children {
            arena[ch].index = nxt;
            nxt += 1;
            order.push(ch);
            arena[ch].parent_id = Some(arena[d].node_id);
            if arena[ch].is_dir {
                arena[ch].node_id = nodes.len();
                nodes.push(ch);
                queue.push_back(ch);
            } else {
                nfile += 1;
            }
        }
    }
    say(t!(
        "条目 {}（目录 {}，文件 {}）",
        "Entries {} (dirs {}, files {})",
        order.len(),
        nodes.len(),
        nfile
    ));

    let key_pack = pack_key(no_crypt);
    let tmp = format!("{}.tmp", out_path);
    let mut body: Vec<u8> = Vec::new();
    body.resize(HEADER_SIZE, 0);

    let mut done = 0usize;
    say(t!(
        "打包 {} -> {}（共 {} 个文件）",
        "Packing {} -> {} ({} files)",
        src_dir,
        out_path,
        nfile
    ));
    for &ni in order.iter() {
        if arena[ni].is_dir {
            continue;
        }
        done += 1;
        let rel = arena[ni].path.clone();
        prog_begin(done, nfile, t!("打包", "pack"), &rel);
        let full = Path::new(src_dir).join(rel.replace('\\', std::path::MAIN_SEPARATOR_STR));
        let data = std::fs::read(&full).map_err(|e| {
            t!("读取 {} 失败: {}", "failed to read {}: {}", rel, e).to_string()
        })?;
        let ext = std::path::Path::new(&arena[ni].name)
            .extension()
            .map(|s| format!(".{}", s.to_string_lossy().to_ascii_lowercase()))
            .unwrap_or_default();
        let use_lzss = lzss_ext.iter().any(|x| *x == ext);
        let blob = if use_lzss {
            let w = lzss::wrap(&data);
            arena[ni].stored = w.len() as u64;
            w
        } else {
            arena[ni].stored = NO_COMPRESS;
            data.clone()
        };
        arena[ni].data_off = (body.len() - HEADER_SIZE) as u64;
        let parts: Vec<String> = arena[ni].path.split('\\').map(|s| s.to_string()).collect();
        let (key, _) = make_file_key(&parts, data.len() as u64);
        let enc = if no_crypt {
            blob.clone()
        } else {
            xor_cycle(&blob, &key)
        };
        body.extend_from_slice(&enc);
        arena[ni].size = data.len() as u64;
        if arena[ni].stored == NO_COMPRESS {
            prog_end(true, &t!("{} 字节", "{} bytes", data.len()));
        } else {
            prog_end(
                true,
                &t!(
                    "{} -> {} 字节（LZSS）",
                    "{} -> {} bytes (LZSS)",
                    data.len(),
                    arena[ni].stored
                ),
            );
        }
    }

    let index_off = body.len();

    // 名称区
    let mut name_area: Vec<u8> = Vec::new();
    for &ni in order.iter() {
        arena[ni].name_off = name_area.len() as u32;
        if ni == 0 {
            name_area.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            name_area.extend_from_slice(&name_block(&arena[ni].name));
        }
    }
    let entry_off = name_area.len();

    // 条目表
    let ft: u64 = {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        now.saturating_add(11644473600).saturating_mul(10_000_000)
    };
    let mut ent: Vec<u8> = Vec::with_capacity(order.len() * ENTRY_SIZE);
    for &ni in order.iter() {
        let (flags, data_off, raw, stored, chunk) = if ni == 0 {
            (FLAG_ROOT, 0u64, 0u64, NO_COMPRESS, 0u64)
        } else if arena[ni].is_dir {
            (
                FLAG_DIR,
                arena[ni].node_id as u64 * DIRNODE_SIZE as u64,
                0,
                NO_COMPRESS,
                NO_COMPRESS,
            )
        } else {
            (
                FLAG_FILE,
                arena[ni].data_off,
                arena[ni].size,
                arena[ni].stored,
                NO_COMPRESS,
            )
        };
        let mut dw = [0u32; 18];
        dw[0] = arena[ni].name_off;
        dw[2] = flags;
        for b in [4usize, 6, 8] {
            dw[b] = ft as u32;
            dw[b + 1] = (ft >> 32) as u32;
        }
        dw[10] = data_off as u32;
        dw[11] = (data_off >> 32) as u32;
        dw[12] = raw as u32;
        dw[13] = (raw >> 32) as u32;
        dw[14] = stored as u32;
        dw[15] = (stored >> 32) as u32;
        dw[16] = chunk as u32;
        dw[17] = (chunk >> 32) as u32;
        for v in dw.iter() {
            ent.extend_from_slice(&v.to_le_bytes());
        }
    }
    let dir_off = entry_off + ent.len();

    // 目录节点表
    let mut nd: Vec<u8> = Vec::with_capacity(nodes.len() * DIRNODE_SIZE);
    for &ni in nodes.iter() {
        let parent = match arena[ni].parent_id {
            Some(p) => (p * DIRNODE_SIZE) as u64,
            None => NO_COMPRESS,
        };
        nd.extend_from_slice(&((arena[ni].index * ENTRY_SIZE) as u64).to_le_bytes());
        nd.extend_from_slice(&parent.to_le_bytes());
        nd.extend_from_slice(&(arena[ni].children.len() as u32).to_le_bytes());
        nd.extend_from_slice(&0u32.to_le_bytes());
        nd.extend_from_slice(&arena[ni].first_child.to_le_bytes());
    }

    let mut index: Vec<u8> = Vec::with_capacity(name_area.len() + ent.len() + nd.len());
    index.extend_from_slice(&name_area);
    index.extend_from_slice(&ent);
    index.extend_from_slice(&nd);
    let enc_index = if no_crypt {
        index.clone()
    } else {
        xor_cycle(&index, &key_pack)
    };
    body.extend_from_slice(&enc_index);

    // 头部
    body[0] = b'D';
    body[1] = b'X';
    put32(&mut body, 2, 8);
    put32(&mut body, 4, index.len() as u32);
    put32(&mut body, 8, HEADER_SIZE as u32);
    put64(&mut body, 0x10, index_off as u64);
    put32(&mut body, 0x18, entry_off as u32);
    put32(&mut body, 0x20, dir_off as u32);
    put32(&mut body, 0x28, CODEPAGE);
    body[0x2C] = 0x02 | if no_crypt { 0x01 } else { 0x00 };
    body[0x30] = BLOCK_EXP;

    std::fs::write(&tmp, &body)
        .map_err(|e| t!("写入失败: {}", "failed to write: {}", e).to_string())?;
    std::fs::rename(&tmp, out_path)
        .map_err(|e| t!("重命名失败: {}", "failed to rename: {}", e).to_string())?;
    say(t!(
        "已写出 {} ({:.2} MB)",
        "Wrote {} ({:.2} MB)",
        out_path,
        body.len() as f64 / 1048576.0
    ));
    Ok(())
}
