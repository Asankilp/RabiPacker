//! 偏移表与构建指纹。
//!
//! 所有 `ida_addr` 都取自 IDA 数据库（映像基址 0x350000）。
//! 运行时地址 = 模块基址 + (ida_addr - IDA_BASE)。
//!
//! 重要：镜像被重定位后，代码里内嵌的绝对地址会随加载基址变化，
//! 所以校验这类指令必须比对「操作数换算回的 RVA」，不能比对原始字节。

/// IDA 里使用的映像基址
pub const IDA_BASE: u32 = 0x350000;

pub fn rva(ida_addr: u32) -> usize {
    (ida_addr - IDA_BASE) as usize
}

/// 代码校验方式
pub enum Check {
    /// 逐字节比对：适用于数据、或不含绝对地址的指令
    /// `alt` 用于「已被本工具打过补丁」的另一种合法状态
    Bytes { at: u32, expect: &'static [u8], alt: Option<&'static [u8]> },
    /// 比对 opcode，再校验绝对地址操作数指向的 RVA
    Reloc {
        at: u32,
        opcode: &'static [u8],
        operand_at: u32,
        rva: u32,
    },
}

/// 一次字节替换（代码段）
pub struct Patch {
    pub at: u32,
    pub before: &'static [u8],
    pub after: &'static [u8],
}

impl Patch {
    pub fn len(&self) -> usize {
        self.after.len()
    }
}

/// 已知的某个游戏构建
pub struct GameBuild {
    /// 语义版本，来自窗口标题
    pub version: (u32, u32, u32),
    /// Steam buildid（可选，仅用于展示）
    pub buildid: Option<u32>,
    /// 模块 PE 头 TimeDateStamp
    pub timestamp: u32,
    /// 模块 PE 头 SizeOfImage
    pub size_of_image: u32,
    /// 代码校验项
    pub checks: &'static [Check],
}

const NOP6: &[u8] = &[0x90, 0x90, 0x90, 0x90, 0x90, 0x90];
const NOP7: &[u8] = &[0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90];

/// 解锁「除错选项」页签，并让页内所有项目都可选中。
///
/// 页签本身（`dword_1A75C60 == 0` 分支）：
///   1) `cmp eax, 3` -> `cmp eax, 4`，让 eax==4 不再被通用循环置 1
///   2) 把紧随其后的 `mov byte ptr [mask+4], 1` 抹成 NOP
///   3) 标题抹字：把 `cmp esi, 4` 的立即数改成 0xFF，否则该格显示 "_"
///
/// 页内项目（`dword_1A75C60 == 5` 分支，默认把索引 0..4 全禁用）：
///   4) `cmp ecx, 5` -> `cmp ecx, 0`，使 `jge` 恒成立，跳过 `[ecx] = 1`
///   5) `mov byte ptr [mask+1], cl`（手柄模式下的额外禁用）抹成 NOP
pub const TAB_PATCHES: &[Patch] = &[
    Patch { at: 0x65F6A7, before: &[0x03], after: &[0x04] },
    Patch { at: 0x65F6B6, before: &[0xC6, 0x05, 0xF0, 0x90, 0x9E, 0x01, 0x01],
            after: NOP7 },
    Patch { at: 0x66162E, before: &[0x04], after: &[0xFF] },
    Patch { at: 0x65F7F0, before: &[0x05], after: &[0x00] },
    Patch { at: 0x65F804, before: &[0x88, 0x0D, 0xED, 0x90, 0x9E, 0x01],
            after: NOP6 },
];

/// 已支持的构建列表。新增游戏版本时在这里加一条。
pub const SUPPORTED: &[GameBuild] = &[GameBuild {
    version: (2, 0, 1),
    buildid: Some(21687764),
    timestamp: 0x697A_5F4F,
    size_of_image: 0x018D_A000,
    checks: &[
        Check::Bytes { at: 0x9EF630, expect: b"DEBUG MODE", alt: None },
        Check::Bytes {
            at: 0x66162C,
            expect: &[0x83, 0xFE, 0x04, 0x0F, 0x85],
            alt: Some(&[0x83, 0xFE, 0xFF, 0x0F, 0x85]),
        },
        Check::Reloc {
            at: 0x661635,
            opcode: &[0x38, 0x1D],
            operand_at: 0x661637,
            rva: 0x13C5F67 - IDA_BASE,
        },
        // 页签栏掩码循环：cmp eax, 3 / jle（补丁后为 cmp eax, 4）
        Check::Bytes {
            at: 0x65F6A5,
            expect: &[0x83, 0xF8, 0x03, 0x7E],
            alt: Some(&[0x83, 0xF8, 0x04, 0x7E]),
        },
        // 除错页项目掩码循环：cmp ecx, 5 / jge（补丁后为 cmp ecx, 0）
        Check::Bytes {
            at: 0x65F7EE,
            expect: &[0x83, 0xF9, 0x05, 0x7D],
            alt: Some(&[0x83, 0xF9, 0x00, 0x7D]),
        },
    ],
}];

pub fn find_by(version: Option<(u32, u32, u32)>, ts: u32, soi: u32) -> Option<&'static GameBuild> {
    SUPPORTED
        .iter()
        .find(|b| b.timestamp == ts && b.size_of_image == soi)
        .or_else(|| {
            version.and_then(|v| SUPPORTED.iter().find(|b| b.version == v))
        })
}

