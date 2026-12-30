# Lens 网易云在线歌词

Lens 的原生适配器移植自 [lymzzyh/ypm-plugin-netease 1.3.3](https://github.com/lymzzyh/ypm-plugin-netease/tree/cdd4d58c619ce9fc03d556fed502418b562c0613)。这是为 YesPlayMusic 3.2 及以上提供网易云音乐源的社区插件。版权归 lymzzyh 所有，随附 MIT 许可证。

本版将 index.js 的歌曲查询、歌词字段提取、空歌词判定、逐字 YRC 和同起点合并逻辑适配到 Lens 原生 C++，使用现有的网易云目录请求和本地 LRC 解析能力。仅保留曲目搜索和文本歌词两项请求，未引入账号、云盘、播放或播放记录上报。无须另装 YesPlayMusic 或向网易云客户端安装插件。动画使用 Lens 现有的原生绘制接口。
