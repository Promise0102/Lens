# Lens Rust 迁移交接

> 这里保留迁移期间的开发记录。首个整合到主分支的 Rust 发行版为 [Lens 1.1.7.25](https://github.com/Promise0102/Lens/releases/tag/v1.1.7.25)，搭配已签名的棱光互联 1.8.2。下文的版本号、签名状态和测试结论仅对应各轮开发快照。

`refactor/rust-all` 从 `main` 的 `3509d0b` 分出。本地开发版已完成下列离线验收，仍有 C++、Kotlin 和 Compose 参与运行。开发包未部署到在用桌面或手机。

## 第 15 轮 · 原生界面与跨端验收

本轮以 `883c6dd` 为基线。桌面文件版本保留 1.1.7.24，安卓版本保留 1.8.1（1080200），请通过文件名中的 Rust-dev 与旧架构正式版区分。交接时的原始记录保留在下方。

- **管理中心**　产品入口只编译原生管理器，浏览器验证宿主和已停用的旧便签页面改为显式选配。管理页与恢复副本各使用相同的 190 项资源，校验损坏时从副本恢复。保留旧界面脚本供开发测试。剪贴板支持计数刷新、滚轮选择、双栏预览、选中色和外观调整。窗口完全遮挡期间，空剪裁区不会被误报为绘制失败。
- **桌面组件**　性能与黄历的面板事件通过 Rust 弱引用回到会话，保留断开后的安全路径。覆盖暂停时停止不需要的性能采样和图标收纳动画。Dock 隐藏后也能停用动画服务，旧异步任务完成后重新检查近期目标状态。
- **剪贴板**　灵动岛记录的 CBOR schema 1 编解码由 `rust/lens-core/src/island/clipboard/codec.rs` 负责。Windows 端保留 DPAPI、图片处理和文件提交。短按或长按 Ctrl+V 使用单独的内存记录，不会写入这份持久化历史。
- **WiFi**　原生登录、桌面卡片及系统监控、高级网络、短信管理、流量统计四个只读页面不再初始化 WebView2。默认不保存原生会话。只有选择完整操作才载入原有兼容页。没有改动路由器提供给普通浏览器的界面。
- **安卓互联**　同步页由 Rust 判断操作可用性与设备归属。权限回调返回时检查当前设备和会话。后台服务在使用、状态变化和重连时复查通知许可。Kotlin 继续承接 Android 服务、系统授权与界面交互，Compose 仍参与渲染。
- **升级保护**　安装器只对已知正式版哈希完全一致的旧浏览器加载组件及旧 Brim 执行归档，保留用户修改过的文件。测试不会运行正式桌面，也不会发布或安装到用户目录。

### 离线验证记录

| 范围 | 结果 |
| --- | --- |
| Windows Rust | lens-core 467、lens-widget-ui 88、lens-shell 125、Brim 35、图标宿主 9 项均通过 |
| Windows 原生 | 62 项 CTest 通过。另测面板保存失败、回滚、重新打开，及 130 项静音 PCM 检查 |
| 界面 | 63 张合成界面图分两轮回放，使用固定测试时钟，逐张 SHA-256 一致。未截取真实桌面 |
| 剪贴板和互传 | 130 项按键与释放路径、滚轮、隐私过滤、50 条上限、四种材质及焦点变化通过。旧 CBOR 与 Rust 双向互认、图片分离、DPAPI 和损坏重试通过。JVM 模拟手机和本机 Rust 服务的回环互通通过 |
| WiFi | 28 项单元测试、17 项隔离测试及手动兼容页模拟回归通过 |
| 安卓 | 204 项 Rust 测试、应用层 73 个类的 590 项 JVM 测试通过，另测 JNI 内存互通。四种 ABI 各 123 个 JNI 导出与 R8 后 DEX 声明匹配，64 位原生库及 APK 对齐检查通过 |
| 安装器 | 六项测试通过，包含实际安装包内嵌 ZIP 对比、干净安装、旧公开版副本升级、故障注入、恢复、重复安装与配置保护 |

原生管理器单独测试进程连续打开三次，私有提交量约 12–13 MiB。关闭后约 5–7 MiB。只测管理器及其依赖，未启动完整桌面服务。该指标不能代表整机总占用或与旧版的内存差额。

### 复测和实机边界

在干净的 Windows x64 构建环境按 [构建说明](BUILD-LOCAL.md) 准备 Rust 和 MSVC，先构建 LumaDrop，再配置 `windows-release`，启用 `BUILD_TESTING` 并保持 `LENS_WEBVIEW_VERIFICATION=OFF`。运行 `simulation/native-acceptance.ps1` 可复测选定的原生用例。使用单独构建目录开启网页验证，避免桌面测试与兼容性测试混用资源。安装器验收可额外传入 `-PreviousPackage`，仅接受原公开版本的免安装包副本。

真实系统托盘、全屏游戏、音频与播放器、手机互传、通知授权撤销、锁屏保活、输入法和无障碍、路由器原生登录以及多屏热插拔仍需实机确认。当前验证覆盖模拟设备、临时文件、回环连接和非输入桌面，不访问个人剪贴板、短信或配对记录。本轮不声称所有平台代码已经改为 Rust。

## 历史交接基线

GitHub 分支用两笔快照交接代码，第三笔提交只添加本说明。第一笔 [`cc0804e`](https://github.com/Promise0102/Lens/commit/cc0804eeb3451d772d5f07e8dffc6ef82ba3ce84) 对应第 13 轮完整离线快照。第二笔 [`a096e80`](https://github.com/Promise0102/Lens/commit/a096e80be69369b40a92071d6bb59289024de1ca) 汇总第 14 轮的 19 笔本地代码提交，是交接时的最新代码。协作者可直接[比较两笔快照](https://github.com/Promise0102/Lens/compare/cc0804eeb3451d772d5f07e8dffc6ef82ba3ce84...a096e80be69369b40a92071d6bb59289024de1ca)，无需本地开发历史。

## 切换到迁移分支

首次接手时，在仓库根目录执行以下命令。仅检出 `main` 看不到此次迁移。

```sh
git fetch origin refactor/rust-all
git switch --track origin/refactor/rust-all
```

如果本地已有同名分支，执行上面的 `git fetch` 后改用 `git switch refactor/rust-all`，再执行 `git merge --ff-only origin/refactor/rust-all`。若无法快进，先核对本地提交和远端差异。

## 第 13、14 轮验收范围

| 版本 | 已核对 | 尚未核对 |
| --- | --- | --- |
| 第 13 轮 `cc0804e` | 最近一次完整离线快照。Windows 有 695 项生产 Rust 测试、64 项原生测试和 7 项补充检查、30 组回放。62 张离屏图中 60 张逐字节一致，另 2 张仅时钟数字变化。Android 通过 198 项 Rust 和 318 项选测 JVM 测试，核对 R8、4 种 ABI 和 123 个 JNI 入口。未签名开发包核对了 1,584 个条目。 | 未安装、未实机验收。系统托盘、真实播放器和音频设备、系统权限、手机与电脑互传、升级与回滚仍待验证。 |
| 第 14 轮 `a096e80` | 仅完成下列分项验证。 | 未对同一提交重跑整套构建、跨端回归和封包。第 13 轮产物不能代表分支最新代码。 |

- **Windows**　WinRT 通知接收、授权和撤销流程用模拟数据验证。提醒音效通过 7 项 Rust 测试和 130 项静音检查。颜色、位置选择器以及性能、黄历和组件实例做过隔离检查。性能测试曾一次超过 1.5 秒，随后连续 7 次及最终复测通过。黄历测试中的 LumeGlass 设备共享与最终释放断言未在真实桌面验证。
- **Android**　首页、历史、设置和输入控件更新后通过 203 项 Rust、324 项选测 JVM 测试及 Release Kotlin 编译、预览与字节码检查。尚未重建 R8 和四架构 APK。主界面切换尚未完成，仍有 39 个生产文件包含 `@Composable`，SQLite 存储、后台同步和协议调度仍有 Kotlin 实现。未验证的同步页草稿未入库。
- **依赖**　本轮只为 Windows 预置 `minicbor 2.3.1` 和内存 API。已核对锁、包校验值与许可。剪贴板持久化仍使用现有实现。

## 第 14 轮原始接手顺序

1. **先复核分支。** 用 `git diff --stat cc0804e..a096e80` 查看增量。各平台用同一提交和 [Cargo.lock](rust/Cargo.lock)，给每个工作树单独的 Cargo target、CMake 和 Gradle 输出目录。跨工作树复用 target 曾导致误用旧版 `lens-core`。保留仓库目录结构，[消息编号](rust/lens-widget-ui/src/messages.rs) 编译时直接读取四个原生协议头。
2. **Windows 桌面。** 从 [原生工程](Lumedesktop-1.1.7/native-rebuild/) 下的 `platform/windows/dynamic_island/island_tools_data.cpp`、同名头文件和 `island_clip_store.h` 开始，对照 [剪贴板规则](rust/lens-core/src/island/clipboard.rs)。先用合成数据验证旧版 CBOR schema 1 双向兼容、DPAPI、隐私排除标记、图片独立存储、失败重试和历史上限。再处理同目录 `island_window.cpp` 及 `apps/shell/{dynamic_island_session,dock_session,organizer_session}.cpp`。保留多屏销毁、暂停响应、歌词和拖放回归。
3. **Windows 管理页与组件。** [lens-shell](rust/lens-shell/src/) 负责入口、托盘、管理页和桌面调度，[lens-core](rust/lens-core/src/) 承载业务规则，[lens-widget-ui](rust/lens-widget-ui/src/) 负责原生绘制和窗口交互。对照 `apps/shell/widget_panel.h`、[面板模型](rust/lens-core/src/widgets/session/panel.rs) 和 [窗口实现](rust/lens-widget-ui/src/canvas/desktop/panels.rs)，逐项核实仍由旧宿主执行的窗口与设置逻辑。
4. **Android。** 从 [应用入口目录](WindSend-Android/app/src/main/kotlin/com/doraemon/windsend/) 的 `MainWindow.kt`、`MainAppContent.kt` 跟踪导航，接着检查 `ui/sync/ClipboardSyncScreen.kt`、`shortcut/*Editor*.kt` 和 `ui/rust/` 下的 `RustWidgets.kt`、`RustSheet.kt`、`RustLayout.kt`、`RustStack.kt`。对照 [Rust 界面](rust/lumalink-android/src/ui/) 和 [JNI 桥](rust/lumalink-android/src/bridge.rs)，复核输入法、无障碍、权限撤销和返回栈。
5. **服务与封包。** [LumaDrop](rust/lumadrop/) 按[互传协议](LumaDrop/PROTOCOL.md)与 Android 对接。[Brim](rust/lens-brim/src/) 随桌面程序构建为进程内 DLL，处理播放、歌词和通知。[WiFi](rust/lens-mifi/src/) 负责设备界面与通信，路由器限制 WebAssembly 时新短信高亮停用。[安装器](rust/lens-installer/) 需由 [打包脚本](installer/build.ps1) 嵌入 ZIP 和资源。统一验收时另测安装、升级、回滚和真实设备。

## 第 14 轮复现与定向检查

从仓库根目录、干净的独立工作树运行。按 [总构建说明](BUILD-LOCAL.md)、[Windows 环境](Lumedesktop-1.1.7/BUILDING.md)、[Android 环境](WindSend-Android/BUILD-LOCAL.md) 和 [WiFi 环境](MiFi-client/README.md) 准备依赖。使用 PowerShell 7、VS 2022 x64 开发环境、CMake、Ninja、Rust 1.88+。Android 另需 JDK 22、SDK 36、NDK、cargo-ndk 和四架构标准库。WiFi 另需同版本 `wasm32-unknown-unknown` 标准库。

先按锁文件预取依赖，再运行以下选测。离线时跳过已完成的 `cargo fetch`。这些命令只覆盖部分回归。

```powershell
$env:CARGO_TARGET_DIR = Join-Path $PWD 'rust\target'
$win = 'x86_64-pc-windows-msvc'
cargo fetch --manifest-path rust/Cargo.toml --locked --target $win --target aarch64-linux-android --target armv7-linux-androideabi --target i686-linux-android --target x86_64-linux-android
cargo test --manifest-path rust/Cargo.toml --locked --offline --release --target $win -p lens-widget-ui -p lens-core --lib
cargo test --manifest-path rust/Cargo.toml --locked --offline -p lumalink-android
.\LumaDrop\build.ps1 -TestOnly
.\MiFi-client\build.ps1 -TestOnly
```

构建时先生成互传组件。LumaDrop 脚本会更新宿主的 `drop_hash.h`，提交前检查生成差异。以下 Android 命令只生成未签名版本。Windows 开启测试，定向执行私有消息编号与静音音效检查。

```powershell
.\LumaDrop\build.ps1
.\WindSend-Android\Build-Android.ps1 -Unsigned
.\MiFi-client\build.ps1
.\prepare-explorer-glass.ps1 -VerifyOnly
Push-Location .\Lumedesktop-1.1.7\native-rebuild
try {
    cmake --preset windows-release -DBUILD_TESTING=ON -DLUME_NOTIFICATION_IDENTITY=OFF
    cmake --build --preset windows-release --target LumeShell LumeIconHost lume-private-messages-test lume-island-notification-audio-test --parallel 6
    ctest --preset windows-release -R '^lume-(private-messages|island-notification-audio)-test$' --no-tests=error
} finally { Pop-Location }
```

Android 的 JNI 内存流测试、JVM 选测见[手机端说明](WindSend-Android/BUILD-LOCAL.md)。做真实系统验证前使用独立测试环境和合成数据，避免操作在用桌面、剪贴板、通知或已配对设备。
