# Lens

Lens 是基于 [Lumedesktop 1.1.7](https://github.com/HloongDev/Lumedesktop/tree/v1.1.7) 的独立 Windows 桌面工具。可以把常用文件分组放在桌面上，在灵动岛看歌词和消息，或把文件拖到岛上发给已配对的安卓手机。

**Windows x64**　·　[下载 v1.1.7.24](https://github.com/Promise0102/Lens/releases/tag/v1.1.7.24)　·　[安卓互联 APK](https://github.com/Promise0102/Lens/releases/download/v1.1.7.24/LumaLink-1.8.1-Android.apk)　·　[使用说明](使用说明.md)　·　[本地构建](BUILD-LOCAL.md)

## 快速开始

1. 在 [Releases](https://github.com/Promise0102/Lens/releases) 下载 `Setup-x64.exe` 结尾的安装包，或完整解压 `Windows-x64.zip` 并启动其中的 `Lens.exe`。部分页面依赖 Microsoft Edge WebView2 运行时。旧版 Brim 音乐与通知模块依赖 .NET 10 Desktop Runtime x64。本分支构建的 Brim 使用随包提供的 Rust 动态库。
2. 在「桌面美化」打开需要的模块。点击卡片标题可调整外观和行为。主界面关闭后，已启用的组件可以继续运行。
3. 升级前请通过托盘退出旧版并备份程序目录中的 `Data`。便携版请解压到可写目录。

使用手机互联时，请将电脑端和手机端一起更新。安卓端「棱光互联」仍显示 1.8.1，本次构建号为 1080200。可以直接覆盖安装旧版，程序目录 `Link/Android` 中也有同一个 APK。

## 灵动岛

### 重置预告

点击顶部雷达图标查看 Codex 和 Antigravity 的下一次重置预告。卡片以北京时间显示起止日期和倒计时，单独标出 AIHOT 的推算时段。默认每 2 小时刷新一次，可在雷达底部调整。预告来自公开数据，个人额度以各平台实际显示为准。

### 微信、QQ 和 AI 消息

在「灵动岛 → 通知」选择来源，按需打开「显示消息正文」。点击顶部铃铛，按来源或未读状态筛选，点选会话查看详情。微信、QQ、AI 默认各保留最近 5 条，可分别调整为 1–15 条。「全部」汇总现有记录，没有额外上限。聊天通知仅保留在本次运行的内存中，退出 Lens 后清空。

- **微信与 QQ**　接收 Windows 允许访问的通知或应用公开的横幅。另行开启「微信未读摘要」可读取微信公开的会话列表，保留换行和 `[图片]` 等文字标记。微信可最小化，隐藏到托盘后无法读取会话列表。应用已截断或覆盖的文字无法恢复。
- **AI**　「AI 应用通知」显示来源应用及其 Windows 通知。独立的「Codex 本机任务」按会话显示新增任务的完成回复或待回答的问题。两项默认关闭，本机任务无需配对手机。

![Lens 通知页。左侧显示所选会话，右侧按应用与发送者归组](docs/images/notifications.png)

### 音乐与歌词

折叠时显示歌曲封面和当前行，缺少封面时显示播放器图标，展开后显示封面、播放进度和最多五行歌词。歌词高亮、进度条和音量柱随封面取色。多个组件并排时，点击音乐卡片的封面或标题可单独展开。

![Lens 音乐页。左侧显示封面和曲目，右侧显示五行滚动歌词](docs/images/music.png)

以上两张图来自早期版本的模拟预览。当前版本新增了 AI 筛选与通知搜索。

开启「识别本机网易云音乐」后，通过 BrimDeck 的本机播放事件读取歌曲编号、封面地址和进度。歌词优先使用本地 LRC。开启「网易云在线歌词」后，可按编号获取封面与歌词，未匹配时按歌名和歌手搜索。仅有估算位置时，时间标记为 ≈。在已注册 orpheus 协议的网易云客户端中，还可通过灵动岛跳转进度、切歌和播放暂停。

### 外设电量与全屏优化

支持的外设电量降至 20% 和 10% 时，灵动岛会分别提醒一次。进入全屏游戏后，隐藏组件和 Dock 暂停绘制，非必要扫描暂停。选择保留全屏歌词时，歌词以较低频率刷新。桌面组件被不透明窗口完全遮挡后也会暂停绘制。

## 其他模块

| 模块 | 主要功能 |
| --- | --- |
| 桌面收纳 | 多个分类窗口、磁贴吸附、独立材质和圆角 |
| Dock 与任务栏 | 快捷启动、中键关闭对应窗口 |
| 系统玻璃 | 独立设置资源管理器、开始菜单、搜索、Windows 设置、通知中心和快速设置。部分效果使用随包的 Windhawk 运行组件 |
| 控制中心 | 调整可用显示器亮度，显示支持的无线外设电量 |
| 安卓互联 | 局域网文件收发、剪贴板同步、定向投送和可选进度提醒 |
| WiFi 小窗 | 为兼容 UDX710-TOOLS 的设备显示频段、温度和近期短信，管理地址可配置 |
| 剪贴板 | 长按 Ctrl+V，用滚轮或 V 键选择文本，记录上限与浮窗外观可调 |

涉及剪贴板、手机提醒和短信的功能请在可信环境中启用。手机互联的配对、后台限制与信息范围见[使用说明](使用说明.md#手机互联)。

## 源码与许可

本仓库从 Lens 1.1.7.17 发布快照开始记录。桌面原生代码和设置界面位于 [native-rebuild](Lumedesktop-1.1.7/native-rebuild)，另有 [WiFi 客户端](MiFi-client)、[安卓端](WindSend-Android)、[文件和提醒服务](LumaDrop) 以及 [模拟测试](simulation)。构建需要准备 Windows 工具链和各模块的依赖，详情见[构建说明](BUILD-LOCAL.md)。

桌面主程序沿用上游的 [AGPL-3.0](LICENSE)。第三方代码和资源按各自许可及声明使用，本版已改用 Windows 系统字体、自制时钟布局和下班提醒。应用名称与标识归各自权利人。请一并查看[第三方组件清单](Lumedesktop-1.1.7/THIRD-PARTY.md)、[补充许可](docs/THIRD-PARTY-NOTICES.txt)和[通知资源来源](Lumedesktop-1.1.7/native-rebuild/ui/assets/notifications/SOURCES.md)。

感谢 [BrimDeck](Lumedesktop-1.1.7/native-rebuild/licenses/BrimDeck-SOURCES.md)、[网易云歌词适配器](Lumedesktop-1.1.7/native-rebuild/licenses/ypm-netease-SOURCES.md)、[WindSend](third-party/WindSend-1.8.1/SOURCES.md)、[Windhawk 与 ZenDesktop](third-party/ExplorerGlass/README.md)、[UDX710-TOOLS](https://github.com/LeoChen-CoreMind/UDX710-TOOLS) 和 [Wireless Device Battery Monitor](Lumedesktop-1.1.7/native-rebuild/vendor/wireless-battery/SOURCES.md) 等上游项目。
