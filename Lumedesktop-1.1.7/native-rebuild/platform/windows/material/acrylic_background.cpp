#include "platform/windows/material/acrylic_background.h"
#include "platform/windows/material/glass_scope.h"
#include "platform/windows/wallpaper/static_image.h"

#include <shobjidl.h>
#include <wrl/client.h>
#include <algorithm>
#include <utility>

namespace lume::platform::windows {
namespace {
// The host lends decoded pixels and provides HWND, COM and WidgetCanvas I/O.
// Rust owns the worker, source tickets, blur atlas, pane layout and frame cache.
struct Atlas;
struct Runtime;
using Image = std::shared_ptr<WidgetBitmap>;
struct Source {
    const std::uint32_t* pixels;
    std::size_t count;
    unsigned width, height, sourceWidth, sourceHeight;
};
struct Request {
    POINT origin;
    unsigned dpi, limit;
    WidgetRect bounds;
    float radius, innerRadius;
};
struct Host {
    std::size_t (*monitors)(RECT, RECT*, std::size_t);
    void (*repaint)(HWND);
    bool (*enter)();
    void (*leave)();
    Atlas* (*load)(RECT, unsigned);
    Image* (*allocate)(unsigned, unsigned, std::uint32_t**);
    void (*retain)(Image*, const Image*);
    void (*release)(Image*);
};
static_assert(sizeof(Host)==64 && sizeof(Source)==32 && sizeof(Request)==40 && sizeof(AcrylicSettings)==16);
static_assert(DWPOS_CENTER==0 && DWPOS_TILE==1 && DWPOS_STRETCH==2 && DWPOS_FIT==3 && DWPOS_FILL==4 && DWPOS_SPAN==5);
extern "C" {
Runtime* lens_acrylic_new(Host, AcrylicSettings);
void lens_acrylic_free(Runtime*);
Atlas* lens_acrylic_atlas(const Source*, RECT, RECT, unsigned, COLORREF);
Atlas* lens_acrylic_backdrop(const Source*);
void lens_acrylic_release(Atlas*);
void lens_acrylic_set(Runtime*, unsigned, const AcrylicSettings*);
AcrylicSettings lens_acrylic_settings(Runtime*, unsigned, unsigned);
void lens_acrylic_forget(Runtime*, HWND);
void lens_acrylic_invalidate(Runtime*, ULONGLONG);
bool lens_acrylic_paint(Runtime*, HWND, unsigned, unsigned, const Request*, Image*, AcrylicSettings*);
void lens_acrylic_preview(Runtime*, const Atlas*, unsigned, unsigned, RECT, float, Image*);
}

std::size_t Monitors(RECT clip, RECT* output, std::size_t capacity) noexcept {
    struct List { RECT* areas; std::size_t capacity, count; } list{output, capacity, 0};
    EnumDisplayMonitors(nullptr, &clip, [](HMONITOR monitor, HDC, LPRECT, LPARAM data) -> BOOL {
        auto& result = *reinterpret_cast<List*>(data);
        if (result.count == result.capacity) return FALSE;
        MONITORINFO info{}; info.cbSize = sizeof(info);
        if (GetMonitorInfoW(monitor, &info) && !IsRectEmpty(&info.rcMonitor))
            result.areas[result.count++] = info.rcMonitor;
        return TRUE;
    }, reinterpret_cast<LPARAM>(&list));
    return list.count;
}

using TaskString = std::unique_ptr<wchar_t, decltype(&CoTaskMemFree)>;
std::wstring WallpaperFor(IDesktopWallpaper& desktop, RECT area) {
    UINT count = 0;
    if (FAILED(desktop.GetMonitorDevicePathCount(&count))) return {};
    for (UINT index = 0; index < count; ++index) {
        LPWSTR device = nullptr;
        const auto status = desktop.GetMonitorDevicePathAt(index, &device);
        TaskString id(device, CoTaskMemFree);
        if (FAILED(status) || !id) continue;
        RECT rect{};
        if (FAILED(desktop.GetMonitorRECT(id.get(), &rect)) || !EqualRect(&area, &rect)) continue;
        LPWSTR path = nullptr;
        desktop.GetWallpaper(id.get(), &path);
        TaskString name(path, CoTaskMemFree);
        return name ? name.get() : L"";
    }
    return {};
}

Atlas* Load(RECT monitor, unsigned limit) noexcept {
    try {
        Microsoft::WRL::ComPtr<IDesktopWallpaper> desktop;
        if (FAILED(CoCreateInstance(CLSID_DesktopWallpaper, nullptr, CLSCTX_ALL, IID_PPV_ARGS(&desktop)))) return nullptr;
        const auto path = WallpaperFor(*desktop.Get(), monitor);
        // A network share must never delay shutdown of the wallpaper worker.
        if (path.size() < 3 || path[1] != L':' || path[2] != L'\\' ||
            GetDriveTypeW(path.substr(0, 3).c_str()) != DRIVE_FIXED) return nullptr;
        wallpaper::StaticImage source;
        std::string error;
        const auto side = static_cast<int>(limit);
        if (wallpaper::LoadStaticImage(path, nullptr, side, side, false, nullptr, source, error) !=
            wallpaper::StaticImageLoad::Loaded) return nullptr;
        DESKTOP_WALLPAPER_POSITION mode = DWPOS_FILL;
        desktop->GetPosition(&mode);
        COLORREF color = 0;
        desktop->GetBackgroundColor(&color);
        RECT screen{};
        if (mode == DWPOS_SPAN) {
            const auto x = GetSystemMetrics(SM_XVIRTUALSCREEN), y = GetSystemMetrics(SM_YVIRTUALSCREEN);
            screen = {x, y, x + GetSystemMetrics(SM_CXVIRTUALSCREEN), y + GetSystemMetrics(SM_CYVIRTUALSCREEN)};
        }
        const Source image{source.pixels.data(), source.pixels.size(), source.width, source.height,
                           source.sourceWidth, source.sourceHeight};
        return lens_acrylic_atlas(&image, monitor, screen, mode, color);
    } catch (...) { return nullptr; }
}

Image* Allocate(unsigned width, unsigned height, std::uint32_t** pixels) noexcept {
    try {
        auto bitmap = std::make_shared<WidgetBitmap>();
        bitmap->width = width;
        bitmap->height = height;
        bitmap->pixels.resize(static_cast<std::size_t>(width) * height);
        *pixels = bitmap->pixels.data();
        return new Image(std::move(bitmap));
    } catch (...) { return nullptr; }
}

Runtime* Model() {
    constexpr Host host{Monitors,
        [](HWND window) noexcept { PostMessageW(window, LumeAcrylicChangedMessage, 0, 0); },
        []() noexcept { return SUCCEEDED(CoInitializeEx(nullptr, COINIT_MULTITHREADED)); },
        []() noexcept { CoUninitialize(); }, Load, Allocate,
        [](Image* output, const Image* value) noexcept { *output = *value; },
        [](Image* value) noexcept { delete value; }};
    static const std::unique_ptr<Runtime, decltype(&lens_acrylic_free)> model(
        lens_acrylic_new(host, AcrylicSettings{}), lens_acrylic_free);
    return model.get();
}
} // namespace

void SetAcrylicSettings(std::uint32_t scope, const AcrylicSettings* settings) {
    lens_acrylic_set(Model(), scope, settings);
}
AcrylicSettings AcrylicSettingsFor(std::uint32_t scope) {
    return lens_acrylic_settings(Model(), scope, glass_scope::KindOf(scope));
}
void ForgetAcrylicWindow(HWND window) { if (window) lens_acrylic_forget(Model(), window); }
void InvalidateAcrylicWallpaper() { lens_acrylic_invalidate(Model(), GetTickCount64()); }

void PaintAcrylic(WidgetCanvas& canvas, HWND window, std::uint32_t scope,
    WidgetRect bounds, float radius, const POINT* screenOrigin, float innerRadius,
    unsigned dpiOverride, unsigned rasterLimit) {
    if (!window) return;
    POINT origin{};
    if (screenOrigin) origin = *screenOrigin;
    else if (!ClientToScreen(window, &origin)) return;
    const Request request{origin, dpiOverride ? dpiOverride : GetDpiForWindow(window), rasterLimit,
                          bounds, radius, innerRadius};
    Image image;
    AcrylicSettings settings;
    if (!lens_acrylic_paint(Model(), window, scope, glass_scope::KindOf(scope), &request, &image, &settings)) return;
    if (image && canvas.ImageFrame(image, bounds)) return;
    const float alpha = std::max(1.f / 255.f, settings.opacity / 100.f);
    if (innerRadius > 0) canvas.AnnularSector(bounds.x + bounds.width / 2, bounds.y + bounds.height / 2,
        innerRadius, radius, 0, 359.999f, settings.color, alpha);
    else canvas.Rounded(bounds, radius, settings.color, alpha);
}

struct AcrylicPreviewBackdrop {
    std::unique_ptr<Atlas, decltype(&lens_acrylic_release)> atlas{nullptr, lens_acrylic_release};
};
std::shared_ptr<const AcrylicPreviewBackdrop> PrepareAcrylicPreview(const WidgetBitmap& wallpaper) {
    try {
        const Source source{wallpaper.pixels.data(), wallpaper.pixels.size(), wallpaper.width, wallpaper.height,
                            wallpaper.width, wallpaper.height};
        auto preview = std::make_shared<AcrylicPreviewBackdrop>();
        preview->atlas.reset(lens_acrylic_backdrop(&source));
        return preview->atlas ? preview : nullptr;
    } catch (...) { return {}; }
}
WidgetBitmap RenderAcrylicPreview(const AcrylicPreviewBackdrop& backdrop, std::uint32_t scope, RECT bounds, float radius) {
    Image image;
    if (backdrop.atlas) lens_acrylic_preview(Model(), backdrop.atlas.get(), scope, glass_scope::KindOf(scope),
        bounds, radius, &image);
    return image ? std::move(*image) : WidgetBitmap{};
}
}
