# Lens 构建说明

## 1.1.7.26 发行版构建前检查

本版更新了 Dock 托盘面板和灵动岛的渲染策略。请同时构建主程序与玻璃组件，打包时使用同一输出目录。Windows 1.1.7.26 随附棱光互联 1.8.2。当前安卓源码单独发布为 Lens 1.8.4，版本代码为 1080203。请用原应用签名构建手机端以保留配对。桌面端和手机端使用同一版本的定向投送协议。风传本身保持上游版本。

模拟验证可用 simulation/link-host/run.ps1、simulation/link-host/receive.ps1、simulation/island-link/run.ps1、simulation/paste-popup/preview.ps1 和 simulation/drop-interop/run.ps1。运行 `.\simulation\paste-popup\worker.ps1` 可编译并执行快捷键和浮窗工作线程测试，不访问系统剪贴板。

旧版浏览器回归可用 Node 运行 `node simulation/link-ui/test.cjs`，检查内置页面的剪贴板卡片、记录上限、外观设置与滚轮预览。重置雷达可用 `simulation/reset-radar` 中的 parse.ps1、schedule.ps1、forecast.ps1 和 island.ps1 分别核对预告解析、旧缓存升级、离屏排版和灵动岛交互。测试默认使用模拟输入。

以下命令均以源码根目录为起点。先准备手机互联组件并核验系统玻璃便携目录，再执行桌面端的 CMake 配置和编译。最终整理发行目录时使用全新的输出文件夹，不能使用已经运行过的便携副本，以免混入个人配置、日志或缓存。

```powershell
.\prepare-explorer-glass.ps1 -VerifyOnly
```

## 桌面端

Rust 工作区采用 2024 版。构建所有成员需 Rust 和 Cargo 1.88 或更高版本。Windows 桌面端需要 x86_64-pc-windows-msvc 工具链，以及下文的 x64 开发者环境。可通过 [Rust 官方工具链](https://rust-lang.org/tools/install/) 获取。桌面核心沿用仓库 [AGPL-3.0](LICENSE) 许可，[Rust 编译器和标准库](https://github.com/rust-lang/rust#license) 采用 MIT 或 Apache-2.0 许可，第三方组件按各自许可使用。

Windows 的入口、单实例、隐身启动和托盘消息循环由 `rust/lens-shell` 管理。CMake 将该库和 `lens-core` 一并链接进 Lens.exe，沿用原生窗口和服务，保留应用清单、图标与版本资源。运行启动测试无需打开 Lens 实例。

在仓库根目录执行以下命令。锁定的 `zip 9.7.3` 和 `sha2 0.11.3` 均要求 Rust 1.88。首次运行 `cargo fetch` 会按锁文件准备 Windows 依赖，后续可离线测试。CMake 单独构建面向 x64 的静态库，并把产物放在当前配置的构建目录中。

```powershell
rustc -vV
cargo fetch --manifest-path rust/Cargo.toml --locked --target x86_64-pc-windows-msvc
cargo test --manifest-path rust/Cargo.toml --locked --offline --target x86_64-pc-windows-msvc
```

设置页面由 rust/lens-shell/src/ui 提供，管理中心使用 Win32 消息循环和原生绘制。默认配置 LENS_WEBVIEW_VERIFICATION=OFF，Windows 管理器只打包 ui/assets 下的原生资源，并使用内置 SHA-256 清单校验和恢复。测试时可用 BUILD_TESTING=ON，运行 lens-native-manager-test 与 lume-ui-integrity-test，验证隔离桌面上的关闭与重开、窗口缩放、遮挡恢复和资源修复。

复测旧网页时单独配置一个构建目录，传入 -DBUILD_TESTING=ON -DLENS_WEBVIEW_VERIFICATION=ON。此模式需要 WebView2 SDK。生成的 home-model.js 供旧网页比对使用，可用 cargo run --manifest-path rust/Cargo.toml --locked -p lens-shell --bin home_view 更新。不要将验证目录交给 package-local.ps1。

Lume 客户端来自 https://github.com/HloongDev/Lumedesktop/tree/v1.1.7 。本地改动包括桌面美化首页的两个独立开关、Dock 中键关闭、MiFi 液态玻璃桌面组件、四个管理入口、独立设置目录、移除 Lume 账号和应用更新服务。上游修订见 Lumedesktop-1.1.7/SOURCE-REVISION.txt。客户端原始许可保留。

使用 Visual Studio 2022 x64 开发者控制台，按 Lumedesktop-1.1.7/BUILDING.md 准备 MSVC、Windows SDK、CMake 和 Ninja。进入 Lumedesktop-1.1.7/native-rebuild 并执行

```powershell
cmake --preset windows-release -DBUILD_TESTING=OFF -DLUME_NOTIFICATION_IDENTITY=OFF
cmake --build --preset windows-release --target LumeShell LumeIconHost --parallel 6
```

发行件使用 Windows SDK 10.0.22621.0 和 MSVC 14.44。若已有同版本原版安装，可以在配置时传入 `-DLUME_LOCAL_COMPANION_DIR=D:/Lume` 复用原版 32 位最小化动画辅助文件。未指定时按上游流程由 x86 工具链生成。独立工具链可设置 LUME_LOCAL_MSVC、LUME_LOCAL_SDK 指向工具集及 Windows Kits/10 的根目录。

在 x64 MSVC 和 Windows SDK 环境中进入 MiFi-client，运行 build.ps1 离线测试并编译 rust/lens-mifi，生成 dist\WiFi.exe，然后用 package-local.ps1 整理安装目录。MiFi-client/upstream/web 保留 UDX710 管理端源码。随包提供了由 tools/pack-preview.mjs 生成的离线预览与声明文件，重新构建预览的步骤见 MiFi-client/README.md。桌面卡片的同步数据仅通过同用户、同会话的本机命名管道传递。图标资源随源码打包，Lume 桌面端图标源文件是 Lumedesktop-1.1.7/native-rebuild/packaging/lume-local.svg。WiFi 组件单独使用 MiFi-client/src/Lume-MiFi.svg。用已安装 sharp 的 Node.js 运行 MiFi-client/tools/make-icon.cjs 可重新生成两个程序各自的 ICO 和 Lume 关于页面图标。

LumeShell 是内部 CMake 目标名，产品文件为 Lens.exe。Lens已移除壁纸播放、远程目录和在线音乐运行库下载链，原版壁纸运行库不参与打包。源码版不含个人数据、编译器或 SDK。

## 手机互联构建顺序

先在源码根目录执行下列两步，再配置和编译桌面宿主。LumaDrop 的源码在 rust/lumadrop，使用 Rust MSVC x64、CMake 和 rustls 默认的 AWS-LC 后端。首次构建请运行 `cargo fetch --locked --manifest-path rust/Cargo.toml --target x86_64-pc-windows-msvc`。脚本离线运行合成测试，生成 LumaDrop/dist/LumaDrop.exe，并将其 SHA-256 写入宿主的 drop_hash.h。仅运行测试可加 `-TestOnly`。package-local.ps1 会从本地 Cargo 缓存收集 Windows 生产依赖的许可文本。

Android 使用 JDK 22、Gradle 9.5.0、Android SDK 36、Build Tools 36.0.0 和 AGP 9.3.1。另需 Android NDK、cargo-ndk 和四个 ABI 的 Rust 标准库。请先按 [手机端构建说明](WindSend-Android/BUILD-LOCAL.md) 准备开发环境。桌面端整理完整发行包时会同时收集 Windows 和 Android 的 Rust 许可。首次打包请在源码根目录执行下列 `cargo fetch` 命令，即使手机端在另一台机器构建也需缓存这些依赖。使用自己的签名构建时，不能直接覆盖本次签名的手机安装包。

```powershell
cargo fetch --manifest-path rust/Cargo.toml --locked --target x86_64-pc-windows-msvc --target aarch64-linux-android --target armv7-linux-androideabi --target i686-linux-android --target x86_64-linux-android
.\LumaDrop\build.ps1
.\WindSend-Android\Build-Android.ps1
```

安卓构建默认生成 `WindSend-Android/dist/Lens-1.8.4-Android.apk`。若要复现 Windows 1.1.7.26 的完整发行包，请使用 [v1.1.7.26 标签](https://github.com/Promise0102/Lens/tree/v1.1.7.26) 的源码和随附的 1.8.2 APK。两个版本的文件名和校验值不同。

WindSend 官方 Rust 版的文件和校验值见 third-party/WindSend-1.8.1/SOURCES.md。打包脚本仅复制其中明确列出的程序、图标和许可。正式包不含个人签名密钥、设备凭据、日志、聊天记录或模拟数据目录。Windows 的互联入口与灵动岛均保留原生执行路径。触发后只向用户指定的手机在线连接传输已明确拖入的本地文件，手机不能请求任意电脑路径。

simulation/link-host/run.ps1 和 simulation/island-link/run.ps1 分别测试隔离进程和离屏灵动岛。在 PATH 中准备 JDK 11 以上版本的 java 和 javac 后，运行 `simulation/drop-interop/run.ps1`，让 JVM 模拟手机与 Rust 服务在回环地址上校验证书、传输文件和通知。测试使用临时签发的证书与合成数据。安装 Node.js、Playwright 和 Microsoft Edge 后运行 node simulation/link-ui/test.cjs 可检查互联设置。LumaDrop/PROTOCOL.md 列出定向传输、进度和 Codex 提醒协议。本地 Codex 日志格式变化时需要复核识别规则。

## 外接屏识别和主页背景

主程序和离线安装器版本为 1.1.7.24，随包的 WiFi.exe 沿用 1.1.7.14。DXVA2 成功枚举的首个物理显示器句柄可能为零。本版通过实际读取到的亮度和量程判断设备可用性，并保留亮度为 0% 的有效屏幕。新增的模拟用例覆盖零句柄、两种亮度接口和断开后的写入保护。内置屏和外接屏各自显示滑块。仅在检测到至少两台可调外接屏时提供外屏联动。管理窗口的「设置 → 背景」保存材质和透明度，默认液态玻璃、100%，0% 仅显示主题底色。旧版仅有 transparency 字段的配置按 100 减去原值迁移。

构建桌面端后，在源码根目录的 Visual Studio x64 开发者 PowerShell 中运行以下模拟检查。主页设置测试需安装 Node.js、Playwright 和 Microsoft Edge。

```powershell
.\simulation\brightness-hardware\run.ps1
.\simulation\brightness-actions\run.ps1
.\simulation\home-opacity\settings.ps1
node .\simulation\home-opacity\test.cjs --built
```

前两项用模拟显示器和离屏控制中心检查亮度接口、分屏调节、外屏联动、断开与重新连接。后两项在隔离配置目录和合成背景下检查透明度的读写、实时预览和恢复默认值。发行源码只收录这些测试的脚本和代码，不收录生成的截图、临时配置和测试程序。

## 系统背景、滚动歌词与离线安装

系统玻璃使用独立的 [Windhawk 2.0.0-beta.1 便携版](https://github.com/ramensoftware/windhawk/releases/tag/2.0.0-beta.1)，收录 [ZenDesktop v5.3.0](https://github.com/Liset999/ZenDesktop/releases/tag/v5.3.0) 的四个模块。1.1.7.16 将界面拆为六个开关，分别管理开始菜单、文件资源管理器、通知中心、Windows 设置、搜索、快速设置。配置中的位值依次为 1、2、4、8、16、32。旧版的两个组合开关分别拆为同值的独立开关。默认样式按 [ZenDesktop 原版部署配置](https://github.com/Liset999/ZenDesktop/blob/v5.3.0/deploy.ps1) 分区设置，资源管理器跟随系统配色，透光度为 77%。切回原版样式保留开关。程序不修改 Windows 主题。

组件目录 [third-party/ExplorerGlass](third-party/ExplorerGlass/README.md) 包含四份上游原始源码、便携版使用的源码副本、四个 x64 模块、两份 GPLv3 许可和上游完整源码链接。若重新编译任何模块，应先运行 `prepare-explorer-glass.ps1` 生成 `explorer_glass_files.h`，再构建主程序。`package-local.ps1` 会核对四份配置和文件清单，`make-release.py` 对便携包和源码包分别校验模块版本、作用范围、DLL、原始源码与配置文件的一致性。发行包包含 31 个运行文件，去除独立管理界面、专用工具宿主和备用运行库。面板由主程序提供。

图标收纳只显示用户创建的分类。旧版自动收纳桌面组留在内部配置中，移除最后一个窗口后显示空态和创建入口。升级不会自动移动桌面文件，也不会重新填充默认组。

多窗口原生测试运行 simulation/organizer-multi/run.ps1。simulation/backdrop-test/run.ps1 验证灰条回归，同目录下的 settings.ps1 检查旧配置迁移、六个开关、模式、透光度和还原。styles.ps1 在独立副本中检查样式设置。构建后分别运行 node simulation/organizer-ui/test.cjs --built 和 node simulation/system-glass-ui/test.cjs --built 可复核收纳及玻璃设置页面。这些测试只使用模拟内容。

旧的 simulation/manager-memory 目录用于显式开启网页验证时的历史比对。新版原生入口用 ctest --preset windows-release -R "^lens-native-manager-test$" -V 记录三次打开和关闭时的进程工作集、私有提交量及就绪时间。结果只代表隔离的管理窗口。

灵动岛在原生窗口中处理本地时间轴和可见字幕。netease_local_playback.cpp 和 netease_visible_lyrics.cpp 只读取网易云本机可访问的信息，netease_local_lyrics.cpp 只在指定的本地目录匹配文件。没有额外歌词窗口或本地监听端口。旧版显示偏好兼容读取。

完成上述桌面端和 WiFi 客户端构建后，在源码根目录使用 PowerShell 7、Python 3.12、Rust 1.88 或更高版本和 x64 MSVC 开发者环境构建发行包。请确保 Windows SDK 的 `rc.exe`、MSVC 的 `link.exe` 及 `cargo.exe` 均可用。离线安装器由 `rust/lens-installer` 构建，`installer/build.ps1` 将原 ZIP、图标、对话框和清单嵌入 x64 EXE。交付时使用该脚本的输出文件，单独执行 `cargo build` 生成的程序不含安装包。升级时保留用户数据并备份被替换的程序文件。旧版停用组件只有在 SHA-256 与已发布版本一致时才会移入备份。

```powershell
$out = (Get-Location).Path
$widget = "$out\Lumedesktop-1.1.7\native-rebuild\platform\windows\widget_ui"
$notices = "$out\export-1.1.7.26\notices"
New-Item -ItemType Directory -Path $notices -Force | Out-Null
Copy-Item -LiteralPath "$widget\LICENSE" -Destination "$notices\WidgetUI-LICENSE.txt"
Copy-Item -LiteralPath "$widget\SOURCES.md" -Destination "$notices\WidgetUI-SOURCES.md"
# 默认使用 windows-release 预设的输出。自定义构建可追加 -BuildDir 并指定包含 Lens.exe 和 Brim 的目录。
.\package-local.ps1 -ExistingLume $notices -OutputRoot "$out\export-1.1.7.26"
py -3.12 .\make-release.py app --out "$out\release"
.\installer\build.ps1 -Package "$out\release\Lens-1.1.7.26-Windows-x64.zip" -Output "$out\release\Lens-1.1.7.26-Setup-x64.exe"
py -3.12 .\make-release.py source --out "$out\release"
```

运行 simulation/visible-lyrics/run.ps1、simulation/lyrics-island/playback.ps1、simulation/lyrics-island/settings.ps1 和 node simulation/lyrics-island/ui.cjs --built 执行离线验证。

运行 `.\installer\self-test.ps1` 验证两种 ZIP 打包、混合编码文件名、安装窗口控件、旧版迁移、玻璃修复、备份回滚和文件冲突。脚本在临时目录生成无入口点的模拟程序和临时快捷方式，不启动安装器或改写实际桌面。若要同时只读核对本次构建的 Lens.exe 版本资源，可先将 `$env:LENS_TEST_LAUNCHER` 指向其绝对路径。

## 1.1.7.4 内存优化

主界面按需初始化繁中转换器、天气索引、媒体辅助和消息线程，回收闲置的启动台、Dock 预览、图标和过渡画布。背景首帧改用受限文件流和解码器缩放。WiFi 后台在初始化会话后释放浏览器，管理窗口在用户请求时再加载。卡片与窗口使用 rust/lens-mifi 的三条消息摘要及高亮基线。卡片同步只允许同源固定接口与内置预览，传输层不将明文会话写入磁盘。

WiFi 客户端编译时内嵌 vendor/preview.json。MiFi-client/tests/check.ps1 核对脚本语法，使用临时目录和回环地址测试旧设置、卡片摘要、模拟 API 及取消请求。添加 -Window 后会以 LUMADESK_SIMULATION 编译原生接收端，在独立用户数据目录测试隐藏的 WebView2、四页切换和卡片生命周期。simulation/measure-card.ps1 仅供 -Fixture 与模拟接收端配套使用，统计 WiFi 子进程组的私有工作集及提交量。程序对比应在相同环境、相同的模拟数据和时间点进行。

## 1.1.7.3 静态背景、材质与静默同步

管理中心用 Rust 绘制并通过 DWM 合成。旧版网页验证代码仅在显式开启验证选项时编译。

WiFi 小窗和控制中心使用玻璃作用域 16、17。WiFi 卡片、设备登录与只读面板通过 WinHTTP 工作。只有用户点击「完整操作」才会打开内嵌网页。-Fixture 使用隔离数据与独立管道。

## 1.1.7.2 设备电量和短信用例

Windows 版直接链接 vendor/wireless-battery 下的 HID、VGN、MCHOSE 和 AULA 代码。详见该目录的 SOURCES.md。控制中心的后台读取、缓存和视图在 platform/windows/control_center 中。控制中心和展开的灵动岛性能组件共用外设电量缓存。真实键鼠查询使用指定的厂商管理接口，未使用全设备自动探测。

可在已配好 MSVC 的 PowerShell 中运行 native-rebuild/tests/peripherals/check-cache.ps1、render-control.ps1 与 simulation/render-card.ps1 复现离屏模拟。render-control.ps1 默认使用模拟电量，显式加 -Battery 后才通过产品代码查询匹配的实物接收器。短信模拟不连接路由器。

## Lens 图标与升级

用 Node.js 和 sharp 运行 native-rebuild/tools/render-lumadesk-identity.mjs，从 packaging/LumaDesk.svg 生成 Windows 多尺寸图标和灵动岛单色标志。原版 Lume 许可及第三方署名保留。桌面程序改为 Lens.exe，主程序保留旧版本内部的通信标识以兼容数据。任务栏助手为 LensTaskbar.exe。

## 本机任务栏与重置雷达

中键关闭使用系统任务栏公开的无障碍按钮身份。运行 simulation/taskbar-middle/run.ps1 验证目标匹配、操作取消与开关逻辑。inspect.ps1 为只读诊断。

重置雷达使用 [AIHOT 公开接口](https://aihot.news/agent?tab=api)，分别获取 Codex 和 Antigravity 的历史数据以统计近 90 天自动重置次数。两份快照独立保存条件请求标识，数据目录只写入显示摘要和刷新信息。协议及使用范围见 [AIHOT 使用规则](https://aihot.news/terms)。发行文件不内嵌原始日历、帖子或缓存。

构建后运行 simulation/reset-radar 下的 parse.ps1、schedule.ps1、island.ps1。测试使用模拟内容及隔离窗口，不需要用户账号。

## 歌词回归测试

在线歌词移植自 ypm-plugin-netease 的文本子集。源码、适配说明和许可分别位于 apps/shell/ypm_netease.cpp、licenses/ypm-netease-SOURCES.md 和 licenses/ypm-netease-LICENSE.txt。使用 simulation/online-lyrics/lookup.ps1 及 simulation/lyrics-island/settings.ps1 验证模拟接口与偏好设置。歌词界面在构建后运行 node simulation/lyrics-island/ui.cjs --built。

通知隔离回归使用 simulation/message-popup/receiver.ps1、history.ps1、banner.ps1 和 columns.ps1。用 simulation/message-popup/codex.ps1 在临时 CODEX_HOME 中测试任务完成回复、同步和异步提问、会话分组、去重及关闭预览。磁贴使用 simulation/tile-snap/run.ps1、window.ps1 和 check-entries.ps1。上述测试使用本地合成输入，不需要用户的聊天内容或歌曲。

## 原生灵动岛验证

音乐和通知交互的来源及改动见 licenses/BrimDeck-SOURCES.md。完成 Release 编译后，下面的夹具仅使用合成数据。可在项目根目录执行 simulation/player-icon/music-view.ps1 和 simulation/message-popup/columns.ps1 生成离屏预览。simulation/lyrics-island/clock.ps1、simulation/lyrics-island/playback.ps1、simulation/lyrics-probe/media-choice.ps1、simulation/message-popup/receiver.ps1 分别验证时间轴、播放状态、媒体选择和通知解析。进入 native-rebuild 后运行 node --test ui/tests/island-notifications.test.js 验证设置协议。验证界面不需要启动真实客户端或访问私人通知。

### BrimDeck 模块

Brim 的播放状态、播放器交互、歌词解析、歌曲匹配、封面缓存、事件订阅和已授权会话列表由 Rust 实现。CMake 在构建 LumeShell 时自动构建 `lens-brim`，也可单独构建此目标。打包时保留与 Lens.exe 同级的 Brim 目录及其中的 `lens_brim.dll`。该模块已移除 .NET SDK、桌面运行时和托管宿主依赖。

运行 `cargo test --manifest-path rust/Cargo.toml --locked -p lens-brim --target x86_64-pc-windows-msvc` 验证合成数据上的解析、时序和通知。Release 构建后，运行 `simulation/online-lyrics/lookup.ps1` 和 `simulation/message-popup/receiver.ps1` 验证原生调用。两套夹具仅使用人工数据，并检查进程未加载 hostfxr 或 CoreCLR。

消息接入由 `platform/windows/dynamic_island/notification_receiver.cpp` 负责。Windows 通知监听已获授权且常规通知回调不可用时，`rust/lens-brim/src/subscription.rs` 只订阅当前用户后续收到的事件标识。用户身份无法确认或订阅失败时，沿用现有轮询。按事件定位单条通知时，需同时核对通知 ID 和应用标识，再读取已开启来源的正文。该路径不读取 Windows 通知数据库，不修改客户端。微信公开会话列表使用单独授权。Codex 本机任务由 `apps/shell/codex_notices.cpp` 处理，不依赖事件订阅和手机互联。

`dynamic_island_session.cpp` 按实际消息条数限制微信、QQ 和 AI 的内存列表。默认各 5 条，取值 1–15。「全部」只做汇总。写入提醒历史时跳过聊天通知，加载时移除旧版遗留的聊天占位记录。验证时可用 `simulation/message-popup/history.ps1` 和 `columns.ps1` 检查留存、分组及显示。

## 1.1.7.24 全屏与透明任务栏验证

从 native-rebuild 的测试构建运行 lume-capture-overlay-test、lume-window-layer-policy-test 和 lume-desktop-occlusion-test。分别覆盖前台未切换的截图工具、游戏状态切换与普通窗口遮挡。设置页测试为 ui/tests/application-settings-fullscreen.test.js。simulation/taskbar-middle/backing.cpp 使用内存画布模拟隐藏的 XAML 桥、任务栏展开、中央兼容图标带和托盘。运行日志中的 taskbar-backing 只记录数量及处理结果，不采集屏幕内容。处理成功只能表明绘制请求已生效，视觉效果需要在目标 Windows 桌面复核。


## 1.1.7.24 取色与长按粘贴验证

在源码根目录使用 MSVC x64 环境运行 simulation/player-icon/run.ps1 和 music-view.ps1，验证中性色、低饱和封面和独立、组合音乐布局。simulation/paste-popup/worker.ps1 使用模拟消息、键盘及剪贴板，覆盖真实选择逻辑。该目录的 window.ps1 会在隔离的非输入桌面验证置顶、非激活和空态，preview.ps1 单独验证各种显示位置及材质。以上测试不读取用户剪贴板。

## Rust 开发包验收

先用同一份 Cargo.lock 编译 LumaDrop、安卓四架构、WiFi 和 Windows 桌面。原生测试应使用独立桌面和临时目录。测试构建中可用 ctest --preset windows-release -R "^(lens-native-manager|lume-(ui-integrity|island-clip-store|private-messages|island-notification-audio))-test$" --no-tests=error。灵动岛的 CBOR schema 1 用合成的老版本数据验证，Windows 负责 DPAPI、WIC 和文件提交。

使用 installer/self-test.ps1 -Package <免安装版绝对路径> -Setup <安装包绝对路径> 进行验收。测试仅映射安装包资源，并在新建的专用临时目录中核对实际 ZIP、模拟配置保留、故障中断与回滚。省略两个参数时只做基础模拟回归。安卓构建与签名请参阅 WindSend-Android/BUILD-LOCAL.md。


运行 `simulation/native-acceptance.ps1` 可构建并执行 62 项原生用例，再单独运行面板离线设置测试。传入 `-RunOnly` 可复用同一工作树的构建产物。若要验证旧架构迁移，传 `-PreviousPackage` 给安装器自测脚本，使用公开版 Lens-1.1.7.24-Windows-x64.zip。要同时验证上一版 Rust 安装升级，可再传 `-PreviousRustPackage` 并指定公开版 `Lens-1.1.7.25-Windows-x64.zip`。脚本先核对已发布文件的 SHA-256，再在临时目录测试升级和中断回滚。

托盘面板的测试目标为 `lume-tray-panel-test`，可向该程序传入 PNG 输出路径生成合成预览。`lume-island-animation-updates-test` 覆盖置顶、最大化和通知自动收起。两个测试均使用隔离桌面，无需读取真实托盘或消息。

使用未签名手机包做隔离验收时，把以 unsigned.apk 结尾的绝对路径传给 `package-local.ps1 -UnsignedAndroidFixture`。在 `make-release.py app` 命令中加 `--development --stage <输出根目录>`。标记为未签名的构建只能生成开发包，不能作为正式手机安装包。签名材料不要放入源码或交付目录。
