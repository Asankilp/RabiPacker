//! 通用工具：对齐、名称块、日志输出。
use std::io::Write;

pub const ALIGN: usize = 16;
pub const HEADER_SIZE: usize = 0x40;
pub const BLOCK_EXP: u8 = 10;
pub const CODEPAGE: u32 = 1252;

pub fn align(n: usize, a: usize) -> usize {
    (n + a - 1) / a * a
}

/// 名称块：u16 U（大写部分字数）| u16 S（大写字节和）
///         | 大写 + NUL 补到 4U | 小写 + NUL 补到 4U
pub fn name_block(name: &str) -> Vec<u8> {
    let up: Vec<u8> = name.to_ascii_uppercase().into_bytes();
    let lo: Vec<u8> = name.to_ascii_lowercase().into_bytes();
    let u = (up.len() + 1 + 3) / 4;
    let pad = u * 4;
    let sum: u16 = up.iter().map(|&b| b as u16).sum();
    let mut out = Vec::with_capacity(4 + pad * 2);
    out.extend_from_slice(&(u as u16).to_le_bytes());
    out.extend_from_slice(&sum.to_le_bytes());
    out.extend_from_slice(&up);
    out.resize(4 + pad, 0);
    out.extend_from_slice(&lo);
    out.resize(4 + pad * 2, 0);
    out
}

// ---------------------------------------------------------------- 输出
use std::sync::atomic::{AtomicBool, Ordering};

static QUIET: AtomicBool = AtomicBool::new(false);

pub fn set_quiet(v: bool) {
    QUIET.store(v, Ordering::Relaxed);
}

pub fn is_quiet() -> bool {
    QUIET.load(Ordering::Relaxed)
}

pub fn say(msg: impl AsRef<str>) {
    let _ = writeln!(std::io::stdout(), "{}", msg.as_ref());
    let _ = std::io::stdout().flush();
}

fn out(text: &str) {
    let _ = write!(std::io::stdout(), "{}", text);
    let _ = std::io::stdout().flush();
}

/// 打印"正在做某事"前缀（不换行，立即刷出）
pub fn prog_begin(idx: usize, total: usize, action: &str, name: &str) {
    if is_quiet() {
        return;
    }
    let width = total.to_string().len();
    out(&format!(
        "[{:>width$}/{}] {} {} ...",
        idx,
        total,
        action,
        name,
        width = width
    ));
}

pub fn prog_end(ok: bool, detail: &str) {
    if is_quiet() {
        return;
    }
    let mut tail = if ok {
        crate::t!(" 完成", " done").to_string()
    } else {
        crate::t!(" 失败", " failed").to_string()
    };
    if !detail.is_empty() {
        tail.push_str("  ");
        tail.push_str(detail);
    }
    tail.push('\n');
    out(&tail);
}
