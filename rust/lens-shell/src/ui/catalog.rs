//! Shared catalog and order for both management surfaces.
use serde_json::{Value, json};

pub(crate) struct Card {
    pub(crate) id: &'static str,
    pub(crate) title: [&'static str; 2],
    pub(crate) description: [&'static str; 2],
    pub(crate) caption: [&'static str; 2],
}

// The order of this registry is also the visual and keyboard order.
pub(crate) const CARDS: &[Card] = &[
    Card {
        id: "dock",
        title: ["Dock栏美化", "Dock"],
        description: ["启动台与常用应用", "Launchpad and favourite apps"],
        caption: ["", ""],
    },
    Card {
        id: "dynamicIsland",
        title: ["灵动岛", "Dynamic Island"],
        description: [
            "音乐播放信息与控制",
            "Music playback information and controls",
        ],
        caption: ["", ""],
    },
    Card {
        id: "taskbar",
        title: ["任务栏美化", "Taskbar appearance"],
        description: ["任务栏透明", "Transparent taskbar"],
        caption: ["透明背景与自动隐藏", "Transparency and auto-hide"],
    },
    Card {
        id: "systemGlass",
        title: ["系统玻璃", "System glass"],
        description: [
            "ZenDesktop 玻璃效果，独立控制资源管理器、开始、搜索、设置、通知和快速设置",
            "ZenDesktop effects for Explorer, Start, Search, Settings, notifications and Quick Settings.",
        ],
        caption: ["为系统窗口添加玻璃效果", "Glass effects for system windows"],
    },
    Card {
        id: "widgets",
        title: ["桌面组件", "Desktop widgets"],
        description: [
            "时间、日历、天气、黄历、性能、音乐与音频频谱",
            "Clock, calendar, weather, almanac, performance, music and audio spectrum",
        ],
        caption: [
            "添加时钟、日历与天气等组件",
            "Clocks, calendars, weather and more",
        ],
    },
    Card {
        id: "icons",
        title: ["图标隐藏", "Icon hiding"],
        description: ["双击桌面隐藏图标", "Double-click the desktop to hide icons"],
        caption: [
            "双击桌面即可隐藏或显示图标",
            "Double-click to hide or show icons",
        ],
    },
    Card {
        id: "organizer",
        title: ["图标收纳", "Icon organizer"],
        description: [
            "按分类新建独立窗口，收纳快捷方式、文件和文件夹",
            "Group shortcuts, files and folders in separate desktop windows.",
        ],
        caption: ["分类整理快捷方式和文件", "Group shortcuts and files"],
    },
    Card {
        id: "middleClose",
        title: ["中键关闭窗口", "Middle-click to close"],
        description: [
            "中键点击任务栏或 Dock 图标，关闭对应窗口",
            "Middle-click a taskbar or Dock icon to close its window.",
        ],
        caption: ["中键点击任务栏或 Dock 图标", "On taskbar or Dock icons"],
    },
    Card {
        id: "mifi",
        title: ["WiFi 小窗", "WiFi mini window"],
        description: [
            "网络类型、频段、温度和最近三条短信",
            "Shows the network type, band, temperature and three most recent text messages.",
        ],
        caption: ["网络状态、温度与短信", "Network, temperature and SMS"],
    },
    Card {
        id: "link",
        title: ["互联", "Link"],
        description: [
            "安卓文件互传、共享剪贴板、进度与 Codex 提醒",
            "Android file transfer, shared clipboard, progress and Codex alerts.",
        ],
        caption: ["互传文件和剪贴板", "Share files and clipboard"],
    },
    Card {
        id: "clipboard",
        title: ["剪贴板", "Clipboard"],
        description: [
            "长按 Ctrl+V，滚动滚轮或按 V 选择历史文本",
            "Hold Ctrl+V, then scroll or press V to select a recent clip.",
        ],
        caption: ["长按 Ctrl+V 查看历史", "Hold Ctrl+V to pick a clip"],
    },
    Card {
        id: "bongoCat",
        title: ["BongoCat 桌宠", "BongoCat desktop pet"],
        description: [
            "在桌面显示互动小猫",
            "Show an interactive cat on your desktop.",
        ],
        caption: ["", ""],
    },
    Card {
        id: "minimize",
        title: ["macOS 最小化动画", "macOS minimize animation"],
        description: ["窗口流畅缩小", "Smooth window minimizing"],
        caption: ["", ""],
    },
    Card {
        id: "radial",
        title: ["轮盘菜单", "Radial menu"],
        description: [
            "快速使用截图等桌面工具",
            "Quick access to screenshot and desktop tools",
        ],
        caption: ["", ""],
    },
];

pub(crate) fn module(item: &Card) -> Value {
    let id = item.id;
    let policy = match id {
        "systemGlass" | "link" | "clipboard" => &["saving", "loading", "unavailable"][..],
        "icons" | "organizer" => &["saving"][..],
        "widgets" => &[][..],
        _ => &["saving", "loading"][..],
    };
    let mut card = json!({
        "id":id,
        "title":item.title[0],
        "description":item.description[0],
        "english":[item.title[1],item.description[1]],
    });
    if !item.caption[0].is_empty() {
        card["caption"] = json!(item.caption);
    }
    if matches!(id, "minimize" | "radial") {
        card["hidden"] = json!(true);
    }
    if id != "widgets" {
        card["toggle"] = json!(true);
        card["pending"] = json!(policy);
        card["action"] = json!(if id == "clipboard" {
            "paste-toggle".to_owned()
        } else {
            format!("{id}-toggle")
        });
    }
    if id == "clipboard" {
        card["aliases"] = json!([
            "剪切板",
            "剪貼簿",
            "粘贴",
            "粘貼",
            "貼上",
            "paste",
            "滚轮",
            "ctrl+v"
        ]);
    }
    card
}
