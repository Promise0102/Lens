<p align="center">
  <img src="docs/images/lens-banner.svg" width="100%" alt="Lens · Windows 桌面工具与安卓互联">
</p>

<p align="center">
  <strong>把歌词、通知和常用工具放在屏幕上方，拖个文件就能发到手机。</strong>
</p>

<p align="center">
  <a href="https://github.com/Promise0102/Lens/releases/tag/v1.1.7.26">更新日志</a>　·　
  <a href="使用说明.md">使用指南</a>　·　
  <a href="BUILD-LOCAL.md">本地构建</a>　·　
  <a href="https://github.com/Promise0102/Lens/issues">反馈问题</a>
</p>

## 下载

| 平台 | 下载文件 | 怎么选 |
| :--- | :--- | :--- |
| Windows x64 | **[Lens 1.1.7.26 安装包 ↗](https://github.com/Promise0102/Lens/releases/download/v1.1.7.26/Lens-1.1.7.26-Setup-x64.exe)** | 推荐首次安装或升级。更新时选择原目录 |
| Windows x64 | **[Lens 1.1.7.26 免安装版 ↗](https://github.com/Promise0102/Lens/releases/download/v1.1.7.26/Lens-1.1.7.26-Windows-x64.zip)** | 完整解压到可写目录，双击 `Lens.exe` |
| Android 8.0+ | **[Lens 1.8.4 APK ↗](https://github.com/Promise0102/Lens/releases/download/android-v1.8.4/Lens-1.8.4-Android.apk)** | 文件互传、剪贴板同步和手机提醒。[安卓更新说明与校验值](https://github.com/Promise0102/Lens/releases/tag/android-v1.8.4) |

> [!IMPORTANT]
> 升级前请完成文件传输，从托盘退出旧版 Lens，备份安装目录中的 `Data` 和 `Link`。Windows 安装器未做代码签名，可对照 [SHA-256 校验值](https://github.com/Promise0102/Lens/releases/download/v1.1.7.26/SHA256SUMS.txt) 核对下载文件。
>
> Windows 1.1.7.26 随附的手机安装包仍为 1.8.2。要使用新界面和底部滑动导航，请下载上方的 Lens 1.8.4 APK，直接覆盖安装即可，无需先卸载。

## 这版有什么变化

<table>
  <tr>
    <td width="42%">
      <img src="docs/images/tray-panel.png" width="100%" alt="亚克力托盘面板，使用模拟图标和背景">
    </td>
    <td width="58%" valign="middle">
      <p><strong>Dock 托盘跟随控制中心材质</strong></p>
      <p>点击 Dock 的三点箭头展开隐藏图标。再次打开会先显示缓存，等 Windows 核对位置后再响应点击。点面板边缘或图标间隙时，系统灰底不会再盖住玻璃。</p>
      <p>在 <strong>Dock 栏 → 控制中心 → 托盘面板</strong> 中选择「跟随控制中心」或「系统原样」。图示为亚克力模拟预览。</p>
    </td>
  </tr>
</table>

**灵动岛**　打开「置顶显示」并关闭「全屏时隐藏」后，切到普通或最大化窗口时，灵动岛仍能播放动画。修复消息已到期、画面却停在弹窗上的问题。

## 桌面，从需要的模块开始

打开 **桌面美化**，点卡片右下角的开关启用模块，点标题调整布局、材质和交互。关闭管理窗口后，已启用的组件仍可运行。

![Lens 原生管理中心，顶部是 Dock 和灵动岛，下方可独立开启图标收纳、系统玻璃、互联和剪贴板等模块](docs/images/desktop.png)

| 想做什么 | 从这里开始 |
| :--- | :--- |
| 让灵动岛显示在应用上方 | **灵动岛 → 外观 → 交互与动画 → 置顶显示**。全屏避让和闲置隐藏可以单独设置 |
| 整理桌面图标 | 在 **图标收纳** 新建多个分类窗口，拖入文件、文件夹或快捷方式。移动和缩放时能吸附到相邻边缘 |
| 用鼠标中键关窗口 | 在 **Dock 栏 → 交互** 打开中键关闭，同时支持 Dock 和 Windows 任务栏 |
| 从最近几次复制中选择 | 启用 **剪贴板**，长按 <kbd>Ctrl</kbd> + <kbd>V</kbd>，滚动滚轮或再按 <kbd>V</kbd> 切换，松开两键粘贴，<kbd>Esc</kbd> 取消 |
| 游戏时只暂停一块屏幕 | 在 **设置 → 性能** 选择按显示器暂停，保留画面和组件状态，退出全屏后继续刷新 |

## 灵动岛

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/music.png" width="100%" alt="音乐页示例，歌词高亮和进度条跟随封面颜色">
      <p><strong>音乐与歌词</strong></p>
      <p>展开查看封面、播放进度和五行滚动歌词，当前行跟随封面取色。可使用本地 LRC，按需开启网易云在线匹配。</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/notifications.png" width="100%" alt="通知页示例，选择右侧会话可在左侧阅读多条消息">
      <p><strong>通知与会话</strong></p>
      <p>按微信、QQ 或 AI 筛选提醒。在右侧选中会话，在左侧滚动查看正文。开启微信摘要后，稍后到达的文字可以补到原提醒中。</p>
    </td>
  </tr>
</table>

<sub>以上两张灵动岛图片使用早期版本的模拟内容。新版增加了 AI 筛选和通知搜索。</sub>

- **重置雷达**　点雷达图标，查看 Codex 和 Antigravity 的下一次重置预告及倒计时。默认每两小时刷新一次，间隔可调。数据来自 [AIHOT](https://aihot.news/codex-reset)，实际额度以平台为准。
- **任务进度**　在「灵动岛 → 通知」单独开启「Codex 本机任务」，按会话查看完成回复或待回答的问题。手机提醒在「互联」中另行开启。
- **外设电量**　性能卡片可以显示支持的鼠标、键盘和蓝牙设备电量，降到 20% 和 10% 时分别提醒。

## 从电脑发到手机

1. 在安卓手机安装 **[Lens 1.8.4](https://github.com/Promise0102/Lens/releases/download/android-v1.8.4/Lens-1.8.4-Android.apk)**。已配对的手机可点首页的设备名切换电脑。
2. 两端接入同一个可信局域网。电脑开启 **互联**，右键风传托盘图标选择 **快速配对**，手机上添加电脑。
3. 文件拖到灵动岛，**左侧松手暂存，右侧松手选择手机**。从手机发回电脑的文件，在「互联 → 接收文件夹」中查看或更改保存位置。

只需收文件时，保持手机应用在前台即可。需要持续同步时，点手机首页的「共享剪贴板」进入同步页，按提示开启「后台互联」。后台读取能力取决于手机系统授权。[配对、跨网连接与后台限制 →](使用说明.md#手机互联)

<details>
<summary><strong>隐私与兼容性</strong></summary>

- 托盘面板只在打开时提取系统托盘图标。最近一组图标和排列仅存于内存，锁屏、退出或切回「系统原样」时清除。
- 微信、QQ 和 AI 通知正文只保留在本次运行的内存中。锁屏、关闭预览或退出时清除。微信摘要仅使用另行授权的会话列表信息，不打开聊天或读取聊天数据库。微信未提供的正文无法补回。
- 长按粘贴默认在内存中保留 5 条文本，可调为 1–50 条。未标记为敏感的密码、验证码也可能进入记录，请按需暂停同步。
- 原生管理中心和 WiFi 只读页面不依赖 WebView2。使用兼容 UDX710-TOOLS 设备的「完整操作」页面时仍需 Microsoft Edge WebView2。
- 系统玻璃可分别控制资源管理器、开始、搜索、设置、通知和快速设置。部分样式使用随包的 Windhawk 运行组件。外接屏亮度控制需要显示器支持，无法读取时隐藏对应滑块。

</details>

## 开发与许可

Lens 基于 [Lumedesktop 1.1.7](https://github.com/HloongDev/Lumedesktop/tree/v1.1.7) 开发，桌面主程序沿用 [AGPL-3.0](LICENSE)。Windows 端由 Rust 与 C++ 共同实现，安卓端使用 Rust、Kotlin 和 Compose。第三方代码、资源和标识按各自许可与声明使用。

[构建指南](BUILD-LOCAL.md) · [Rust 工作区](rust) · [Windows 原生组件](Lumedesktop-1.1.7/native-rebuild) · [安卓端](WindSend-Android) · [互传服务](LumaDrop) · [WiFi 客户端](MiFi-client) · [模拟测试](simulation) · [迁移记录](RUST-HANDOFF.md)

感谢 [BrimDeck](Lumedesktop-1.1.7/native-rebuild/licenses/BrimDeck-SOURCES.md)、[网易云歌词适配器](Lumedesktop-1.1.7/native-rebuild/licenses/ypm-netease-SOURCES.md)、[WindSend](third-party/WindSend-1.8.1/SOURCES.md)、[Windhawk 与 ZenDesktop](third-party/ExplorerGlass/README.md)、[UDX710-TOOLS](https://github.com/LeoChen-CoreMind/UDX710-TOOLS) 和 [Wireless Device Battery Monitor](Lumedesktop-1.1.7/native-rebuild/vendor/wireless-battery/SOURCES.md) 等上游项目。

[第三方组件清单](Lumedesktop-1.1.7/THIRD-PARTY.md) · [补充许可](docs/THIRD-PARTY-NOTICES.txt) · [通知资源来源](Lumedesktop-1.1.7/native-rebuild/ui/assets/notifications/SOURCES.md)
