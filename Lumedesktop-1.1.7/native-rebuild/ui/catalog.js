import { t } from "./localization.js";

export const modules = [
  {
    id: "taskbar",
    title: "任务栏美化",
    description: "任务栏透明",
    toggle: true,
  },
  {
    id: "icons",
    title: "图标隐藏",
    description: "双击桌面隐藏图标",
    toggle: true,
  },
  {
    id: "minimize",
    title: "macOS 最小化动画",
    description: "窗口流畅缩小",
    toggle: true,
    hidden: true, // Temporarily keep the feature and preferences, but omit its entry.
  },
  {
    id: "dock",
    title: "Dock栏美化",
    description: "启动台与常用应用",
    toggle: true,
  },
  {
    id: "dynamicIsland",
    title: "灵动岛",
    description: "音乐播放信息与控制",
    toggle: true,
  },
  {
    id: "radial",
    title: "轮盘菜单",
    description: "快速使用截图等桌面工具",
    toggle: true,
    hidden: true, // Temporarily keep the feature and preferences, but omit its entry.
  },
  {
    id: "widgets",
    title: "桌面组件",
    description: "时间、日历、天气、黄历、性能、音乐与音频频谱",
  },
  {
    id: "organizer",
    title: "图标收纳",
    description: "按分类新建独立窗口，收纳快捷方式、文件和文件夹",
    toggle: true,
  },
  {
    id: "middleClose",
    title: "中键关闭窗口",
    description: "中键点击任务栏或 Dock 图标，关闭对应窗口",
    toggle: true,
  },
  {
    id: "mifi",
    title: "WiFi 小窗",
    description: "网络类型、频段、温度和最近三条短信",
    toggle: true,
  },
  {
    id: "systemGlass",
    title: "系统玻璃",
    description: "ZenDesktop 玻璃效果，独立控制资源管理器、开始、搜索、设置、通知和快速设置",
    toggle: true,
  },
  {
    id: "link",
    title: "互联",
    description: "安卓文件互传、共享剪贴板、进度与 Codex 提醒",
    toggle: true,
  },
  {
    id: "bongoCat",
    title: "BongoCat 桌宠",
    description: "在桌面显示互动小猫",
    toggle: true,
  },
  {
    id: "clipboard",
    title: "剪贴板",
    description: "长按 Ctrl+V，滚动滚轮或按 V 选择历史文本",
    toggle: true,
  },
];
export const widgets = [
  {
    id: "clock",
    title: "时间",
    description:
      "在桌面显示时间，提供样式一、样式二、样式三三种样式。",
  },
  {
    id: "calendar",
    title: "日历",
    description: "在桌面显示月视图日历，并高亮今日日期。",
  },
  {
    id: "weather",
    title: "天气",
    description: "在桌面显示当前天气。",
  },
  {id:"todayTodo",title:"待办清单",description:"在桌面管理今日待办，支持勾选、编辑和删除。"},
  { id: "almanac", title: "黄历", description: "在桌面显示农历与每日宜忌。" },
  {
    id: "performance",
    title: "性能",
    description: "在桌面查看 CPU、GPU、内存与网络状态。",
  },
  {
    id: "music",
    title: "桌面音乐",
    description: "在桌面显示 Windows 正在播放的媒体，支持播放、暂停与切歌。",
  },
  {
    id: "spectrum",
    title: "音频频谱",
    description: "跟随电脑正在播放的声音，在桌面显示彩色音频频谱。",
  },
  { id: "pomodoro", title: "番茄钟", description: "用番茄工作法计时：专注、短休息、长休息。" },
  { id: "moments", title: "时光", description: "把自己的照片和视频放在桌面上，多个时轮流显示。" },
  { id: "countdown", title: "倒数日", description: "倒数到一个日子，或从一个日子起正数：节日、生日、纪念日。" },
  {
    id: "notes",
    title: "便签",
    description: "双击桌面便签直接编辑，在设置中统一管理笔记。",
    hidden: true,
  },
];

const englishItems = {
  bongoCat: ["BongoCat desktop pet", "Show an interactive cat on your desktop."],
  clipboard: ["Clipboard", "Hold Ctrl+V, then scroll or press V to select a recent clip."],
  link: ["Link", "Android file transfer, shared clipboard, progress and Codex alerts."],
  systemGlass: ["System glass", "ZenDesktop effects for Explorer, Start, Search, Settings, notifications and Quick Settings."],
  middleClose: ["Middle-click to close", "Middle-click a taskbar or Dock icon to close its window."],
  mifi: ["WiFi mini window", "Shows the network type, band, temperature and three most recent text messages."],
  todayTodo:["Today’s tasks","Manage today’s tasks on your desktop: complete, edit or delete them."],
  taskbar: ["Taskbar appearance", "Transparent taskbar"],
  icons: ["Icon hiding", "Double-click the desktop to hide icons"],
  minimize: ["macOS minimize animation", "Smooth window minimizing"],
  dock: ["Dock", "Launchpad and favourite apps"],
  dynamicIsland: ["Dynamic Island", "Music playback information and controls"],
  radial: ["Radial menu", "Quick access to screenshot and desktop tools"],
  widgets: ["Desktop widgets", "Clock, calendar, weather, almanac, performance, music and audio spectrum"],
  notes: ["Notes", "Show a sticky note on your desktop; open it to write and manage Markdown notes."],
  clock: ["Clock", "Display the time on your desktop in three styles: Style 1, Style 2 and Style 3."],
  calendar: ["Calendar", "Display a monthly calendar on your desktop with today highlighted."],
  weather: ["Weather", "Display current weather on your desktop."],
  almanac: ["Almanac", "Display the lunar calendar and daily auspicious and inauspicious activities."],
  performance: ["Performance", "View CPU, GPU, memory and network status on your desktop."],
  music: ["Desktop music", "Show media playing in Windows and control playback from the desktop."],
  pomodoro: ["Tomato timer", "Time your work with focus sessions, short breaks and long breaks."],
  moments: ["Moments", "Put your own photos and videos on the desktop; several take turns."],
  countdown: ["Countdown", "Count down to a day or up from one: a holiday, a birthday, an anniversary."],
  spectrum: ["Audio spectrum", "Show a colourful audio spectrum of whatever your computer is playing."],
  organizer: ["Icon organizer", "Group shortcuts, files and folders in separate desktop windows."],
};

// Translate only built-in catalog entries. Search and host/user records stay untouched.
export function localizedItem(item) {
  const original = [...modules, ...widgets].find(entry => entry.id === item.id);
  const english = englishItems[item.id];
  if (!original || !english || item.title !== original.title || item.description !== original.description) return item;
  return { ...item, title: t(item.title, english[0]), description: t(item.description, english[1]) };
}
