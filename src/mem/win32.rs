//! Win32 底层调用：找目标、读窗口标题、枚举模块、读写内存。
//!
//! 全部手写 FFI，不依赖任何第三方 crate。
//!
//! 说明：进程定位走「按窗口标题反查 PID」，模块枚举走 psapi，
//! 避免依赖 Toolhelp 的进程快照（在部分环境下只能拿到不完整的列表）。

#![cfg(windows)]

use std::ffi::c_void;

type Handle = *mut c_void;
type Bool = i32;
type Dword = u32;

const PROCESS_QUERY_INFORMATION: Dword = 0x0400;
const PROCESS_VM_READ: Dword = 0x0010;
const PROCESS_VM_WRITE: Dword = 0x0020;
const PROCESS_VM_OPERATION: Dword = 0x0008;
const PAGE_EXECUTE_READWRITE: Dword = 0x40;

fn invalid(h: Handle) -> bool {
    h.is_null() || h as isize == -1
}

#[repr(C)]
struct ModuleInfo {
    base: *mut u8,
    size: Dword,
    entry: *mut u8,
}

#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(access: Dword, inherit: Bool, pid: Dword) -> Handle;
    fn ReadProcessMemory(h: Handle, addr: *const u8, buf: *mut u8,
                         size: usize, read: *mut usize) -> Bool;
    fn WriteProcessMemory(h: Handle, addr: *mut u8, buf: *const u8,
                          size: usize, written: *mut usize) -> Bool;
    fn VirtualProtectEx(h: Handle, addr: *mut u8, size: usize,
                        new_prot: Dword, old_prot: *mut Dword) -> Bool;
    fn CloseHandle(h: Handle) -> Bool;
    fn GetLastError() -> Dword;
    fn K32EnumProcesses(pids: *mut Dword, cb: Dword, needed: *mut Dword) -> Bool;
}

#[link(name = "psapi")]
extern "system" {
    fn EnumProcessModules(h: Handle, mods: *mut *mut u8, cb: Dword,
                          needed: *mut Dword) -> Bool;
    fn GetModuleInformation(h: Handle, m: *mut u8, info: *mut ModuleInfo,
                            cb: Dword) -> Bool;
    fn GetModuleFileNameExW(h: Handle, m: *mut u8, buf: *mut u16,
                            n: Dword) -> Dword;
}

#[link(name = "user32")]
extern "system" {
    fn EnumWindows(cb: extern "system" fn(isize, isize) -> Bool, lparam: isize) -> Bool;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut Dword) -> Dword;
    fn GetWindowTextLengthW(hwnd: isize) -> i32;
    fn GetWindowTextW(hwnd: isize, buf: *mut u16, max: i32) -> i32;
}

#[allow(dead_code)]
pub fn last_error() -> u32 {
    unsafe { GetLastError() }
}

extern "system" fn enum_cb(hwnd: isize, lparam: isize) -> Bool {
    unsafe {
        let out = &mut *(lparam as *mut Vec<(isize, String)>);
        let n = GetWindowTextLengthW(hwnd);
        if n > 0 {
            let mut buf = vec![0u16; (n + 1) as usize];
            let got = GetWindowTextW(hwnd, buf.as_mut_ptr(), n + 1);
            if got > 0 {
                let s = String::from_utf16_lossy(&buf[..got as usize]);
                if !s.is_empty() {
                    out.push((hwnd, s));
                }
            }
        }
    }
    1
}

/// 枚举所有顶层窗口
pub fn window_titles_all() -> Vec<(isize, String)> {
    let mut all: Vec<(isize, String)> = Vec::new();
    unsafe {
        EnumWindows(enum_cb, &mut all as *mut _ as isize);
    }
    all
}

pub fn pid_of_window(hwnd: isize) -> u32 {
    unsafe {
        let mut pid: Dword = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        pid
    }
}

/// 标题是否像游戏窗口：必须以 Rabi-Ribi 开头，且带 `vX.Y.Z`
///
/// 只做 `contains("rabi-ribi")` 不够——文件资源管理器停在该游戏目录时，
/// 标题会是 "Rabi-Ribi 和 1 个其他选项卡 - 文件资源管理器"，同样会命中。
fn title_looks_like_game(title: &str) -> bool {
    if !title.to_ascii_lowercase().starts_with("rabi-ribi") {
        return false;
    }
    let c: Vec<char> = title.chars().collect();
    let mut i = 0;
    while i < c.len() {
        if c[i].is_ascii_digit() {
            // 尝试匹配「数字.数字.数字」
            let mut j = i;
            let mut groups = 0;
            loop {
                let start = j;
                while j < c.len() && c[j].is_ascii_digit() {
                    j += 1;
                }
                if j == start {
                    break;
                }
                groups += 1;
                if groups == 3 {
                    return true;
                }
                if j < c.len() && c[j] == '.' {
                    j += 1;
                } else {
                    break;
                }
            }
        }
        i += 1;
    }
    false
}

fn basename_lower(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

/// 找目标进程。返回 (pid, 窗口标题)
///
/// 顺序：
///   1. 标题形态吻合，且进程确实是 rabiribi.exe
///   2. 标题形态吻合但打不开进程（权限不足）时也接受
///   3. 都没有则按进程名枚举兜底
pub fn find_target() -> Option<(u32, Option<String>)> {
    for (hwnd, title) in window_titles_all() {
        if !title_looks_like_game(&title) {
            continue;
        }
        let pid = pid_of_window(hwnd);
        if pid == 0 {
            continue;
        }
        match module_of(pid, "") {
            Some((_, _, path)) => {
                if basename_lower(&path) == "rabiribi.exe" {
                    return Some((pid, Some(title)));
                }
                // 标题像但进程不是游戏（例如资源管理器）→ 继续找
            }
            // 打不开进程时无法确认，退而接受形态吻合的窗口
            None => return Some((pid, Some(title))),
        }
    }
    find_pid_by_name("rabiribi.exe").map(|p| (p, None))
}

/// 用 K32EnumProcesses 列出所有 pid，再逐个比对模块名
pub fn find_pid_by_name(name: &str) -> Option<u32> {
    let mut pids = vec![0u32; 4096];
    let mut needed: Dword = 0;
    unsafe {
        let ok = K32EnumProcesses(
            pids.as_mut_ptr(),
            (pids.len() * 4) as Dword,
            &mut needed,
        );
        if ok == 0 {
            return None;
        }
        pids.truncate((needed as usize) / 4);
    }
    for pid in pids {
        if pid == 0 {
            continue;
        }
        if let Ok(h) = unsafe { open_handle(pid) } {
            let base = h;
            let mut found = false;
            if let Some((_, _, path)) = unsafe { module_of_handle(base) } {
                let fname = std::path::Path::new(&path)
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                found = fname.eq_ignore_ascii_case(name);
            }
            unsafe { CloseHandle(base) };
            if found {
                return Some(pid);
            }
        }
    }
    None
}

unsafe fn open_handle(pid: u32) -> Result<Handle, Dword> {
    let h = OpenProcess(
        PROCESS_QUERY_INFORMATION | PROCESS_VM_READ
            | PROCESS_VM_WRITE | PROCESS_VM_OPERATION,
        0,
        pid,
    );
    if invalid(h) {
        Err(GetLastError())
    } else {
        Ok(h)
    }
}

/// 取第一个模块（主 exe）的 (基址, 大小, 路径)
unsafe fn module_of_handle(h: Handle) -> Option<(usize, usize, String)> {
    let mut mods = vec![std::ptr::null_mut::<u8>(); 256];
    let mut needed: Dword = 0;
    let ok = EnumProcessModules(
        h,
        mods.as_mut_ptr(),
        (mods.len() * std::mem::size_of::<*mut u8>()) as Dword,
        &mut needed,
    );
    if ok == 0 {
        return None;
    }
    let count = (needed as usize) / std::mem::size_of::<*mut u8>();
    if count == 0 {
        return None;
    }
    let m = mods[0];
    let mut info: ModuleInfo = std::mem::zeroed();
    if GetModuleInformation(h, m, &mut info, std::mem::size_of::<ModuleInfo>() as Dword) == 0 {
        return None;
    }
    let mut buf = vec![0u16; 1024];
    let n = GetModuleFileNameExW(h, m, buf.as_mut_ptr(), buf.len() as Dword);
    let path = if n > 0 {
        String::from_utf16_lossy(&buf[..n as usize])
    } else {
        String::new()
    };
    Some((info.base as usize, info.size as usize, path))
}

pub fn module_of(pid: u32, _name: &str) -> Option<(usize, usize, String)> {
    unsafe {
        let h = open_handle(pid).ok()?;
        let r = module_of_handle(h);
        CloseHandle(h);
        r
    }
}

/// 已打开的目标进程
pub struct Process {
    handle: Handle,
}

impl Process {
    pub fn open(pid: u32) -> Result<Self, u32> {
        unsafe { open_handle(pid).map(|handle| Process { handle }) }
    }

    pub fn read(&self, addr: usize, len: usize) -> Option<Vec<u8>> {
        if len == 0 {
            return Some(Vec::new());
        }
        let mut buf = vec![0u8; len];
        let mut got: usize = 0;
        unsafe {
            let ok = ReadProcessMemory(
                self.handle,
                addr as *const u8,
                buf.as_mut_ptr(),
                len,
                &mut got,
            );
            if ok == 0 || got == 0 {
                None
            } else {
                buf.truncate(got);
                Some(buf)
            }
        }
    }

    pub fn read_u8(&self, addr: usize) -> Option<u8> {
        self.read(addr, 1).map(|v| v[0])
    }

    pub fn read_u16(&self, addr: usize) -> Option<u16> {
        self.read(addr, 2).map(|v| u16::from_le_bytes([v[0], v[1]]))
    }

    pub fn read_u32(&self, addr: usize) -> Option<u32> {
        self.read(addr, 4)
            .map(|v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]))
    }

    pub fn write(&self, addr: usize, data: &[u8]) -> bool {
        let mut written: usize = 0;
        unsafe {
            let ok = WriteProcessMemory(
                self.handle,
                addr as *mut u8,
                data.as_ptr(),
                data.len(),
                &mut written,
            );
            ok != 0 && written == data.len()
        }
    }

    /// 写代码段：先改页保护，写完恢复
    pub fn write_code(&self, addr: usize, data: &[u8]) -> bool {
        let mut old: Dword = 0;
        unsafe {
            let ok = VirtualProtectEx(
                self.handle,
                addr as *mut u8,
                data.len(),
                PAGE_EXECUTE_READWRITE,
                &mut old,
            );
            if ok == 0 {
                return false;
            }
            let wrote = self.write(addr, data);
            let mut tmp: Dword = 0;
            VirtualProtectEx(self.handle, addr as *mut u8, data.len(), old, &mut tmp);
            wrote
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.handle);
        }
    }
}







