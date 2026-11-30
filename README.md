# RabiPacker

[Rabi-Ribi](https://store.steampowered.com/app/400910) 资源包（`.kanobi`）打包 / 解包工具。

可以解包游戏资源、替换或新增文件、以及把整个目录重新打包成资源包，
适合做贴图替换、音效替换等 Mod。
已在 `v2.0.1` 版本游戏中成功测试。

[![Release](https://img.shields.io/github/v/release/Asankilp/RabiPacker)](https://github.com/Asankilp/RabiPacker/releases)
[![Build](https://github.com/Asankilp/RabiPacker/actions/workflows/rust.yml/badge.svg)](https://github.com/Asankilp/RabiPacker/actions/workflows/rust.yml)

## 下载

到 [Releases](https://github.com/Asankilp/RabiPacker/releases) 下载对应平台的可执行文件
（单个文件，无需解压）：

| 平台 | rabipacker（打包） | rabidebug（调试） |
|---|---|---|
| Windows x64 | `rabipacker-x86_64-pc-windows-msvc.exe` | `rabidebug-x86_64-pc-windows-msvc.exe` |
| Windows x86 | `rabipacker-i686-pc-windows-msvc.exe` | `rabidebug-i686-pc-windows-msvc.exe` |
| Windows ARM64 | `rabipacker-aarch64-pc-windows-msvc.exe` | `rabidebug-aarch64-pc-windows-msvc.exe` |
| macOS（Intel） | `rabipacker-x86_64-apple-darwin` | — |
| macOS（Apple Silicon） | `rabipacker-aarch64-apple-darwin` | — |
| Linux x64 | `rabipacker-x86_64-unknown-linux-gnu` | — |
| Linux x86 | `rabipacker-i686-unknown-linux-gnu` | — |
| Linux arm64 | `rabipacker-aarch64-unknown-linux-gnu` | — |
| iOS arm64 | `rabipacker-aarch64-apple-ios` | — |

`rabidebug` 仅提供 Windows 版本（需要读写运行中的游戏进程）。

Windows 下载后可直接运行。macOS / Linux 首次使用需要赋权：

```bash
chmod +x rabipacker-x86_64-unknown-linux-gnu
```

## 用法

```
rabipacker <命令> [参数] [选项]

命令:
  unpack   <包> [目录]                       解包到 <目录>/<包名>_unpacked（目录默认当前目录）
  pack     <目录> [输出]                     从目录构建资源包
  replace  <包> <内部路径> <本地文件> [输出]   替换包内单个文件
  add      <包> <内部目录> <本地文件> [名称] [输出]  往包里新增文件
  info     <包>                             显示包信息
  list     <包>                             列出包内文件
  test     <包>                             校验包内文件完整性
  read     <包> <内部路径>                   导出单个文件
  all      [目录]                            概览目录下所有资源包（默认当前目录）

选项:
  -o, --out <路径>   指定输出（unpack 为目录，其余为输出文件名）
  --lzss <扩展名>    打包时对这些扩展名做压缩，逗号分隔（如 --lzss .wav,.ogg）
  --no-crypt         打包时不加密（调试用）
  --only-ok          解包时只写出通过校验的文件
  -q, --quiet        只输出汇总，不显示逐文件进度
  -h, --help         显示本帮助
```

### 示例

解包游戏资源：

```bash
rabipacker unpack pack.kanobi
```

改完目录内容后重新打包：

```bash
rabipacker pack pack_unpacked -o pack_new.kanobi --lzss .wav
```

只替换一个文件（不重建整包，速度快）：

```bash
rabipacker replace pack.kanobi "GFX\SYS\WARNING_SC_A.PNG" my.png -o pack_mod.kanobi
```

往包里塞一个新文件：

```bash
rabipacker add pack.kanobi WAV mysound.wav MY_SOUND.WAV -o pack_mod.kanobi
```

检查包是否完好：

```bash
rabipacker test pack.kanobi
```

## 语言

界面文字跟随系统语言，自动使用中文或英文，无需设置。

## 注意事项

- `unpack` 总是在输出目录下再建一个「包名 + `_unpacked`」的子目录存放文件：

  ```bash
  rabipacker unpack pack.kanobi                 # -> ./pack_unpacked/
  rabipacker unpack pack.kanobi D:\out          # -> D:\out\pack_unpacked/
  ```

  若指定的目录本身已以 `_unpacked` 结尾，则直接使用、不再嵌套。
- `replace` / `add` 默认输出 `<原包名>_mod.kanobi`，不会覆盖原包。
- `pack` 生成的是完整资源包，游戏需要包内所有资源，不能只放一部分文件。
- `--lzss` 只是让这些文件以压缩形式存放，压缩率有限，生成的包会比原版略大。
- 修改资源前请先备份原始资源包。

## 兼容性

已在 `v2.0.1` 原版资源包上完成全量验证：1458 个文件全部通过完整性校验
（PNG / WAV / OGG / JPG / TGA / 文本数据）。

## 从源码构建

```bash
cargo build --release
```

生成 `rabipacker`。若需要构建 RabiDebug 则使用以下命令：

```bash
cargo build --release --features debug-tool
```

生成的可执行文件在 `target/release/` 下。

`rabidebug` 只在 Windows 上实现了功能，非 Windows 平台即使编译出来也无法使用，
因此默认不构建，需要 `debug-tool` feature 才产出。

## RabiDebug（运行时调试）

随包提供第二个可执行文件 `rabidebug`，用于打开游戏内置的调试显示。
它只修改运行中进程的内存，**不改动 exe 文件**，关掉游戏即完全复原。

> 仅 Windows。需要游戏正在运行。

```bash
rabidebug fingerprint         # 只读探测：版本、指纹、代码校验（不写内存）
rabidebug status              # 查看所有开关当前状态
rabidebug list                # 列出可用开关
rabidebug on  overlay atkid   # 打开指定开关
rabidebug off all             # 全部关闭
rabidebug on  tab             # 解锁「除错选项」页签（含页内全部项目）
rabidebug off tab             # 还原页签补丁
```

可用开关：

| 名字 | 效果 |
|---|---|
| `overlay` | 实体状态覆盖层（HP / HITSTUN / GODMODE / GRAVITY 等） |
| `atkid` | 实体上方显示 ATKID / ATKTIME |
| `fps` | 帧率显示 |
| `simplehud` | 简化 HUD |
| `nofpslimit` | 解除帧率限制 |
| `randombullets` | 弹幕随机化 |
| `bulletkey` | 弹幕按键提示 |
| `autoreload` | 资源自动重载（改 Mod 时有用） |
| `showevents` | 事件触发格网格高亮 |
| `legacy` | 旧版 Options 菜单 |
| `tab` | 解锁 Options 里的「除错选项」页签，并启用页内全部项目 |

写入前会校验游戏版本（读窗口标题）、模块指纹（PE 头）和代码字节；
对不上就中止，不会写错位置。

支持的游戏版本：**Rabi-Ribi v2.0.1**（Steam build 21687764）。



