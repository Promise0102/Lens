# 通知图标来源

日常关怀和天气的六枚图标于 2026-11-09 使用用户指定的兼容 Images API、`gpt-image-2` 重新生成。用户提供的两张截图仅作造型与风格参考：圆润面形、柔和渐变、左上高光；保留水杯、起身座椅、月亮、雷云、雨伞和降温温度计的语义及配色，不增加底板。

实际产品使用生成图经去除黑色底、透明边缘处理和尺寸归一化后的 256×256 RGBA PNG，并非重绘的 SVG。原始生成图、逐图提示词、来源与最终 SHA-256 清单位于 `output/imagegen/island-icons-v2/`，后处理脚本为 `native-rebuild/tools/prepare-island-icons.py`。同名 PNG 同时供设置页和原生通知缓存使用，原生 256px／512KiB 上限保持。访问密钥不写入项目。

`preview.svg/png` 消息摘要未在本次截图范围内，保持原样。`render-notification-icons.mjs` 从 SVG 导出摘要及两枚通用会话图标。

## 下班提醒

`off-work.png` 于 2026-11-10 按用户要求沿用同一兼容 Images API、`gpt-image-2`、`high`、1024×1024，通过现有 URL 响应兼容入口调用未修改的 imagegen 技能 CLI 生成。现有 `water.png`、`stand.png`、`sleep.png` 仅作风格参考，暖橙色公文包与象牙白小钟表示下班，不含文字或底板。

原始图为纯黑背景 RGB，沿用既有去黑底、抗锯齿边缘恢复和居中缩放算法处理，产品为 256×256 RGBA，主体最长边 216px；无重新绘制。原图、实际提示词、参考图和工具 SHA-256、处理脚本以及深／白／灰底小尺寸预览位于 `output/imagegen/off-work-20261110/`。产品 SHA-256：`F2303EF3819DBF8BD1EEF92535E211F33F79AFE9FAF21E60E0ABEFC5400BF82A`。

## 下班倒计时

Lens 使用公文包图标和自制计时提示音。运行 node tools/render-off-work-countdown.mjs 可重新生成 off-work-countdown.wav。音频为 24 kHz、16 位单声道 PCM，全长 6 秒。前五秒每秒一次短音，最后一秒为结束提示音，全部由程序合成。中英文倒计时和结束语在 platform/windows/dynamic_island/off_work_voice_captions.h 中。

## QQ 和微信

chat-blue.svg 与 chat-green.svg 是 Lens 自绘的通用会话图标。相应的 PNG 文件用于设置页面和原生通知的回退显示。通知优先在当前 Windows 会话内查找正在运行的 QQ.exe、Weixin.exe 或 WeChat.exe，从本地固定磁盘上的程序资源读取应用图标，只在内存中缓存。发布包不含从聊天应用复制的图标。

## Lens 标志

lume.png 沿用旧资源键，图像由 tools/render-lumadesk-identity.mjs 从 Lens 的 packaging/LumaDesk.svg 绘制。
