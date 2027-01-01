# Lens Rust 迁移交接

`refactor/rust-all` 从 `main` 的 `3509d0b` 分出。**迁移已暂停，仍有 C++、Kotlin 和 Compose 在生产路径中。当前版本未发布、未部署。**

GitHub 分支用两笔快照交接代码，第三笔提交只添加本说明。第一笔 [`cc0804e`](https://github.com/Promise0102/Lens/commit/cc0804eeb3451d772d5f07e8dffc6ef82ba3ce84) 对应第 13 轮完整离线快照。第二笔 [`a096e80`](https://github.com/Promise0102/Lens/commit/a096e80be69369b40a92071d6bb59289024de1ca) 汇总第 14 轮的 19 笔本地代码提交，是交接时的最新代码。协作者可直接[比较两笔快照](https://github.com/Promise0102/Lens/compare/cc0804eeb3451d772d5f07e8dffc6ef82ba3ce84...a096e80be69369b40a92071d6bb59289024de1ca)，无需本地开发历史。

## 切换到迁移分支

首次接手时，在仓库根目录执行以下命令。仅检出 `main` 看不到此次迁移。

```sh
git fetch origin refactor/rust-all
git switch --track origin/refactor/rust-all
```

如果本地已有同名分支，执行上面的 `git fetch` 后改用 `git switch refactor/rust-all`，再执行 `git merge --ff-only origin/refactor/rust-all`。若无法快进，先核对本地提交和远端差异。

## 先确认验收范围

| 版本 | 已核对 | 尚未核对 |
| --- | --- | --- |
| 第 13 轮 `cc0804e` | 最近一次完整离线快照。Windows 有 695 项生产 Rust 测试、64 项原生测试和 7 项补充检查、30 组回放。62 张离屏图中 60 张逐字节一致，另 2 张仅时钟数字变化。Android 通过 198 项 Rust 和 318 项选测 JVM 测试，核对 R8、4 种 ABI 和 123 个 JNI 入口。未签名开发包核对了 1,584 个条目。 | 未安装、未实机验收。系统托盘、真实播放器和音频设备、系统权限、手机与电脑互传、升级与回滚仍待验证。 |
| 第 14 轮 `a096e80` | 仅完成下列分项验证。 | 未对同一提交重跑整套构建、跨端回归和封包。第 13 轮产物不能代表分支最新代码。 |

- **Windows**　WinRT 通知接收、授权和撤销流程用模拟数据验证。提醒音效通过 7 项 Rust 测试和 130 项静音检查。颜色、位置选择器以及性能、黄历和组件实例做过隔离检查。性能测试曾一次超过 1.5 秒，随后连续 7 次及最终复测通过。黄历测试中的 LumeGlass 设备共享与最终释放断言未在真实桌面验证。
- **Android**　首页、历史、设置和输入控件更新后通过 203 项 Rust、324 项选测 JVM 测试及 Release Kotlin 编译、预览与字节码检查。尚未重建 R8 和四架构 APK。主界面切换尚未完成，仍有 39 个生产文件包含 `@Composable`，SQLite 存储、后台同步和协议调度仍有 Kotlin 实现。未验证的同步页草稿未入库。
- **依赖**　本轮只为 Windows 预置 `minicbor 2.3.1` 和内存 API。已核对锁、包校验值与许可。剪贴板持久化仍使用现有实现。

## 接手顺序

1. **先复核分支。** 用 `git diff --stat cc0804e..a096e80` 查看增量。各平台用同一提交和 [Cargo.lock](rust/Cargo.lock)，给每个工作树单独的 Cargo target、CMake 和 Gradle 输出目录。跨工作树复用 target 曾导致误用旧版 `lens-core`。保留仓库目录结构，[消息编号](rust/lens-widget-ui/src/messages.rs) 编译时直接读取四个原生协议头。
2. **Windows 桌面。** 从 [原生工程](Lumedesktop-1.1.7/native-rebuild/) 下的 `platform/windows/dynamic_island/island_tools_data.cpp`、同名头文件和 `island_clip_store.h` 开始，对照 [剪贴板规则](rust/lens-core/src/island/clipboard.rs)。先用合成数据验证旧版 CBOR schema 1 双向兼容、DPAPI、隐私排除标记、图片独立存储、失败重试和历史上限。再处理同目录 `island_window.cpp` 及 `apps/shell/{dynamic_island_session,dock_session,organizer_session}.cpp`。保留多屏销毁、暂停响应、歌词和拖放回归。
3. **Windows 管理页与组件。** [lens-shell](rust/lens-shell/src/) 负责入口、托盘、管理页和桌面调度，[lens-core](rust/lens-core/src/) 承载业务规则，[lens-widget-ui](rust/lens-widget-ui/src/) 负责原生绘制和窗口交互。对照 `apps/shell/widget_panel.h`、[面板模型](rust/lens-core/src/widgets/session/panel.rs) 和 [窗口实现](rust/lens-widget-ui/src/canvas/desktop/panels.rs)，逐项核实仍由旧宿主执行的窗口与设置逻辑。
4. **Android。** 从 [应用入口目录](WindSend-Android/app/src/main/kotlin/com/doraemon/windsend/) 的 `MainWindow.kt`、`MainAppContent.kt` 跟踪导航，接着检查 `ui/sync/ClipboardSyncScreen.kt`、`shortcut/*Editor*.kt` 和 `ui/rust/` 下的 `RustWidgets.kt`、`RustSheet.kt`、`RustLayout.kt`、`RustStack.kt`。对照 [Rust 界面](rust/lumalink-android/src/ui/) 和 [JNI 桥](rust/lumalink-android/src/bridge.rs)，复核输入法、无障碍、权限撤销和返回栈。
5. **服务与封包。** [LumaDrop](rust/lumadrop/) 按[互传协议](LumaDrop/PROTOCOL.md)与 Android 对接。[Brim](rust/lens-brim/src/) 随桌面程序构建为进程内 DLL，处理播放、歌词和通知。[WiFi](rust/lens-mifi/src/) 负责设备界面与通信，路由器限制 WebAssembly 时新短信高亮停用。[安装器](rust/lens-installer/) 需由 [打包脚本](installer/build.ps1) 嵌入 ZIP 和资源。统一验收时另测安装、升级、回滚和真实设备。

## 复现与定向检查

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
