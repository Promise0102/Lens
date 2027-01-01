# 棱光互联使用的开源组件

桌面端使用 [WindSend v1.8.1](https://github.com/doraemonkeys/WindSend/releases/tag/v1.8.1) 的 Windows x64 S-Rust 原版。保留标识、托盘和独立配置。随包的 WindSend-MIT.txt 为上游 MIT 许可。发布 ZIP 的 SHA-256 为 4f59c71a32c38b152980245e272e603895298ad01da3ea6aeb93cb03acb15bb5，WindSend-S-Rust.exe 的 SHA-256 为 264032b4f245808ffd9af9197ca31c86b179c5bcd8c80a3dc589559745f42bb4。

安卓客户端基于同一个[上游版本的原生项目](https://github.com/doraemonkeys/WindSend/tree/v1.8.1/android)，提交 4a2780b8a870b8861e05d3af867b845d518333ac。棱光互联采用独立的 cn.lumadesk.windsend 包名与本地签名。保留风传配对、文件收发、快捷操作、加密连接和剪贴板同步协议。新增用户主动开启的后台互联、灵动岛定向文件接收、电脑进度及 Codex 提醒，调整名称和图标。此为独立修改版，未使用 CrossSync 的代码。安卓端没有无障碍服务，也没有请求安装其他应用的权限。

定向文件和提醒组件 LumaDrop 使用 Rust、rustls 和 AWS-LC。随包的 Lens-Rust-LICENSES.txt 列出桌面端 Rust 依赖与许可，源码和构建指南随本地源码包提供。
