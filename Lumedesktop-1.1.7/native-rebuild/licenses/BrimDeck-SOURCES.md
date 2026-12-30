# BrimDeck 音乐与通知界面来源

上游为 [MoFeng2223/BrimDeck](https://github.com/MoFeng2223/BrimDeck/tree/3c2494d965315427f25feaa84560073f6a4c19d6)，使用 Apache License 2.0。许可原文随附于 BrimDeck-LICENSE.txt。

## Lens 的移植与改动

- 参考 src/BrimDeck.Core/MusicLayout.cs、src/BrimDeck.Core/MusicTimelineHold.cs 和 src/BrimDeck/MainWindow.MusicLyrics.cs，将音乐左右分栏、封面与歌名区域、歌词跟随、播放进度和底部控制布局改写为 Lens 原生 C++ 和 Direct2D 实现。相关代码见 music_page.inl、island_window.cpp、caption_clock.h 和 album_palette.h。
- 参考 src/BrimDeck/MainWindow.NoticeColumns.cs、src/BrimDeck/MainWindow.NoticeSessions.cs 和 src/BrimDeck.Core/Notices/RowBatches.cs，将详情、会话分组、筛选和滚动布局改写在 notice_columns.h 和 island_window.cpp 中。Lens 仅接入微信、QQ 和原有提醒，并加入窄屏切换与会话内隐私处理。
- Lens 保留自己的播放来源、提醒接收器、图标和本地设置。未引入 BrimDeck 可执行文件、外部服务、登录组件或对其他客户端的修改。播放器按钮只使用系统媒体会话或播放器已公开的控件。微信可见未读摘要由用户单独开启。
