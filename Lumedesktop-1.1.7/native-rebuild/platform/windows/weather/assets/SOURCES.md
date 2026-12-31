# 天气图标来源

Lens 使用 [render-lens-art.py](../../../../tools/render-lens-art.py) 直接绘制八枚 256 × 256 透明 PNG，只需 NumPy 和 Pillow，无需下载素材。

`weather_assets.rc` 保留 6201 至 6208 的资源编号。常规天气视图通过 `weather_view.cpp` 绘制矢量图，`weather_view_test.cpp` 用云朵图片测试缩放及透明边缘。
