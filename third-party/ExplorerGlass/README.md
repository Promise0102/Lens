# Lens 1.1.7.15 系统玻璃组件

本目录包含精简的 Windhawk 便携运行文件及 ZenDesktop 的四个系统样式模块。进入Lens 的「桌面美化 → 系统玻璃」，可以分别切换文件资源管理器、开始菜单、搜索、Windows 设置、通知中心和快速设置。仅使用「仅框架」时直接调用 Windows 窗口材质功能。启用任何 ZenDesktop 样式时，Lens按需启动官方后台进程 windhawk.exe，停用全部样式或正常退出 Lens时关闭该实例。配置命令行工具只在需要更新模块设置时运行。

默认采用 [ZenDesktop 原版部署预设](https://github.com/Liset999/ZenDesktop/blob/v5.3.0/deploy.ps1)。文件资源管理器使用 ZenTranslucent，跟随系统配色，默认透光度 77%。开始菜单和搜索使用 SimplyTransparent，通知中心和快速设置使用 TranslucentShell，Windows 设置使用 TranslucentSettings。各模块使用自己的原版参数。Windows 11 24H2 起，快速设置通常由 ShellHost.exe 显示。较早的系统可能与通知中心共用 ShellExperienceHost.exe，这时两个区域的效果可能联动。

文件管理器保留原版的整窗模糊、色调和透光度。考虑到浅色模式的可读性，文字使用模块自带的「跟随系统」选项。桌面和文件管理器共用的右键菜单保持 Windows 样式。两个共用主题的模块通过 Windhawk 的排除列表分别启停原有目标，未扩大模块的生效范围。

## 来源和版本

| 项目 | 发布版与完整源码 | 本包所用文件 |
| --- | --- | --- |
| [Windhawk](https://github.com/ramensoftware/windhawk/releases/tag/2.0.0-beta.1) | 标签 `2.0.0-beta.1`，提交 [1b0004cf9099d13b8020672d6130d4809e914a84](https://github.com/ramensoftware/windhawk/tree/1b0004cf9099d13b8020672d6130d4809e914a84) | 官方便携后台、配置命令行及其核心库、x86 / x64 引擎和 x64 模块运行库。许可见 [Windhawk-LICENSE.txt](Windhawk-LICENSE.txt)。 |
| [ZenDesktop](https://github.com/Liset999/ZenDesktop/releases/tag/v5.3.0) | 标签 `v5.3.0`，提交 [ab5a07f126528fb5423dc2df08e58ecdb0ecc96e](https://github.com/Liset999/ZenDesktop/tree/ab5a07f126528fb5423dc2df08e58ecdb0ecc96e) | Lanbo 与 m417z 的四个原始模块及其本地编译产物。许可见 [Zen-LICENSE.txt](Zen-LICENSE.txt)。 |

两份随附许可均为 GNU GPL 第 3 版，保留原作者署名、源文件头和许可声明。可以下载 [Windhawk 对应提交源码](https://github.com/ramensoftware/windhawk/archive/1b0004cf9099d13b8020672d6130d4809e914a84.zip)及 [ZenDesktop 对应提交源码](https://github.com/Liset999/ZenDesktop/archive/ab5a07f126528fb5423dc2df08e58ecdb0ecc96e.zip)进行核对。下列原始源码与 Windhawk 保存在 AppData/ModsSource 中的版本仅换行符不同。

| 模块与版本 | 本目录原始源码 | 上游文件及作用范围 |
| --- | --- | --- |
| 文件管理器美化 1.7.21 | [zen-explorer.wh.cpp](zen-explorer.wh.cpp) | [zen-explorer-styler](https://github.com/Liset999/ZenDesktop/blob/ab5a07f126528fb5423dc2df08e58ecdb0ecc96e/local%40zen-explorer-styler.wh.cpp) · explorer.exe |
| 开始菜单与搜索 4.1.13 | [zen-startmenu-acrylic.wh.cpp](zen-startmenu-acrylic.wh.cpp) | [zen-startmenu-acrylic](https://github.com/Liset999/ZenDesktop/blob/ab5a07f126528fb5423dc2df08e58ecdb0ecc96e/local%40zen-startmenu-acrylic.wh.cpp) · StartMenuExperienceHost.exe、SearchHost.exe、SearchApp.exe |
| 通知与快速设置 4.2.4 | [zen-notificationcenter-acrylic.wh.cpp](zen-notificationcenter-acrylic.wh.cpp) | [zen-notificationcenter-acrylic](https://github.com/Liset999/ZenDesktop/blob/ab5a07f126528fb5423dc2df08e58ecdb0ecc96e/local%40zen-notificationcenter-acrylic.wh.cpp) · ShellExperienceHost.exe、ShellHost.exe |
| Windows 设置 4.2.7 | [windows-11-settings-styler-fork.wh.cpp](windows-11-settings-styler-fork.wh.cpp) | [windows-11-settings-styler-fork](https://github.com/Liset999/ZenDesktop/blob/ab5a07f126528fb5423dc2df08e58ecdb0ecc96e/local%40windows-11-settings-styler-fork.wh.cpp) · SystemSettings.exe |

## 文件校验

下列两个官方安装包的 SHA-256 与发布记录相符，Windows 数字签名验证有效，签名者为 Open Source Developer Michael Maltsev。离线开发工具包只用于构建。

| 文件 | 字节数 | SHA-256 |
| --- | ---: | --- |
| [windhawk_setup.exe](https://github.com/ramensoftware/windhawk/releases/download/2.0.0-beta.1/windhawk_setup.exe) | 18638520 | `c1b437e0a4684966aafa19a61f74994d069f72d602df273d7ebf7b6bc0fce4f4` |
| [windhawk_setup_offline.exe](https://github.com/ramensoftware/windhawk/releases/download/2.0.0-beta.1/windhawk_setup_offline.exe) | 178779488 | `fd17e069bf60bba069b40b08801f9d1482f3538274d2de5097ee9af73ae03d83` |
| zen-explorer.wh.cpp | 592215 | `633677cd49ef4b0dbe869943bdb28c542df004f74e1f731b7cade2cec243999d` |
| zen-startmenu-acrylic.wh.cpp | 778958 | `f8fd93344a4585a9a4fdc242bb86d0c0e3f4bdeea65baf2a298cab5020818ea5` |
| zen-notificationcenter-acrylic.wh.cpp | 448327 | `1920540f15bdd076e42517805499bf134c54a88fc1109d4a0c40c8cadabcc79b` |
| windows-11-settings-styler-fork.wh.cpp | 441365 | `13c7751dcabbde1cbb4623ef7a823b0933a8b6823021d33e4b1b542ce081c2af` |
| local@zen-explorer-styler_1.7.21_330906.dll | 1121792 | `09b515e41d23dd5bd2ce7b58fd3f457caed9cb9de2874d4796f5d98f106bb1c9` |
| local@zen-startmenu-acrylic_4.1.13_853177.dll | 1429504 | `ab281a8f36b6e9cdffc23181fcbc4baad1fb52047af410e5e7725bec98f22a41` |
| local@zen-notificationcenter-acrylic_4.2.4_392977.dll | 1000960 | `0862e7b5769626352adbb6325e88a4f82067486b301cc0977eef71729c2a60a3` |
| local@windows-11-settings-styler-fork_4.2.7_521364.dll | 1017344 | `bc4a499b35e584370bb66972dbb06566c1fc9ffb0d37955b09c57df1e86f9418` |

## 复现构建

1. 在独立的构建目录中准备上述官方 Windows 便携运行文件，使用同版本离线安装包提供的开发组件。保留便携目录的相对路径布局。构建时需要 Compiler 目录，交付时移除。
2. 把四份原始源码放在便携目录的上一级，在独立的便携副本中使用 Windhawk 自带的命令行工具编译。首次编译后先保持停用，随后在此便携副本中启用。参见 [Windhawk 官方命令参数定义](https://github.com/ramensoftware/windhawk/blob/1b0004cf9099d13b8020672d6130d4809e914a84/src/windhawk-core/cli/src/args.rs)。

   ```powershell
   $sources = @{
     'zen-explorer-styler' = 'zen-explorer.wh.cpp'
     'zen-startmenu-acrylic' = 'zen-startmenu-acrylic.wh.cpp'
     'zen-notificationcenter-acrylic' = 'zen-notificationcenter-acrylic.wh.cpp'
     'windows-11-settings-styler-fork' = 'windows-11-settings-styler-fork.wh.cpp'
   }
   foreach ($id in $sources.Keys) {
     .\windhawk-cli.exe mod install --file (Join-Path '..' $sources[$id]) --disabled
     if ($LASTEXITCODE) { throw "Compilation failed for $id" }
     .\windhawk-cli.exe mod enable "local@$id"
     if ($LASTEXITCODE) { throw "Could not enable $id" }
   }
   ```

3. 复制随附的 AppData 默认配置到独立构建目录，包括两份 settings.ini 和四份模块 INI。每个 LibraryFileName 应与新编译的文件名匹配，末尾数字可能随构建变化。使用带 BOM 的 UTF-16LE 保存。四个模块均为 x86-64，引擎只允许表中七个系统程序。保留配置中的排除项和关闭自动更新的设置。Lens在启用前按所选样式配置模块，运行时参数以「系统玻璃」页面的设置为准。
4. 以 `zen-portable` 作为上述独立构建目录名称。在它的上级准备本目录的两份许可及原始模块。Lens源码根目录中的 `prepare-explorer-glass.ps1 -SourceRoot <上级目录>` 仅复制白名单文件并产生校验头。重建时应使用未混入其他版本文件的干净目标目录。打包后先重新编译Lens，再生成发行包。
5. 如果使用已随源码提供的预编译组件，可直接从Lens源码根目录运行 `./prepare-explorer-glass.ps1 -VerifyOnly`，无须下载编译器。此命令不运行任何引擎或模块。

## 运行范围

Windhawk 子目录共 31 个文件。保留 [官方命令行说明](Windhawk/command-line.txt) 和配置命令行所需的模块源码，移除了单独的图形界面、三个独立工具宿主、编译器、重复的运行库副本和未使用的 x86 模块运行库。六项样式均在Lens内管理。此包不安装 Windhawk 系统服务，不为 Windhawk 注册独立自启动项。

Lens仅在自身便携配置 Windhawk/AppData/settings.ini 中使用 HideTrayIcon=1 和 DisableUpdateCheck=1，关闭额外的托盘入口和更新检查。旧版配置首次启用时如有需要仅更新这两项，其他设置保留。遇到独立安装的 Windhawk 正在运行时，Lens报告冲突并保留对方的运行状态。

本组件仅用于 Windows x64。Windhawk 2.0 beta 1 是测试版，系统升级后实际效果和兼容性可能改变。需要停用时请关闭「系统玻璃」总开关。
