# 棱光互联 Android 构建说明

本地修改基于 [WindSend v1.8.1](https://github.com/doraemonkeys/WindSend/tree/v1.8.1/android) 原生 Kotlin 版，使用该版本的 app、core、buildSrc 和 Gradle 脚本。上游提交为 4a2780b8a870b8861e05d3af867b845d518333ac，许可文本保留于 LICENSE。编译包使用 cn.lumadesk.windsend，和 WindSend 官方包可独立安装。代码命名空间沿用 com.doraemon.windsend。

## 准备环境

Windows x64、PowerShell 7、带 javac 和 keytool 的 JDK 22、Android SDK Platform 36、SDK Build Tools 36.0.0。建议安装 Gradle 9.5.0，未找到该版本时使用项目随附的 Gradle Wrapper。首次构建需要联网获取 Google Maven 与 Maven Central 的依赖。将 SDK 路径设置在当前命令行的 ANDROID_HOME 或直接使用 -SdkRoot 参数。

Android 端通过 JNI 使用 `../rust/lumalink-android`。前台只接收文件，后台服务需明确开启。LumaDrop 由 Rust 负责私网及配对校验、心跳、文件发布与失败回滚。服务接管、设备选择、剪贴板授权和焦点恢复、时间线与历史保留、传输通知及结果路由也接入 Rust。保存历史记录或公布剪贴板内容前会按当前会话重新判断。

WindSend 上游协议的 `subscribeClipboard` 帧头、文本消息、握手判定、确认和重放队列计量、心跳及超时在 Rust 中实现。传输通过 Rust 处理直连和中继选择、长度前缀、文件路径、分片、区间读写循环及进度计算。区间读写在 JVM 复用同一缓冲区，Rust 不另存文件正文。`RustProtocol`、`RangePort`、`RustRuntime` 的名称和签名须与 Rust 和 R8 规则同步。JSON 使用锁定的 [Serde](https://github.com/serde-rs/serde) 和 serde_json。可在本目录运行 `..\rust\Collect-Licenses.ps1 -Package lumalink-android -OutputFile .\rust-licenses.txt` 导出四个 ABI 的 Rust 运行时依赖许可。

传输协调使用 Rust 的 `lifecycle.rs` 和 `pool.rs`。前者处理设备加载与任务受理、批次顺序与首个并发许可预留策略、重发现资格、中继忙重试间隔、按设备或传输 ID 取消、服务通知节流和超时归属。后者管理首次探测、连接容量、等待与唤醒、扩容和降级。远端确认上传或下载开始后，禁止整批重试。下载先完成需要联网的文件，再创建空文件和空目录。

Kotlin 保留系统生命周期和通知、协程调度与取消、设备占用及 URI 授权的原子登记、锁与信号量、套接字和文件句柄、TLS 证书验证、加密库调用、通用路由及中继消息模型、设备发现、存储和诊断。保留现有连接信任策略及 Android 系统授权流程。JVM 的 app 与 core:protocol 测试均需要本机 JNI 库。

手机界面通过 [jni-rs](https://github.com/jni-rs/jni-rs) 调用 `../rust/lumalink-android/src/ui.rs` 及其子模块。设备卡、连接设置、历史详情操作区、常用短文字按钮等由 Rust 计算布局、命中区域和绘制命令。Rust 也负责历史操作资格、下拉手势阈值、后台授权流程判断、滑动惯性和部分控件动画。`ui/rust` 下的 Kotlin 适配器调用系统 Canvas，并保留 Compose 页面结构、复杂图文排版、编辑器、对话框内容、系统权限、无障碍和键盘输入。大字、窄屏、从右向左布局等情形可回退到平台控件。JNI 名称要与 `app/proguard-rules.pro` 保持一致。

页面边距、浮动操作按钮与提示条避让、菜单锚点和设备拖排由 `ui/widgets.rs` 根据 Android 测量结果计算。菜单弹窗使用 AndroidX Popup。普通底部面板仍由 Material3 处理窗口、拖动锚点、输入法和预测返回，Rust 绘制内部背景、指示条并控制内容位移及透明度。分享窗口的拖动距离、释放判定和回弹使用 Rust。启用无障碍、外接键盘、大号字体或从右向左布局时，菜单和普通底部面板保留 Material3 实现。平台控件回退仍需要应用自带的 `liblumalink_android.so`。

构建需要配置 [Android NDK](https://developer.android.com/ndk/downloads)、[Rust 工具链](https://rust-lang.org/tools/install/) 和 [cargo-ndk](https://github.com/bbqsrc/cargo-ndk)。JVM 单元测试会另外构建本机 JNI 库。首次准备时从本目录执行

```powershell
rustc -vV  # Rust 1.88 或更高版本
rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android
cargo install cargo-ndk --locked
$hostTriple = ((rustc -vV | Select-String '^host: ').Line -split ' ')[1]
cargo fetch --manifest-path ../rust/Cargo.toml --locked --target $hostTriple --target aarch64-linux-android --target armv7-linux-androideabi --target i686-linux-android --target x86_64-linux-android
cargo test --manifest-path ../rust/Cargo.toml -p lumalink-android --locked --offline
```

如 NDK 安装在自定义路径，用当前进程的 `ANDROID_NDK_HOME` 指定。Gradle 打包四种 ABI 的 `liblumalink_android.so`，最低 API 26。若缺少任一目标，请先完成工具链准备。

可在装有 JDK 17 或更高版本的主机上做 JNI 互通测试。测试用内存流模拟前后台挑战响应、分段读取、多文件、心跳、撤销授权、中断和写入失败，不连接设备。以下命令使用独立的构建目录。

```powershell
$test = Join-Path $PWD "app\build\jni-check"
cargo build --manifest-path ../rust/Cargo.toml --locked -p lumalink-android --target-dir $test
javac -encoding UTF-8 -d $test ../simulation/android-clip/DropProtocol.java
java -Xcheck:jni "-Djava.library.path=$test\debug" -cp $test com.doraemon.windsend.sync.DropProtocol
```

## 构建

在本项目根目录执行以下命令。源码包不包括设备数据、账号信息、签名密钥、工具链和 Gradle 缓存。

~~~powershell
.\Build-Android.ps1
~~~

本地文件位于 dist\LumaLink-1.8.1-Android.apk。脚本先执行 release 构建，再签名并核验签名、ZIP 对齐和应用包名，不会安装或连接手机。要只生成未签名包可传入 -Unsigned，依赖已缓存时可传入 -Offline。

## 签名与升级

首次签名在当前 Windows 用户的 %LOCALAPPDATA%\LumaDeskSigning\WindSend-Android 下创建独立的 release.p12 与 release.dpapi。后者通过 Windows 当前用户数据保护服务保存口令。升级既有安装时须继续使用同一签名身份。请勿把上述文件放入源码包或公开发布。换电脑或重装系统之前，应单独备份签名身份并按需要妥善迁移密钥，单独复制 DPAPI 文件通常无法跨账号恢复。

## 灵动岛接收

此版手机端保留 1.8.1 名称，versionCode 调至 1080200。升级需使用相同的签名。新版 Lens 与手机端均升级后，打开棱光互联即可让已配对电脑显示这台手机。只保存一台电脑时自动连接，多台电脑时在相应设备卡点「连接」。前台连接仅传文件，支持暂停和重试，不会读取剪贴板或接收电脑提醒。离开 App 会结束前台连接，请在传输完成前保持应用可见。若需要保持后台接收文件和任务提醒，仍须主动开启「后台互联」。手机和电脑需要通过可信 IPv4 私网直连，允许 TCP 6780。风传原有的快速配对与手机向电脑传输仍使用其设备设置中的端口。

只编译可用 -Unsigned，可用 -GradleHome 指定已有 Gradle 缓存的绝对目录。用 :app:testDebugUnitTest --tests com.doraemon.windsend.sync.IslandTargetTest 可运行配对选择与连接范围的合成单元测试。
