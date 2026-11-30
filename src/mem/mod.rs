//! 调试工具的目标探测层：找进程、读指纹、校验代码、读写标志。
//!
//! 非 Windows 平台编译为空壳，调用时返回错误。

pub mod features;
pub mod offsets;

#[cfg(windows)]
pub mod win32;

use offsets::{rva, Check, GameBuild, Patch, SUPPORTED};

pub const PROC_NAME: &str = "rabiribi.exe";

/// 一次探测的结果
pub struct Probe {
    pub pid: u32,
    pub base: usize,
    pub size: usize,
    pub exe_path: String,
    pub title: Option<String>,
    pub version: Option<(u32, u32, u32)>,
    pub timestamp: Option<u32>,
    pub size_of_image: Option<u32>,
    pub buildid: Option<u32>,
    pub check_results: Vec<CheckResult>,
}

pub struct CheckResult {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

impl Probe {
    pub fn build(&self) -> Option<&'static GameBuild> {
        match (self.timestamp, self.size_of_image) {
            (Some(ts), Some(soi)) => offsets::find_by(self.version, ts, soi),
            _ => None,
        }
    }

    pub fn checks_ok(&self) -> bool {
        !self.check_results.is_empty() && self.check_results.iter().all(|c| c.ok)
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::mem::win32;

    fn parse_version(title: &str) -> Option<(u32, u32, u32)> {
        let bytes: Vec<char> = title.chars().collect();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == 'v' || bytes[i] == 'V' {
                let mut j = i + 1;
                let mut nums = [0u32; 3];
                let mut got = 0usize;
                while got < 3 {
                    while j < bytes.len() && bytes[j].is_whitespace() {
                        j += 1;
                    }
                    let start = j;
                    let mut v: u32 = 0;
                    while j < bytes.len() && bytes[j].is_ascii_digit() {
                        v = v.saturating_mul(10).saturating_add(
                            bytes[j] as u32 - '0' as u32);
                        j += 1;
                    }
                    if j == start {
                        break;
                    }
                    nums[got] = v;
                    got += 1;
                    while j < bytes.len() && bytes[j].is_whitespace() {
                        j += 1;
                    }
                    if j < bytes.len() && bytes[j] == '.' {
                        j += 1;
                    } else {
                        break;
                    }
                }
                if got == 3 {
                    return Some((nums[0], nums[1], nums[2]));
                }
            }
            i += 1;
        }
        None
    }

    /// <库>/steamapps/common/<游戏>/x.exe -> <库>/steamapps/appmanifest_400910.acf
    fn steam_buildid(exe: &str) -> Option<u32> {
        let p = std::path::Path::new(exe);
        let lib = p.parent()?.parent()?.parent()?;
        let acf = lib.join("appmanifest_400910.acf");
        let txt = std::fs::read_to_string(acf).ok()?;
        for line in txt.lines() {
            let t = line.trim();
            if t.starts_with("\"buildid\"") {
                let q: Vec<&str> = t.split('"').collect();
                if q.len() >= 4 {
                    return q[3].parse().ok();
                }
            }
        }
        None
    }

    pub fn probe() -> Result<Probe, String> {
        let (pid, title) = win32::find_target()
            .ok_or_else(|| crate::t!("游戏没有在运行", "the game is not running").to_string())?;

        let (base, size, exe_path) = win32::module_of(pid, PROC_NAME).ok_or_else(|| {
            crate::t!(
                "无法枚举进程模块（可能需要管理员权限）",
                "cannot enumerate modules (administrator rights may be required)"
            )
            .to_string()
        })?;

        let proc_ = win32::Process::open(pid)
            .map_err(|e| format!("OpenProcess failed: {}", e))?;

        // PE 头
        let mut timestamp = None;
        let mut size_of_image = None;
        if let Some(b) = proc_.read(base + 0x3C, 4) {
            let e_lfanew = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
            if e_lfanew > 0 && e_lfanew < 0x1000 {
                let fh = base + e_lfanew + 4;
                if let Some(t) = proc_.read_u32(fh + 4) {
                    timestamp = Some(t);
                }
                if let Some(s) = proc_.read_u32(fh + 20 + 56) {
                    size_of_image = Some(s);
                }
            }
        }
        let version = title.as_deref().and_then(parse_version);
        let buildid = steam_buildid(&exe_path);

        // 代码校验：用已知构建的 checks（若指纹能对上），否则用默认集
        let known = match (timestamp, size_of_image) {
            (Some(ts), Some(soi)) => offsets::find_by(version, ts, soi),
            _ => None,
        };
        let checks: &[Check] = match known {
            Some(b) => b.checks,
            None => SUPPORTED[0].checks,
        };

        let mut results = Vec::new();
        for (i, chk) in checks.iter().enumerate() {
            match chk {
                Check::Bytes { at, expect, alt } => {
                    let addr = base + rva(*at);
                    let got = proc_.read(addr, expect.len());
                    let ok = got.as_deref() == Some(*expect)
                        || alt.map(|a| got.as_deref() == Some(a)).unwrap_or(false);
                    results.push(CheckResult {
                        name: format!("bytes#{}", i),
                        ok,
                        detail: match got {
                            Some(g) => format!(
                                "0x{:08X} expect {} got {}",
                                addr,
                                hex(expect),
                                hex(&g)
                            ),
                            None => format!("0x{:08X} read failed", addr),
                        },
                    });
                }
                Check::Reloc { at, opcode, operand_at, rva: want } => {
                    let addr = base + rva(*at);
                    let op = proc_.read(addr, opcode.len());
                    let op_ok = op.as_deref() == Some(*opcode);
                    let disp_addr = base + rva(*operand_at);
                    let disp = proc_.read_u32(disp_addr);
                    let rva_got = disp.map(|d| d as i64 - base as i64);
                    let ok = op_ok && rva_got == Some(*want as i64);
                    results.push(CheckResult {
                        name: format!("reloc#{}", i),
                        ok,
                        detail: format!(
                            "0x{:08X} opcode {} operand_rva {} (want 0x{:X})",
                            addr,
                            op.as_deref().map(hex).unwrap_or_else(|| "?".into()),
                            rva_got
                                .map(|v| format!("0x{:X}", v))
                                .unwrap_or_else(|| "?".into()),
                            want
                        ),
                    });
                }
            }
        }

        Ok(Probe {
            pid,
            base,
            size,
            exe_path,
            title,
            version,
            timestamp,
            size_of_image,
            buildid,
            check_results: results,
        })
    }

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{:02X}", x)).collect()
    }

    /// 设置某个标志
    pub fn set_flag(name: &str, value: bool) -> Result<bool, String> {
        let f = features::by_name(name)
            .ok_or_else(|| format!("unknown flag: {}", name))?;
        let pid = win32::find_target().map(|(p, _)| p)
            .ok_or_else(|| crate::t!("游戏没有在运行", "the game is not running").to_string())?;
        let (base, _, _) = win32::module_of(pid, PROC_NAME)
            .ok_or_else(|| "cannot enumerate modules".to_string())?;
        let proc_ = win32::Process::open(pid).map_err(|e| format!("OpenProcess: {}", e))?;
        let addr = base + rva(f.ida);
        if !proc_.write(addr, &[value as u8]) {
            return Err(format!("write failed at 0x{:08X}", addr));
        }
        Ok(proc_.read_u8(addr) == Some(value as u8))
    }

    pub fn read_flags() -> Result<Vec<(&'static str, Option<u8>)>, String> {
        let pid = win32::find_target().map(|(p, _)| p)
            .ok_or_else(|| crate::t!("游戏没有在运行", "the game is not running").to_string())?;
        let (base, _, _) = win32::module_of(pid, PROC_NAME)
            .ok_or_else(|| "cannot enumerate modules".to_string())?;
        let proc_ = win32::Process::open(pid).map_err(|e| format!("OpenProcess: {}", e))?;
        Ok(features::FLAGS
            .iter()
            .map(|f| (f.name, proc_.read_u8(base + rva(f.ida))))
            .collect())
    }

    /// 应用页签补丁，返回每一项的执行结果
    pub fn apply_tab(on: bool) -> Result<Vec<(&'static str, bool, String)>, String> {
        let pid = win32::find_target().map(|(p, _)| p)
            .ok_or_else(|| crate::t!("游戏没有在运行", "the game is not running").to_string())?;
        let (base, _, _) = win32::module_of(pid, PROC_NAME)
            .ok_or_else(|| "cannot enumerate modules".to_string())?;
        let proc_ = win32::Process::open(pid).map_err(|e| format!("OpenProcess: {}", e))?;

        let mut out = Vec::new();
        for p in offsets::TAB_PATCHES.iter() {
            let want: &Patch = p;
            let addr = base + rva(want.at);
            let target = if on { want.after } else { want.before };
            let cur = proc_.read(addr, want.len());
            if cur.as_deref() == Some(target) {
                out.push(("patch", true, format!("0x{:08X} already set", addr)));
                continue;
            }
            let ok = proc_.write_code(addr, target);
            let now = proc_.read(addr, want.len());
            let good = ok && now.as_deref() == Some(target);
            out.push((
                "patch",
                good,
                format!(
                    "0x{:08X} -> {}",
                    addr,
                    now.as_deref().map(hex).unwrap_or_else(|| "?".into())
                ),
            ));
        }
        Ok(out)
    }

    pub fn tab_state() -> Result<(Vec<u8>, u16), String> {
        let pid = win32::find_target().map(|(p, _)| p)
            .ok_or_else(|| crate::t!("游戏没有在运行", "the game is not running").to_string())?;
        let (base, _, _) = win32::module_of(pid, PROC_NAME)
            .ok_or_else(|| "cannot enumerate modules".to_string())?;
        let proc_ = win32::Process::open(pid).map_err(|e| format!("OpenProcess: {}", e))?;
        let mask = proc_
            .read(base + rva(0x19E90EC), 10)
            .unwrap_or_default();
        let tab = proc_.read_u16(base + rva(0x1A75C60)).unwrap_or(0);
        Ok((mask, tab))
    }
    /// 检查页签补丁是否已经打在内存里
    pub fn tab_patched() -> Result<(bool, Vec<String>), String> {
        let pid = win32::find_target().map(|(p, _)| p)
            .ok_or_else(|| crate::t!("游戏没有在运行", "the game is not running").to_string())?;
        let (base, _, _) = win32::module_of(pid, PROC_NAME)
            .ok_or_else(|| "cannot enumerate modules".to_string())?;
        let proc_ = win32::Process::open(pid).map_err(|e| format!("OpenProcess: {}", e))?;
        let mut all = true;
        let mut detail = Vec::new();
        for p in offsets::TAB_PATCHES.iter() {
            let addr = base + rva(p.at);
            let cur = proc_.read(addr, p.len());
            let is_patched = cur.as_deref() == Some(p.after);
            let is_orig = cur.as_deref() == Some(p.before);
            all &= is_patched;
            detail.push(format!(
                "0x{:08X} {}",
                addr,
                if is_patched {
                    "patched"
                } else if is_orig {
                    "original"
                } else {
                    "unknown"
                }
            ));
        }
        Ok((all, detail))
    }
}

#[cfg(windows)]
pub use imp::*;

#[cfg(not(windows))]
mod imp_stub {
    use super::*;

    fn unsupported<T>() -> Result<T, String> {
        Err(crate::t!(
            "rabidebug 仅支持 Windows",
            "rabidebug is supported on Windows only"
        )
        .to_string())
    }

    pub fn probe() -> Result<Probe, String> {
        unsupported()
    }
    pub fn set_flag(_n: &str, _v: bool) -> Result<bool, String> {
        unsupported()
    }
    pub fn read_flags() -> Result<Vec<(&'static str, Option<u8>)>, String> {
        unsupported()
    }
    pub fn apply_tab(_on: bool) -> Result<Vec<(&'static str, bool, String)>, String> {
        unsupported()
    }
    pub fn tab_state() -> Result<(Vec<u8>, u16), String> {
        unsupported()
    }
    pub fn tab_patched() -> Result<(bool, Vec<String>), String> {
        unsupported()
    }
}

#[cfg(not(windows))]
pub use imp_stub::*;





