//! RabiPacker —— Rabi-Ribi 资源包（.kanobi）打包 / 解包工具

mod archive;
mod crc;
mod crypt;
mod huffman;
mod lang;
mod lzss;
mod util;
mod validate;
mod writer;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use archive::{Kanobi, NO_COMPRESS};
use lang::is_zh;
use util::{prog_begin, prog_end, say, set_quiet};

const HELP_ZH: &str = "\
RabiPacker —— Rabi-Ribi 资源包打包 / 解包工具

用法:
  rabipacker <命令> [参数] [选项]

命令:
  unpack   <包> [目录]                   解包到 <目录>/<包名>_unpacked（目录默认当前目录）
  pack     <目录> [输出]                 从目录构建资源包
  replace  <包> <内部路径> <本地文件> [输出]  替换包内单个文件
  add      <包> <内部目录> <本地文件> [名称] [输出]  往包里新增文件
  info     <包>                          显示包信息
  list     <包>                          列出包内文件
  test     <包>                          校验包内文件完整性
  read     <包> <内部路径>                导出单个文件
  all      [目录]                        概览目录下所有资源包（默认当前目录）

选项:
  -o, --out <路径>   指定输出（unpack 为目录，其余为输出文件名）
  --lzss <扩展名>    打包时对这些扩展名做压缩，逗号分隔（如 --lzss .wav,.ogg）
  --no-crypt         打包时不加密（调试用）
  --only-ok          解包时只写出通过校验的文件
  -q, --quiet        只输出汇总，不显示逐文件进度
  -h, --help         显示本帮助

示例:
  rabipacker unpack pack.kanobi
  rabipacker pack pack_unpacked -o pack_new.kanobi --lzss .wav
  rabipacker replace pack.kanobi \"GFX\\SYS\\WARNING_SC_A.PNG\" my.png -o pack_mod.kanobi
  rabipacker add pack.kanobi WAV sound.wav MY_SOUND.WAV -o pack_mod.kanobi
  rabipacker test pack.kanobi
";

const HELP_EN: &str = "\
RabiPacker - Rabi-Ribi resource pack packer / unpacker

Usage:
  rabipacker <command> [args] [options]

Commands:
  unpack   <pack> [dir]                     Unpack into <dir>/<pack>_unpacked (dir: current)
  pack     <dir> [output]                   Build a resource pack from a directory
  replace  <pack> <inner path> <file> [output]  Replace one file inside the pack
  add      <pack> <inner dir> <file> [name] [output]  Add a new file to the pack
  info     <pack>                           Show pack information
  list     <pack>                           List files in the pack
  test     <pack>                           Verify integrity of all files
  read     <pack> <inner path>              Extract a single file
  all      [dir]                            Summarize all packs in a directory (default: .)

Options:
  -o, --out <path>    Output path (directory for unpack, file name otherwise)
  --lzss <exts>       Compress these extensions when packing, comma separated
  --no-crypt          Do not encrypt when packing (for debugging)
  --only-ok           Only write files that pass validation (unpack)
  -q, --quiet         Print summary only, no per-file progress
  -h, --help          Show this help

Examples:
  rabipacker unpack pack.kanobi
  rabipacker pack pack_unpacked -o pack_new.kanobi --lzss .wav
  rabipacker replace pack.kanobi \"GFX\\SYS\\WARNING_SC_A.PNG\" my.png -o pack_mod.kanobi
  rabipacker add pack.kanobi WAV sound.wav MY_SOUND.WAV -o pack_mod.kanobi
  rabipacker test pack.kanobi
";

const PACKAGES: [&str; 6] = [
    "pack.kanobi",
    "dlc0.kanobi",
    "dlc1.kanobi",
    "dlc2.kanobi",
    "dlc3.kanobi",
    "dlc4.kanobi",
];

fn help_text() -> &'static str {
    if is_zh() {
        HELP_ZH
    } else {
        HELP_EN
    }
}

struct Opt {
    out: Option<String>,
    lzss: Vec<String>,
    no_crypt: bool,
    only_ok: bool,
    quiet: bool,
    pos: Vec<String>,
}

fn parse_opts(args: &[String]) -> Result<Opt, String> {
    let mut o = Opt {
        out: None,
        lzss: Vec::new(),
        no_crypt: false,
        only_ok: false,
        quiet: false,
        pos: Vec::new(),
    };
    let mut i = 0usize;
    while i < args.len() {
        let a = &args[i];
        if a == "-o" || a == "--out" {
            i += 1;
            if i >= args.len() {
                return Err(t!("-o 需要参数", "-o requires a value").to_string());
            }
            o.out = Some(args[i].clone());
        } else if let Some(v) = a.strip_prefix("--out=") {
            o.out = Some(v.to_string());
        } else if a == "--lzss" || a.starts_with("--lzss=") {
            let val = if let Some(v) = a.strip_prefix("--lzss=") {
                v.to_string()
            } else {
                i += 1;
                if i >= args.len() {
                    return Err(
                        t!("--lzss 需要参数", "--lzss requires a value").to_string()
                    );
                }
                args[i].clone()
            };
            for e in val.split(',') {
                let e = e.trim().to_ascii_lowercase();
                if e.is_empty() {
                    continue;
                }
                o.lzss
                    .push(if e.starts_with('.') { e } else { format!(".{}", e) });
            }
        } else if let Some(v) = a.strip_prefix("--lzss") {
            for e in v.split(',') {
                let e = e.trim().to_ascii_lowercase();
                if !e.is_empty() {
                    o.lzss
                        .push(if e.starts_with('.') { e } else { format!(".{}", e) });
                }
            }
        } else if a == "--no-crypt" {
            o.no_crypt = true;
        } else if a == "--only-ok" {
            o.only_ok = true;
        } else if a == "-q" || a == "--quiet" {
            o.quiet = true;
        } else if a.starts_with('-') && a != "-" {
            return Err(t!("未知选项: {}", "Unknown option: {}", a).to_string());
        } else {
            o.pos.push(a.clone());
        }
        i += 1;
    }
    Ok(o)
}

fn pack_stem(pack: &str) -> String {
    let base = Path::new(pack)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "pack".to_string());
    if base.to_ascii_lowercase().ends_with(".kanobi") {
        base[..base.len() - 7].to_string()
    } else {
        base
    }
}

/// 输出目录 = <指定目录>/<包名>_unpacked；未指定时用当前目录。
/// 若指定目录本身已以 `_unpacked` 结尾，则直接使用，不再套一层。
fn resolve_outdir(pack: &str, given: Option<String>) -> String {
    let name = format!("{}_unpacked", pack_stem(pack));
    match given {
        None => name,
        Some(d) => {
            let trimmed = d.trim_end_matches(['\\', '/']);
            if trimmed.to_ascii_lowercase().ends_with("_unpacked") {
                d
            } else {
                Path::new(&d)
                    .join(&name)
                    .to_string_lossy()
                    .to_string()
            }
        }
    }
}

fn cmd_unpack(pack: &str, outdir: Option<String>, only_ok: bool) -> Result<(), String> {
    let k = Kanobi::open(pack)?;
    let outdir = resolve_outdir(pack, outdir);
    std::fs::create_dir_all(&outdir).map_err(|e| {
        t!(
            "无法创建输出目录 {}: {}（可用 -o 指定有写权限的目录）",
            "cannot create output directory {}: {} (use -o to pick a writable directory)",
            outdir,
            e
        )
        .to_string()
    })?;
    let files: Vec<&archive::Entry> = k.files().collect();
    let total = files.len();
    say(t!(
        "解包 {} -> {}（共 {} 个文件）",
        "Unpacking {} -> {} ({} files)",
        k.name,
        outdir,
        total
    ));
    let mut n = 0usize;
    let mut ok = 0usize;
    let mut skip = 0usize;
    let mut failed: Vec<(String, usize, u64)> = Vec::new();
    for (i, e) in files.iter().enumerate() {
        let path = k.full_path(e);
        prog_begin(i + 1, total, t!("解包", "unpack"), &path);
        let d = k.read_entry(e);
        let good = validate::is_complete(&d, &e.name);
        if only_ok && !good {
            skip += 1;
            prog_end(false, t!("校验未通过，跳过", "validation failed, skipped"));
            continue;
        }
        let rel = path.replace('\\', std::path::MAIN_SEPARATOR_STR);
        let dst: PathBuf = Path::new(&outdir).join(&rel);
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent).map_err(|err| {
                t!(
                    "创建目录失败 {}: {}",
                    "failed to create directory {}: {}",
                    parent.display(),
                    err
                )
                .to_string()
            })?;
        }
        std::fs::write(&dst, &d).map_err(|err| {
            t!("写入 {} 失败: {}", "failed to write {}: {}", rel, err).to_string()
        })?;
        n += 1;
        if good {
            ok += 1;
            prog_end(true, &t!("{} 字节", "{} bytes", d.len()));
        } else {
            failed.push((path.clone(), d.len(), e.raw_size));
            prog_end(
                true,
                &t!("{} 字节（校验未通过）", "{} bytes (validation failed)", d.len()),
            );
        }
    }
    say("");
    say(t!(
        "完成：写出 {} 个文件，校验通过 {}，跳过 {}",
        "Done: wrote {} files, {} verified, {} skipped",
        n,
        ok,
        skip
    ));
    for (p, l, r) in failed.iter().take(10) {
        say(t!(
            "  未通过: {:<52} 解出 {} / 声明 {}",
            "  failed: {:<52} got {} / declared {}",
            p,
            l,
            r
        ));
    }
    Ok(())
}

fn cmd_info(pack: &str) -> Result<(), String> {
    let k = Kanobi::open(pack)?;
    say(t!("容器   : {}", "Pack     : {}", k.name));
    say(t!("版本   : {}", "Version  : {}", k.version));
    say(t!("头长   : 0x{:X}", "Header   : 0x{:X}", k.header_size));
    say(t!("分块   : {}", "Block    : {}", k.block_size));
    say(t!(
        "flags  : 0x{:02X}（不加密={}，索引不压缩={}）",
        "flags    : 0x{:02X} (no-crypt={}, raw-index={})",
        k.flags,
        k.no_crypt,
        k.index_raw
    ));
    say(t!("索引   : {} 字节", "Index    : {} bytes", k.index.len()));
    say(t!(
        "条目   : {}（文件 {}，目录 {}）",
        "Entries  : {} (files {}, dirs {})",
        k.entries.len(),
        k.file_count(),
        k.dir_count()
    ));
    Ok(())
}

fn cmd_list(pack: &str) -> Result<(), String> {
    use std::io::Write;
    let k = Kanobi::open(pack)?;
    let mut stdout = std::io::stdout();
    for e in k.files() {
        let mode = if e.chunk == NO_COMPRESS {
            "raw".to_string()
        } else {
            format!("0x{:X}", e.chunk)
        };
        let _ = writeln!(
            stdout,
            "{:<60} {:>10} {:>8}",
            k.full_path(e),
            e.raw_size,
            mode
        );
    }
    Ok(())
}

fn cmd_test(pack: &str) -> Result<(), String> {
    let k = Kanobi::open(pack)?;
    let files: Vec<&archive::Entry> = k.files().collect();
    let total = files.len();
    say(t!(
        "校验 {}（共 {} 个文件）",
        "Verifying {} ({} files)",
        k.name,
        total
    ));
    let mut byext: Vec<(String, usize, usize)> = Vec::new();
    let mut bad: Vec<(String, usize, u64)> = Vec::new();
    for (i, e) in files.iter().enumerate() {
        let path = k.full_path(e);
        prog_begin(i + 1, total, t!("校验", "verify"), &path);
        let d = k.read_entry(e);
        let good = validate::is_complete(&d, &e.name);
        prog_end(good, &t!("{} 字节", "{} bytes", d.len()));
        let ext = e
            .name
            .rsplit_once('.')
            .map(|(_, x)| x.to_ascii_uppercase())
            .unwrap_or_else(|| "?".to_string());
        match byext.iter_mut().find(|(k_, _, _)| *k_ == ext) {
            Some(slot) => {
                if good {
                    slot.1 += 1
                } else {
                    slot.2 += 1
                }
            }
            None => byext.push((
                ext,
                if good { 1 } else { 0 },
                if good { 0 } else { 1 },
            )),
        }
        if !good && bad.len() < 10 {
            bad.push((path, d.len(), e.raw_size));
        }
    }
    byext.sort_by(|a, b| a.0.cmp(&b.0));
    say("");
    say(t!("按扩展名（完整 / 不完整）:", "By extension (ok / bad):"));
    let mut tot = (0usize, 0usize);
    for (ext, o, b) in byext.iter() {
        tot.0 += o;
        tot.1 += b;
        say(format!("  {:<5} {:>5} / {:>5}", ext, o, b));
    }
    say(t!(
        "合计: 完整 {}, 不完整 {}",
        "Total: ok {}, bad {}",
        tot.0,
        tot.1
    ));
    for (p, l, r) in bad.iter() {
        say(t!(
            "  未通过: {:<52} 解出 {} / 声明 {}",
            "  failed: {:<52} got {} / declared {}",
            p,
            l,
            r
        ));
    }
    if tot.1 > 0 {
        return Err(String::new());
    }
    Ok(())
}

fn cmd_read(pack: &str, inner: &str) -> Result<(), String> {
    let k = Kanobi::open(pack)?;
    let e = k
        .find(inner)
        .ok_or_else(|| t!("找不到: {}", "Not found: {}", inner).to_string())?
        .clone();
    let d = k.read_entry(&e);
    let path = k.full_path(&e).replace('\\', "/");
    let out = Path::new(&path)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "out.bin".to_string());
    std::fs::write(&out, &d).map_err(|err| {
        t!("写入 {} 失败: {}", "failed to write {}: {}", out, err).to_string()
    })?;
    say(t!(
        "已写出 {} ({} 字节，声明 {})",
        "Wrote {} ({} bytes, declared {})",
        out,
        d.len(),
        e.raw_size
    ));
    Ok(())
}

fn cmd_all(dir: &str) -> Result<(), String> {
    for name in PACKAGES.iter() {
        let p = Path::new(dir).join(name);
        if !p.exists() {
            continue;
        }
        match Kanobi::open(&p.to_string_lossy()) {
            Ok(k) => say(t!(
                "{:<14} 文件 {:>5}   索引 {:>8}",
                "{:<14} files {:>5}   index {:>8}",
                name,
                k.file_count(),
                k.index.len()
            )),
            Err(e) => say(t!(
                "{:<14} 失败: {}",
                "{:<14} failed: {}",
                name,
                e
            )),
        }
    }
    Ok(())
}

fn print_help() {
    use std::io::Write;
    let _ = write!(std::io::stdout(), "{}", help_text());
}

fn run(argv: Vec<String>) -> Result<(), String> {
    if argv.len() < 2 {
        print_help();
        return Err(String::new());
    }
    if argv[1] == "-h" || argv[1] == "--help" || argv[1] == "help" {
        print_help();
        return Ok(());
    }
    let cmd = argv[1].to_ascii_lowercase();
    let opt = parse_opts(&argv[2..])?;
    set_quiet(opt.quiet);

    match cmd.as_str() {
        "all" => {
            let d = opt.pos.first().cloned().unwrap_or_else(|| ".".to_string());
            cmd_all(&d)
        }
        "unpack" => {
            let p = opt.pos.first().ok_or_else(|| {
                t!(
                    "用法: unpack <包> [目录] [-o 目录]",
                    "Usage: unpack <pack> [dir] [-o dir]"
                )
                .to_string()
            })?;
            let out = opt.out.clone().or_else(|| opt.pos.get(1).cloned());
            cmd_unpack(p, out, opt.only_ok)
        }
        "pack" => {
            let d = opt.pos.first().ok_or_else(|| {
                t!(
                    "用法: pack <目录> [输出] [-o 输出]",
                    "Usage: pack <dir> [output] [-o output]"
                )
                .to_string()
            })?;
            let out = opt
                .out
                .clone()
                .or_else(|| opt.pos.get(1).cloned())
                .unwrap_or_else(|| {
                    let base = Path::new(d)
                        .canonicalize()
                        .ok()
                        .and_then(|p| p.file_name().map(|s| s.to_string_lossy().to_string()))
                        .unwrap_or_else(|| "pack".to_string());
                    format!("{}.kanobi", base)
                });
            writer::cmd_pack(d, &out, &opt.lzss, opt.no_crypt)
        }
        "replace" => {
            if opt.pos.len() < 3 {
                return Err(t!(
                    "用法: replace <包> <内部路径> <本地文件> [输出] [-o 输出]",
                    "Usage: replace <pack> <inner path> <file> [output] [-o output]"
                )
                .to_string());
            }
            let out = opt
                .out
                .clone()
                .or_else(|| opt.pos.get(3).cloned())
                .unwrap_or_else(|| {
                    format!(
                        "{}_mod.kanobi",
                        Path::new(&opt.pos[0])
                            .file_stem()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_else(|| "pack".to_string())
                    )
                });
            writer::cmd_replace(&opt.pos[0], &opt.pos[1], &opt.pos[2], &out)
        }
        "add" => {
            if opt.pos.len() < 3 {
                return Err(t!(
                    "用法: add <包> <内部目录> <本地文件> [名称] [输出] [-o 输出]",
                    "Usage: add <pack> <inner dir> <file> [name] [output] [-o output]"
                )
                .to_string());
            }
            let name = if opt.pos.len() > 3 {
                opt.pos[3].clone()
            } else {
                Path::new(&opt.pos[2])
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "file.bin".to_string())
            };
            let out = opt
                .out
                .clone()
                .or_else(|| opt.pos.get(4).cloned())
                .unwrap_or_else(|| {
                    format!(
                        "{}_mod.kanobi",
                        Path::new(&opt.pos[0])
                            .file_stem()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_else(|| "pack".to_string())
                    )
                });
            writer::cmd_add(&opt.pos[0], &opt.pos[1], &opt.pos[2], &name, &out)
        }
        "info" => cmd_info(
            opt.pos
                .first()
                .ok_or_else(|| t!("用法: info <包>", "Usage: info <pack>").to_string())?,
        ),
        "list" => cmd_list(
            opt.pos
                .first()
                .ok_or_else(|| t!("用法: list <包>", "Usage: list <pack>").to_string())?,
        ),
        "test" => cmd_test(
            opt.pos
                .first()
                .ok_or_else(|| t!("用法: test <包>", "Usage: test <pack>").to_string())?,
        ),
        "read" => {
            if opt.pos.len() < 2 {
                return Err(t!(
                    "用法: read <包> <内部路径>",
                    "Usage: read <pack> <inner path>"
                )
                .to_string());
            }
            cmd_read(&opt.pos[0], &opt.pos[1])
        }
        other => {
            print_help();
            Err(t!("未知命令: {}", "Unknown command: {}", other).to_string())
        }
    }
}

fn main() -> ExitCode {
    use std::io::Write;
    let argv: Vec<String> = std::env::args().collect();
    match run(argv) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            if !msg.is_empty() {
                let _ = writeln!(std::io::stderr(), "{}", t!("错误: {}", "Error: {}", msg));
            }
            ExitCode::FAILURE
        }
    }
}
