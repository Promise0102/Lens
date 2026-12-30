# Lens

Lens 是基于 [Lumedesktop 1.1.7](https://github.com/HloongDev/Lumedesktop/tree/v1.1.7) 的独立 Windows 桌面工具。可以把常用文件分组放在桌面上，在灵动岛看歌词和消息，或把文件拖到岛上发给已配对的安卓手机。

**Windows x64**　·　[下载 v1.1.7.17](https://github.com/Promise0102/Lens/releases/tag/v1.1.7.17)　·　[使用说明](使用说明.md)　·　[本地构建](BUILD-LOCAL.md)

## 快速开始

1. 在 [Releases](https://github.com/Promise0102/Lens/releases) 下载 `Setup-x64.exe` 结尾的安装包，或完整解压 `Windows-x64.zip` 并启动其中的 `Lens.exe`。部分页面依赖 Microsoft Edge WebView2 运行时。
2. 在「桌面美化」打开需要的模块。点击卡片标题可调整外观和行为。主界面关闭后，已启用的组件可以继续运行。
3. 升级前请通过托盘退出旧版并备份程序目录中的 `Data`。便携版请解压到可写目录。

## 灵动岛

### 微信与 QQ

打开「灵动岛 → 通知」，选择消息来源。点击铃铛查看会话列表，按应用或未读状态筛选。宽屏左侧显示会话详情，窄屏点选会话后进入详情。已读和删除只影响 Lens。

![Lens 通知页。左侧显示所选会话，右侧按应用与发送者归组](docs/images/notifications.png)

「显示消息正文」依赖系统通知或应用公开的横幅。可选的「微信未读摘要」默认关闭，需要单独确认、已有的 Windows 通知访问权限，以及微信公开的可见会话列表。不能取得正文时只显示提醒。Lens 退出时清除通知历史中的正文。手动复制的内容进入系统剪贴板。

### 音乐与歌词

折叠时显示播放器图标与当前行，展开后显示封面、播放进度和最多五行歌词。歌词高亮、进度条和音量柱随封面取色。多个组件并排时，点击音乐卡片的封面或标题可单独展开。

![Lens 音乐页。左侧显示封面和曲目，右侧显示五行滚动歌词](docs/images/music.png)

以上两张预览均使用模拟数据。优先使用本地 LRC。网易云在线匹配默认关闭，开启后会在缺少本地歌词时向网易云提交歌名和歌手，匹配成功可显示封面。播放控制和收藏按钮取决于播放器提供的能力。无可靠时间轴时显示可见行或待对时预览。已排除可识别的抖音媒体会话。

## 其他模块

| 模块 | 主要功能 |
| --- | --- |
| 桌面收纳 | 多个分类窗口、磁贴吸附、独立材质和圆角 |
| Dock 与任务栏 | 快捷启动、中键关闭对应窗口 |
| 系统玻璃 | 独立设置资源管理器、开始菜单、搜索、Windows 设置、通知中心和快速设置。部分效果使用随包的 Windhawk 运行组件 |
| 控制中心 | 调整可用显示器亮度，显示支持的无线外设电量 |
| 安卓互联 | 局域网文件收发、剪贴板同步、定向投送和可选进度提醒 |
| WiFi 小窗 | 为兼容 UDX710-TOOLS 的设备显示频段、温度和近期短信，管理地址可配置 |
| 重置雷达 | 显示 AIHOT 的 Codex 与 Antigravity 公开数据，刷新间隔可调 |

涉及剪贴板、手机提醒和短信的功能请在可信环境中启用。手机互联的配对、后台限制与信息范围见[使用说明](使用说明.md#手机互联)。

## 源码与许可

本仓库从 Lens 1.1.7.17 发布快照开始记录。桌面原生代码和设置界面位于 [native-rebuild](Lumedesktop-1.1.7/native-rebuild)，另有 [WiFi 客户端](MiFi-client)、[安卓端](WindSend-Android)、[文件和提醒服务](LumaDrop) 以及 [模拟测试](simulation)。构建需要准备 Windows 工具链和各模块的依赖，详情见[构建说明](BUILD-LOCAL.md)。

桌面主程序沿用上游的 [AGPL-3.0](LICENSE)。第三方代码和资源按各自许可及声明使用，字体、皮肤、应用图标和语音的权利归各自权利人。请一并查看[第三方组件清单](Lumedesktop-1.1.7/THIRD-PARTY.md)、[补充许可](docs/THIRD-PARTY-NOTICES.txt)和[通知资源来源](Lumedesktop-1.1.7/native-rebuild/ui/assets/notifications/SOURCES.md)。

感谢 [BrimDeck](Lumedesktop-1.1.7/native-rebuild/licenses/BrimDeck-SOURCES.md)、[网易云歌词适配器](Lumedesktop-1.1.7/native-rebuild/licenses/ypm-netease-SOURCES.md)、[WindSend](third-party/WindSend-1.8.1/SOURCES.md)、[Windhawk 与 ZenDesktop](third-party/ExplorerGlass/README.md)、[UDX710-TOOLS](https://github.com/LeoChen-CoreMind/UDX710-TOOLS) 和 [Wireless Device Battery Monitor](Lumedesktop-1.1.7/native-rebuild/vendor/wireless-battery/SOURCES.md) 等上游项目。
