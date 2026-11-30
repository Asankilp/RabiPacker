//! 调试开关定义。

pub struct Flag {
    pub name: &'static str,
    /// IDA 地址
    pub ida: u32,
    pub zh: &'static str,
    pub en: &'static str,
}

pub const FLAGS: &[Flag] = &[
    Flag {
        name: "overlay",
        ida: 0x13C518A,
        zh: "实体状态覆盖层（HP/HITSTUN/GODMODE/GRAVITY 等）",
        en: "entity state overlay (HP/HITSTUN/GODMODE/GRAVITY)",
    },
    Flag {
        name: "atkid",
        ida: 0x173EDCE,
        zh: "实体 ATKID / ATKTIME 显示",
        en: "entity ATKID / ATKTIME display",
    },
    Flag {
        name: "fps",
        ida: 0x13C5F64,
        zh: "帧率显示",
        en: "FPS display",
    },
    Flag {
        name: "simplehud",
        ida: 0x173EDDB,
        zh: "简化 HUD",
        en: "simplified HUD",
    },
    Flag {
        name: "nofpslimit",
        ida: 0x1742F8F,
        zh: "解除帧率限制",
        en: "remove frame rate limit",
    },
    Flag {
        name: "randombullets",
        ida: 0x13C5194,
        zh: "弹幕随机化",
        en: "randomize bullets",
    },
    Flag {
        name: "bulletkey",
        ida: 0x173A814,
        zh: "弹幕按键提示",
        en: "bullet key hint",
    },
    Flag {
        name: "autoreload",
        ida: 0x13C518B,
        zh: "资源自动重载",
        en: "automatic resource reload",
    },
    Flag {
        name: "showevents",
        ida: 0x1102546,
        zh: "事件触发格网格高亮",
        en: "event trigger grid highlight",
    },
    Flag {
        name: "legacy",
        ida: 0x13C5F67,
        zh: "旧版 Options 菜单",
        en: "legacy options menu",
    },
];

pub fn by_name(name: &str) -> Option<&'static Flag> {
    FLAGS.iter().find(|f| f.name.eq_ignore_ascii_case(name))
}

/// `on all` 默认打开的集合
pub const ALL_ON: &[&str] =
    &["overlay", "atkid", "fps", "simplehud", "showevents"];


