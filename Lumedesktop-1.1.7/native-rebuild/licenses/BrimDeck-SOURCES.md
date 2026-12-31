# BrimDeck 音乐与通知界面来源

上游为 [MoFeng2223/BrimDeck](https://github.com/MoFeng2223/BrimDeck/tree/3c2494d965315427f25feaa84560073f6a4c19d6)，使用 Apache License 2.0。许可原文随附于 BrimDeck-LICENSE.txt。

## 直接编译的模块

本地开发版使用 .NET 10 Desktop。Lens.Brim.dll 在 Lens 进程内运行，C++ 通过 platform/windows/brim_bridge.h 调用。以下文件来自上述提交并按 Apache-2.0 授权。

- brim/Music/NeteaseLog.cs 和 NeteaseLogReader.cs 使用上游 src/BrimDeck.Core/NeteaseLog.cs 和 src/BrimDeck/Native/NeteaseLogReader.cs。NeteaseProcess.cs、MediaTrack.cs 选取 NeteaseSource.cs 与 Music.cs 的进程代次和时间轴逻辑。仅读取播放事件，不修改播放器。
- brim/Music/Lyrics.cs 和 NeteaseSongDetails.cs 选取同名上游 Core 文件，保留歌词时间、逐字解析、按编号和按歌名匹配、查询封面。MusicModule.cs 负责将结果转换为 Lens 使用的毫秒时间轴。
- brim/Notices/WeChatReader.cs、WeChatRows.cs、WindowsNoticeApps.cs、NoticeModule.cs 选取上游 Native/WeChatReader.cs、WeChatSource.cs、Core/Notices/WeChatRows.cs、WindowsNoticeApps.cs 与 NoticeIntake.cs。仅处理公开会话列表和通知，增加多行文字及媒体类型占位处理。不包含 WeChatGate、回复、进程修改或账户数据读取。
- `brim/Notices/WindowsNoticeLog.cs` 和 `WindowsNoticeTrigger.cs` 分别原样来自 `src/BrimDeck/Native/WindowsNoticeLog.cs` 和 `src/BrimDeck.Core/Notices/WindowsNoticeTrigger.cs`。`WindowsNoticeLogBatch.cs` 仅选取 `src/BrimDeck.Core/Notices/WindowsNoticeLogBatch.cs` 中的事件类型和批处理类，未引入 `WindowsNoticeLogReader`。Lens 的 `ToastEvents.cs` 封装事件订阅、过滤与批次合并，在 Windows 通知监听已获授权时提供备用触发方式。按事件读取通知前核对通知 ID 和应用标识，未引入通知数据库读取。

## Lens 的移植与改动

- brim/Music/NeteaseTransport.cs 依据 [qzygr/ncm-bridge 的 orpheus 协议说明](https://github.com/qzygr/ncm-bridge/blob/main/scripts/protocol/orpheus_commands.json) 自行实现播放、暂停和切歌，数字秒数跳转参考 [Lumedesktop 的网易云控制模块](https://github.com/HloongDev/Lumedesktop/blob/1883ecf9f3d69cd0bcfb52edbc2312d6b21b1d6f/native-rebuild/platform/windows/dynamic_island/netease_transport.cpp)。仅向当前匹配的网易云客户端传递用户操作。不读取进程内存或启用调试端口。

- 参考 src/BrimDeck/Native/BluetoothBatteries.cs 和 src/BrimDeck.Core/Devices.cs，在 island_batteries.cpp 里通过 C++/WinRT 匹配已连接蓝牙外设的系统电量，并复用 Lens 的键鼠接收器读数。

- 参考 src/BrimDeck.Core/MusicLayout.cs、src/BrimDeck.Core/MusicTimelineHold.cs 和 src/BrimDeck/MainWindow.MusicLyrics.cs，将音乐左右分栏、封面与歌名区域、歌词跟随、播放进度和底部控制布局改写为 Lens 原生 C++ 和 Direct2D 实现。相关代码见 music_page.inl、island_window.cpp、caption_clock.h 和 album_palette.h。
- 参考 src/BrimDeck/MainWindow.NoticeColumns.cs、src/BrimDeck/MainWindow.NoticeSessions.cs 和 src/BrimDeck.Core/Notices/RowBatches.cs，将详情、会话分组、筛选和滚动布局改写在 notice_columns.h 和 island_window.cpp 中。Lens 接入微信、QQ、AI 消息和原有提醒，并加入窄屏切换与会话内隐私处理。
- 将 src/BrimDeck.Core/Lyrics.cs 中的 WordTimedRows、WithoutShortGaps、LyricHold、FitOf、MatchText、ArtistNames、FindNetease 和 ParseYrc 等逻辑移植为 C++。对应文件为 core/music/music_lyrics.cpp、core/dynamic_island/island_model.cpp、apps/shell/{external_lyrics,netease_local_lyrics,ypm_netease}.cpp 以及 platform/windows/dynamic_island/island_window.cpp。Lens 在拖动进度、暂停和重播时重新定位，保留自己的本地文件和请求边界。歌手缺失时要求时长匹配且候选歌手一致。
- 参考 src/BrimDeck.Core/Notices/WindowsNoticeApps.cs 和 WeChatRows.cs，在 notification_receiver.cpp 中适配 AI 来源、可见未读行和迟到的任务栏提醒。`apps/shell/codex_notices.cpp` 参考 `src/BrimDeck.Protocol/AgentHook.cs` 的任务完成与提问提示，改从 Codex 本机主会话的新增事件提取可见回复和问题，按会话归组。Lens 不安装 BrimDeck 的钩子或代理。
- Lens 保留自己的播放来源、提醒接收器、图标和本地设置。未引入 BrimDeck 可执行文件、外部服务、登录组件或对其他客户端的修改。播放器按钮使用系统媒体会话、播放器公开的控件或已注册的网易云 orpheus 协议。微信可见未读摘要由用户单独开启。

## AI 通知身份图标

Lens 参照 BrimDeck 的 IslandNotice.Marks.cs 及 MainWindow.AgentStrip.cs，按已识别的应用来源显示相应图标。BrimDeck 的 Apache-2.0 许可不包含第三方商标图标。此处的五个 PNG 均来自 [LobeHub / Lobe Icons](https://github.com/lobehub/lobe-icons/tree/c71762f85b4eb965f369de91a1063cd5cebbd623/packages/static-png/dark)，随附 LobeIcons-MIT.txt。图标保持原文件内容，仅用于辨识相应应用，各商标归其权利人所有。

| Lens 文件 | 上游文件 |
| --- | --- |
| ai-codex.png | codex-color.png |
| ai-chatgpt.png | openai.png |
| ai-claude.png | claude-color.png |
| ai-cursor.png | cursor.png |
| ai-gemini.png | gemini-color.png |
