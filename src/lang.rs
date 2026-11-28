//! 语言检测与本地化宏。
//!
//! 只使用各操作系统自身的区域设置接口，不读取环境变量：
//! - Windows：`GetUserDefaultUILanguage`
//! - macOS / Linux / 其他 Unix：`setlocale`
//! - 其他平台：英文

use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Zh,
    En,
}

static LANG: OnceLock<Lang> = OnceLock::new();

pub fn lang() -> Lang {
    *LANG.get_or_init(detect)
}

pub fn is_zh() -> bool {
    lang() == Lang::Zh
}

/// 把区域标识（如 `zh_CN`、`zh-Hans-CN`、`en_US`）映射为语言
fn from_tag(tag: &str) -> Option<Lang> {
    let t = tag.trim();
    if t.is_empty() {
        return None;
    }
    let lower = t.to_ascii_lowercase();
    if lower == "c" || lower == "posix" {
        return None;
    }
    let primary = lower
        .split(|c| c == '_' || c == '-' || c == '.' || c == '@')
        .next()
        .unwrap_or("");
    match primary {
        "zh" => Some(Lang::Zh),
        "" => None,
        _ => Some(Lang::En),
    }
}

// ---------------------------------------------------------------- Windows
#[cfg(windows)]
fn os_locale() -> Option<String> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    let id = unsafe { GetUserDefaultUILanguage() };
    if id == 0 {
        return None;
    }
    // LANGID 低 10 位为主语言 ID，0x04 = 中文
    Some(if id & 0x3FF == 0x04 { "zh" } else { "en" }.to_string())
}

// ---------------------------------------------------------------- Unix
#[cfg(unix)]
fn posix_locale(category: i32) -> Option<String> {
    use std::ffi::{c_char, CStr, CString};
    extern "C" {
        fn setlocale(category: i32, locale: *const c_char) -> *mut c_char;
    }
    let empty = CString::new("").ok()?;
    let p = unsafe { setlocale(category, empty.as_ptr()) };
    if p.is_null() {
        return None;
    }
    Some(unsafe { CStr::from_ptr(p) }.to_string_lossy().to_string())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn os_locale() -> Option<String> {
    // glibc / musl：LC_ALL = 6
    posix_locale(6)
}

#[cfg(target_os = "macos")]
fn os_locale() -> Option<String> {
    // BSD / macOS：LC_ALL = 0
    posix_locale(0)
}

// ---------------------------------------------------------------- 其他
#[cfg(not(any(windows, unix)))]
fn os_locale() -> Option<String> {
    None
}

fn detect() -> Lang {
    os_locale()
        .as_deref()
        .and_then(from_tag)
        .unwrap_or(Lang::En)
}

/// 二选一取文案：`t!("中文", "English")`
/// 带格式参数：`t!("共 {} 个", "{} total", n)`
#[macro_export]
macro_rules! t {
    ($zh:expr, $en:expr) => {
        if $crate::lang::is_zh() {
            $zh
        } else {
            $en
        }
    };
    ($zh:expr, $en:expr, $($arg:tt)*) => {
        if $crate::lang::is_zh() {
            format!($zh, $($arg)*)
        } else {
            format!($en, $($arg)*)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_mapping() {
        assert_eq!(from_tag("zh_CN.UTF-8"), Some(Lang::Zh));
        assert_eq!(from_tag("zh-Hans-CN"), Some(Lang::Zh));
        assert_eq!(from_tag("zh"), Some(Lang::Zh));
        assert_eq!(from_tag("en_US.UTF-8"), Some(Lang::En));
        assert_eq!(from_tag("de_DE"), Some(Lang::En));
        assert_eq!(from_tag("C"), None);
        assert_eq!(from_tag("POSIX"), None);
        assert_eq!(from_tag(""), None);
    }
}
