//! rabidebug —— Rabi-Ribi 运行时调试开关
//!
//! 所有操作只改运行中的进程内存，不动 exe 文件，关掉游戏即完全复原。

#[path = "../lang.rs"]
mod lang;

#[path = "../mem/mod.rs"]
mod mem;

use mem::{features, offsets};
use std::process::ExitCode;

const HELP: &str = "\
rabidebug —— Rabi-Ribi 运行时调试开关

用法:
  rabidebug fingerprint        只读探测：版本、指纹、代码校验（不写内存）
  rabidebug status             查看所有开关当前状态
  rabidebug list               列出可用开关
  rabidebug on  <名字> [...]   打开
  rabidebug off <名字> [...]   关闭
  rabidebug toggle <名字> [...] 反转
  rabidebug on  all            打开常用显示开关
  rabidebug off all            全部关闭
  rabidebug on  tab            解锁「除错选项」页签并启用页内全部项目
  rabidebug off tab            还原页签补丁

选项:
  -h, --help    显示本帮助

说明:
  * 只改进程内存，不改 exe 文件；关掉游戏即完全复原。
  * 写入前会校验版本指纹与代码字节，对不上就中止，不会写错地方。
  * tab 补丁需要游戏重启后重新应用。
";

fn cmd_fingerprint() -> Result<(), String> {
    let p = mem::probe()?;

    println!("{}", t!("游戏进程    pid {}", "Process     pid {}", p.pid));
    println!("{}", t!("窗口标题    {}", "Window      {}",
                     p.title.clone().unwrap_or_else(|| "<none>".into())));
    match p.version {
        Some((a, b, c)) => println!("{}", t!("版本解析    v{}.{}.{}", "Version     v{}.{}.{}", a, b, c)),
        None => println!("{}", t!("版本解析    失败", "Version     parse failed")),
    }
    match p.buildid {
        Some(b) => println!("{}", t!("Steam       buildid {}", "Steam       buildid {}", b)),
        None => println!("{}", t!("Steam       未知", "Steam       unknown")),
    }
    println!();
    println!("{}", t!("模块基址    0x{:X}", "Base        0x{:X}", p.base));
    println!("{}", t!("模块大小    0x{:X}", "Size        0x{:X}", p.size));
    println!("{}", t!("可执行文件  {}", "Executable  {}", p.exe_path));
    match p.timestamp {
        Some(v) => println!("{}", t!("TimeDateStamp  0x{:08X}", "TimeDateStamp  0x{:08X}", v)),
        None => println!("{}", t!("TimeDateStamp  读取失败", "TimeDateStamp  read failed")),
    }
    match p.size_of_image {
        Some(v) => println!("{}", t!("SizeOfImage    0x{:08X}", "SizeOfImage    0x{:08X}", v)),
        None => println!("{}", t!("SizeOfImage    读取失败", "SizeOfImage    read failed")),
    }

    let known = p.build();
    println!();
    match known {
        Some(b) => println!(
            "{}",
            t!("构建匹配    已知构建 v{}.{}.{}",
               "Build       matches known v{}.{}.{}",
               b.version.0, b.version.1, b.version.2)
        ),
        None => println!(
            "{}",
            t!("构建匹配    未在支持列表中", "Build       not in supported list")
        ),
    }

    println!();
    println!("{}", t!("代码校验:", "Code checks:"));
    for (i, c) in p.check_results.iter().enumerate() {
        let kind = if c.name.starts_with("reloc") { "reloc" } else { "bytes" };
        println!(
            "  {} [{}#{}] {}",
            if c.ok { "✓" } else { "✗" },
            kind,
            i,
            c.detail
        );
    }

    println!();
    if p.checks_ok() {
        println!("{}", t!("结论: 代码校验全部通过，偏移表适用于当前构建",
                          "Result: all checks passed, offsets apply to this build"));
        Ok(())
    } else {
        println!("{}", t!("结论: 存在校验失败，当前偏移表不适用，请勿写入",
                          "Result: some checks failed, offsets do not apply; refusing to write"));
        Err(String::new())
    }
}

fn cmd_status() -> Result<(), String> {
    let p = mem::probe()?;
    let (mask, tab) = mem::tab_state().unwrap_or((Vec::new(), 0));
    println!("{}", t!("游戏进程    pid {}", "Process     pid {}", p.pid));
    match (p.version, p.build()) {
        (Some((a, b, c)), Some(bd)) => println!(
            "{}",
            t!("游戏版本    v{}.{}.{}  build {}  ✓",
               "Version     v{}.{}.{}  build {}  ✓", a, b, c, bd.buildid.unwrap_or(0))
        ),
        (Some((a, b, c)), None) => println!(
            "{}",
            t!("游戏版本    v{}.{}.{}  ⚠ 未在支持列表",
               "Version     v{}.{}.{}  ⚠ not supported", a, b, c)
        ),
        _ => println!("{}", t!("游戏版本    未知", "Version     unknown")),
    }
    println!(
        "{}",
        t!("代码校验    {}", "Code checks {}", if p.checks_ok() { "✓ 通过" } else { "✗ 失败" })
    );
    println!();

    let flags = mem::read_flags()?;
    let w = features::FLAGS.iter().map(|f| f.name.len()).max().unwrap_or(10);
    println!("  {:<w$}  {}  {}", t!("开关", "flag"), t!("状态", "state"),
             t!("说明", "description"), w = w);
    println!("  {}", "-".repeat(w + 40));
    for (name, val) in flags {
        let f = features::by_name(name).unwrap();
        let (state, desc) = match val {
            Some(1) => (t!("开", "on"), lang_pick(f.zh, f.en)),
            Some(0) => (t!("关", "off"), lang_pick(f.zh, f.en)),
            _ => (t!("?", "?"), lang_pick(f.zh, f.en)),
        };
        println!("  {:<w$}  {}  {}", name, state, desc, w = w);
    }

    let (tab_on, _tab_detail) = mem::tab_patched().unwrap_or((false, Vec::new()));
    let slot4 = mask.get(4).copied().unwrap_or(1);
    let mask_str: String = mask.iter().map(|b| b.to_string()).collect();
    println!(
        "  {:<w$}  {}  {}",
        "tab",
        if tab_on { t!("已解锁", "unlocked") } else { t!("未解锁", "locked") },
        t!("除错选项页签（掩码[4]={} 当前页签={}）",
           "debug options tab (mask[4]={}, tab={})", slot4, tab),
        w = w
    );
    if !mask.is_empty() {
        println!(
            "  {:<w$}     {} {}",
            "",
            t!("掩码", "mask"),
            mask_str,
            w = w
        );
    }
    Ok(())
}

fn lang_pick(zh: &'static str, en: &'static str) -> &'static str {
    if lang::is_zh() {
        zh
    } else {
        en
    }
}

fn cmd_list() -> Result<(), String> {
    let w = features::FLAGS.iter().map(|f| f.name.len()).max().unwrap_or(10);
    println!("{}", t!("可用开关：", "Available flags:"));
    for f in features::FLAGS {
        println!("  {:<w$}  0x{:08X}  {}", f.name, f.ida,
                 lang_pick(f.zh, f.en), w = w);
    }
    println!("  {:<w$}  {:<10}  {}", "tab", "-",
             t!("解锁「除错选项」页签（一次性补丁）",
               "unlock the debug options tab (one-shot patch)"), w = w);
    Ok(())
}

fn apply_one(mode: &str, name: &str) -> Result<bool, String> {
    if name.eq_ignore_ascii_case("tab") {
        let on = match mode {
            "on" => true,
            "off" => false,
            _ => {
                // toggle：看当前掩码
                let (mask, _) = mem::tab_state()?;
                mask.get(4).copied().unwrap_or(1) != 0
            }
        };
        let res = mem::apply_tab(on)?;
        let mut all = true;
        for (_kind, ok, detail) in res {
            println!("  patch  {}  {}", if ok { "✓" } else { "✗" }, detail);
            all &= ok;
        }
        return Ok(all);
    }

    let f = features::by_name(name).ok_or_else(|| {
        crate::t!("未知开关: {}", "unknown flag: {}", name).to_string()
    })?;
    let value = match mode {
        "on" => true,
        "off" => false,
        _ => {
            let flags = mem::read_flags()?;
            let cur = flags
                .iter()
                .find(|(n, _)| *n == f.name)
                .and_then(|(_, v)| *v)
                .unwrap_or(0);
            cur == 0
        }
    };
    let ok = mem::set_flag(f.name, value)?;
    println!(
        "  {:<14} -> {}   {}",
        f.name,
        if value { t!("开", "on") } else { t!("关", "off") },
        lang_pick(f.zh, f.en)
    );
    Ok(ok)
}

fn cmd_set(mode: &str, names: &[String]) -> Result<(), String> {
    if names.is_empty() {
        return Err(t!("请指定开关名，或 all。用 list 查看可用名字。",
                      "specify a flag name or 'all'; see 'list'")
            .to_string());
    }
    let list: Vec<String> = if names.len() == 1 && names[0].eq_ignore_ascii_case("all") {
        if mode == "off" || mode == "toggle" {
            let mut v: Vec<String> =
                features::FLAGS.iter().map(|f| f.name.to_string()).collect();
            v.push("tab".to_string());
            v
        } else {
            features::ALL_ON.iter().map(|s| s.to_string()).collect()
        }
    } else {
        names.to_vec()
    };

    let p = mem::probe()?;
    if !p.checks_ok() {
        return Err(t!(
            "代码校验失败，已中止，未写入任何内容",
            "code checks failed; aborted without writing"
        )
        .to_string());
    }

    let mut all_ok = true;
    for n in &list {
        match apply_one(mode, n) {
            Ok(ok) => all_ok &= ok,
            Err(e) => {
                println!("  {} -> {}", n, e);
                all_ok = false;
            }
        }
    }
    if all_ok {
        Ok(())
    } else {
        Err(String::new())
    }
}

fn run(argv: Vec<String>) -> Result<(), String> {
    if argv.len() < 2 {
        print!("{}", HELP);
        return Err(String::new());
    }
    if argv[1] == "-h" || argv[1] == "--help" || argv[1] == "help" {
        print!("{}", HELP);
        return Ok(());
    }
    let cmd = argv[1].to_ascii_lowercase();
    let rest: Vec<String> = argv[2..].to_vec();

    match cmd.as_str() {
        "fingerprint" => cmd_fingerprint(),
        "status" => cmd_status(),
        "list" => cmd_list(),
        "on" | "off" | "toggle" => {
            let names: Vec<String> =
                rest.into_iter().filter(|a| !a.starts_with('-')).collect();
            cmd_set(&cmd, &names)
        }
        other => {
            print!("{}", HELP);
            Err(crate::t!("未知命令: {}", "unknown command: {}", other).to_string())
        }
    }
}

fn main() -> ExitCode {
    let _ = &offsets::SUPPORTED;
    let argv: Vec<String> = std::env::args().collect();
    match run(argv) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            if !msg.is_empty() {
                eprintln!("{}", t!("错误: {}", "Error: {}", msg));
            }
            ExitCode::FAILURE
        }
    }
}





