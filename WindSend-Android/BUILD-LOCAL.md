# 棱光互联 Android 构建说明

本地修改基于 [WindSend v1.8.1](https://github.com/doraemonkeys/WindSend/tree/v1.8.1/android) 原生 Kotlin 版，使用该版本的 app、core、buildSrc 和 Gradle 脚本。上游提交为 4a2780b8a870b8861e05d3af867b845d518333ac，许可文本保留于 LICENSE。编译包使用 cn.lumadesk.windsend，和 WindSend 官方包可独立安装。代码命名空间沿用 com.doraemon.windsend。

## 准备环境

Windows x64、PowerShell 7、带 javac 和 keytool 的 JDK 22、Android SDK Platform 36、SDK Build Tools 36.0.0。建议安装 Gradle 9.5.0，未找到该版本时使用项目随附的 Gradle Wrapper。首次构建需要联网获取 Google Maven 与 Maven Central 的依赖。将 SDK 路径设置在当前命令行的 ANDROID_HOME 或直接使用 -SdkRoot 参数。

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
