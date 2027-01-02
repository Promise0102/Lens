#include "platform/windows/control_center/tray_panel.h"
#include "platform/windows/control_center/tray_icon_source.h"
#include "platform/windows/control_center/tray_panel_surface.h"
#include "platform/windows/material/acrylic_background.h"
#include "platform/windows/widget_ui/widget_corner.h"
#include "platform/windows/diagnostics/runtime_log.h"

#include <dwmapi.h>
#include <ole2.h>
#include <uiautomation.h>
#include <winrt/base.h>
#include <algorithm>
#include <array>
#include <atomic>
#include <mutex>
#include <thread>
#include <utility>

namespace lume::platform::windows::control_center {
namespace {
using Material = ControlCenterWindow::Material;
constexpr unsigned MaxCells = 128;
constexpr wchar_t ClassName[] = L"Lens.Dock.TrayPanel";
int Inset(unsigned dpi) { return MulDiv(TrayPanelSurface::PaddingDip, static_cast<int>(dpi), 96); }
extern "C" unsigned lens_tray_icons(const std::uint32_t*, std::uint32_t*, int, int, unsigned,
                                    const RECT*, unsigned, RECT*, unsigned) noexcept;
}

bool ExtractTrayFrame(const WidgetBitmap& source, unsigned dpi, const std::vector<RECT>& slots,
                      TrayFrame& result) {
    if (source.width < 8 || source.height < 8 || source.width > 2048 || source.height > 2048 ||
        dpi < 48 || dpi > 768 || slots.size() > MaxCells ||
        source.pixels.size() != static_cast<std::size_t>(source.width) * source.height) return false;
    std::array<RECT, MaxCells> cells{};
    TrayFrame next;
    next.icons.width = source.width;
    next.icons.height = source.height;
    next.dpi = dpi;
    next.icons.pixels.resize(source.pixels.size());
    const auto count = lens_tray_icons(source.pixels.data(), next.icons.pixels.data(),
        static_cast<int>(source.width), static_cast<int>(source.height), dpi,
        slots.empty() ? nullptr : slots.data(), static_cast<unsigned>(slots.size()), cells.data(), MaxCells);
    if (!count || count > MaxCells) return false;
    next.cells.assign(cells.begin(), cells.begin() + count);
    result = std::move(next);
    return true;
}

bool PaintTrayFrame(WidgetCanvas& canvas, const TrayFrame& frame, int hover, WidgetBitmap& foreground) {
    const auto& icons = frame.icons;
    if (frame.cells.empty() || frame.cells.size() > MaxCells || frame.dpi < 48 || frame.dpi > 768 ||
        !icons.width || !icons.height || icons.width > 2048 || icons.height > 2048 ||
        icons.pixels.size() != static_cast<std::size_t>(icons.width) * icons.height) return false;
    const auto pad = static_cast<unsigned>(Inset(frame.dpi));
    const float dip = 96.f / static_cast<float>(frame.dpi);
    const auto w = icons.width + 2 * pad, h = icons.height + 2 * pad;
    if (!canvas.Begin(w * dip, h * dip, frame.dpi)) return false;
    int i = 0;
    for (const auto& cell : frame.cells) {
        const bool hot = i++ == hover;
        const float x = (static_cast<float>(cell.left + cell.right) / 2 + pad) * dip;
        const float y = (static_cast<float>(cell.top + cell.bottom) / 2 + pad) * dip;
        const float side = std::clamp(static_cast<float>(std::min(cell.right - cell.left,
            cell.bottom - cell.top)) * dip - 6.f, 20.f, 36.f);
        const WidgetRect tile{x - side / 2, y - side / 2, side, side};
        const float radius = side * .31f;
        // Backplates distinguish dark tray glyphs from the glass without
        // changing brand colours or interpolating the small original bitmaps.
        canvas.Rounded(tile, radius, 0xe3efff, hot ? .32f : .125f);
        if (hot) canvas.Line(tile.x + radius, tile.y + dip, tile.x + side - radius, tile.y + dip,
                             0xffffff, .4f, dip);
    }
    if (!canvas.Finish(foreground) || foreground.width < icons.width + pad ||
        foreground.height < icons.height + pad) return false;
    for (unsigned y = 0; y < icons.height; ++y) {
        auto* dst = foreground.pixels.data() + (y + pad) * foreground.width + pad;
        const auto* src = icons.pixels.data() + y * icons.width;
        for (unsigned x = 0; x < icons.width; ++x) {
            const auto pixel = src[x], a = pixel >> 24;
            if (a == 0) continue;
            if (a == 255) { dst[x] = pixel; continue; }
            const auto blend = [=](unsigned shift) {
                return std::min(255u, ((pixel >> shift) & 255u) +
                    (((dst[x] >> shift) & 255u) * (255u - a) + 127u) / 255u) << shift;
            };
            dst[x] = blend(0) | blend(8) | blend(16) | blend(24);
        }
    }
    return true;
}

namespace {
bool Visible(HWND hwnd, DWORD tid, RECT& box) {
    DWORD cloaked = 0;
    return hwnd && tid && GetWindowThreadProcessId(hwnd, nullptr) == tid &&
        IsWindowVisible(hwnd) && !IsIconic(hwnd) && GetWindowRect(hwnd, &box) && !IsRectEmpty(&box) &&
        SUCCEEDED(DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &cloaked, sizeof(cloaked))) && !cloaked;
}

// Only ask for button rectangles in the verified flyout. No app names,
// accessible text, window titles or adjacent desktop pixels are requested.
std::vector<RECT> ButtonSlots(HWND hwnd, RECT area, unsigned dpi) {
    using winrt::com_ptr;
    com_ptr<IUIAutomation> automation;
    if (FAILED(CoCreateInstance(__uuidof(CUIAutomation8), nullptr, CLSCTX_INPROC_SERVER,
                                IID_PPV_ARGS(automation.put())))) return {};
    if (const auto limits = automation.try_as<IUIAutomation2>()) {
        limits->put_ConnectionTimeout(200);
        limits->put_TransactionTimeout(200);
    }
    VARIANT type{};
    type.vt = VT_I4;
    type.lVal = UIA_ButtonControlTypeId;
    com_ptr<IUIAutomationCondition> filter;
    com_ptr<IUIAutomationCacheRequest> cache;
    if (FAILED(automation->CreatePropertyCondition(UIA_ControlTypePropertyId, type, filter.put())) ||
        FAILED(automation->CreateCacheRequest(cache.put())) || !cache || !filter ||
        FAILED(cache->AddProperty(UIA_BoundingRectanglePropertyId))) return {};
    const auto bridge = FindWindowExW(hwnd, nullptr, L"Windows.UI.Composition.DesktopWindowContentBridge", nullptr);
    for (const auto host : {bridge, hwnd}) {
        if (!host) continue;
        com_ptr<IUIAutomationElement> root;
        com_ptr<IUIAutomationElementArray> matches;
        int count = 0;
        if (FAILED(automation->ElementFromHandle(host, root.put())) || !root ||
            FAILED(root->FindAllBuildCache(TreeScope_Descendants, filter.get(), cache.get(), matches.put())) ||
            !matches || FAILED(matches->get_Length(&count)) || count < 1 || count > static_cast<int>(MaxCells)) continue;
        std::vector<RECT> slots;
        for (int i = 0; i < count; ++i) {
            com_ptr<IUIAutomationElement> button;
            RECT cell{};
            if (FAILED(matches->GetElement(i, button.put())) || !button ||
                FAILED(button->get_CachedBoundingRectangle(&cell)) || IsRectEmpty(&cell) ||
                cell.left < area.left || cell.top < area.top || cell.right > area.right || cell.bottom > area.bottom)
                continue;
            const auto side = MulDiv(cell.right-cell.left, 96, static_cast<int>(dpi));
            if (side < 24 || side > 64 || std::abs((cell.bottom-cell.top) - (cell.right-cell.left)) > 4) continue;
            OffsetRect(&cell, -area.left, -area.top);
            slots.push_back(cell);
        }
        if (!slots.empty()) return slots;
    }
    return {};
}

struct Request {
    std::atomic_bool opening{true}, cancel{false}, done{false};
    HWND source = nullptr;
    DWORD thread = 0;
    std::mutex mutex;
    std::shared_ptr<const TrayFrame> frame;

    void Stream() {
        TrayIconSource capture;
        if (!capture.Start(source)) {
            diag::Log("dock-tray", "Native panel retained: icon surface unavailable");
            return;
        }
        WidgetBitmap input;
        std::shared_ptr<const TrayFrame> last;
        const auto start = GetTickCount64();
        RECT bounds{};
        unsigned invalid = 0, dpi = 0;
        std::vector<RECT> slots;
        bool checked = false;
        while (!cancel && capture.Active() && Visible(source, thread, bounds)) {
            if (!last && GetTickCount64() - start > 1350) break;
            if (capture.Next(input) && !cancel) {
                const auto scale = GetDpiForWindow(source);
                if (dpi != scale || (last && (last->icons.width != input.width || last->icons.height != input.height))) {
                    slots.clear();
                    checked = false;
                    dpi = scale;
                }
                if (dpi && input.width == static_cast<unsigned>(bounds.right - bounds.left) &&
                    input.height == static_cast<unsigned>(bounds.bottom - bounds.top)) {
                    auto next = std::make_shared<TrayFrame>();
                    // At standard spacing the icon grid is sufficient. UIA is
                    // needed only if the layout cannot be inferred reliably.
                    bool found = ExtractTrayFrame(input, dpi, slots, *next);
                    if (!found && !checked && !cancel) {
                        checked = true;
                        slots = ButtonSlots(source, bounds, dpi);
                        if (!slots.empty()) found = ExtractTrayFrame(input, dpi, slots, *next);
                    }
                    if (found) {
                        invalid = 0;
                        if (!last || last->dpi != dpi || last->icons.width != input.width ||
                            last->icons.height != input.height || last->icons.pixels != next->icons.pixels) {
                            last = std::move(next);
                            std::lock_guard lock(mutex);
                            frame = last;
                        }
                    } else if (last && ++invalid > 1) break;
                }
            }
            Sleep(last ? 38 : 10);
        }
    }
    void Run(POINT anchor, TrayPlacement placement, unsigned dpi, bool custom) noexcept {
        try {
            if (!cancel && OpenTrayOverflow(anchor, placement, &source, custom ? Inset(dpi) : 0)) {
                thread = GetWindowThreadProcessId(source, nullptr);
                opening = false;
                if (custom && !cancel && thread) Stream();
            }
        } catch (...) { diag::Log("dock-tray", "Tray unavailable, leaving system handling intact"); }
        done = true;
        opening = false;
    }
};
} // namespace

struct TrayPanel::Impl {
    HINSTANCE instance = nullptr;
    HWND window = nullptr;
    std::shared_ptr<Request> request;
    std::shared_ptr<const TrayFrame> shown;
    std::unique_ptr<WidgetCanvas> canvas;
    TrayPanelSurface surface;
    WidgetBitmap foreground;
    Material dockLook = Material::None;
    std::optional<Material> overrideLook;
    int hover = -1;
    ULONGLONG started = 0;
    bool dirty = false;

    static LRESULT CALLBACK Proc(HWND hwnd, UINT message, WPARAM wp, LPARAM lp) {
        auto* self = reinterpret_cast<Impl*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
        if (message == WM_NCCREATE) {
            self = static_cast<Impl*>(reinterpret_cast<CREATESTRUCTW*>(lp)->lpCreateParams);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
        }
        if (message == WM_NCHITTEST) return HTTRANSPARENT;
        if (message == WM_MOUSEACTIVATE) return MA_NOACTIVATE;
        if (self) {
            if (message == LumeAcrylicChangedMessage || message == widget_corner::Message()) {
                self->dirty = true;
                return 0;
            }
            if (message == LumeMaterialStatusChangedMessage) {
                // Never enter material code recursively from a driver callback.
                return 0; // The short, visible-only Dock tick checks readiness.
            }
            if (message == WM_NCDESTROY) {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                self->window = nullptr;
            }
        }
        return DefWindowProcW(hwnd, message, wp, lp);
    }

    bool Create() {
        WNDCLASSEXW wc{sizeof(wc)};
        wc.hInstance = instance;
        wc.lpfnWndProc = Proc;
        wc.lpszClassName = ClassName;
        if (!RegisterClassExW(&wc) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) return false;
        // Never take focus, mouse capture or a keyboard hook. Explorer's
        // accessible icons, menus, tooltips and reordering remain interactive.
        constexpr DWORD flags = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST |
                                WS_EX_LAYERED | WS_EX_TRANSPARENT;
        window = CreateWindowExW(flags, ClassName, L"", WS_POPUP, 0, 0, 0, 0,
                                 nullptr, nullptr, instance, this);
        if (!window) return false;
        canvas = std::make_unique<WidgetCanvas>();
        return true;
    }

    void ClearVisual() noexcept {
        if (window) ShowWindow(window, SW_HIDE);
        surface.Detach();
        if (window) DestroyWindow(window);
        window = nullptr;
        shown.reset();
        foreground = {};
        canvas.reset();
        hover = -1;
        started = 0;
        dirty = false;
    }

    bool Update(Material look) {
        if (!request || request->done) return false;
        if (request->opening) return true;
        RECT box{};
        const auto source = request->source;
        if (!Visible(source, request->thread, box)) return false;
        std::shared_ptr<const TrayFrame> snapshot;
        {
            std::lock_guard lock(request->mutex);
            snapshot = request->frame;
        }
        if (!snapshot) return true;
        const int w = box.right - box.left, h = box.bottom - box.top;
        if (w != static_cast<int>(snapshot->icons.width) || h != static_cast<int>(snapshot->icons.height) ||
            GetDpiForWindow(source) != snapshot->dpi) {
            if (window) ClearVisual();
            return true;
        }
        const int pad = Inset(snapshot->dpi);
        const int x = box.left - pad, y = box.top - pad;
        RECT current{};
        const bool initial = !window;
        if (initial && !Create()) return false;
        const bool moved = initial || !GetWindowRect(window, &current) ||
            current.left != x || current.top != y || current.right != x+w+2*pad || current.bottom != y+h+2*pad;
        if (moved && !SetWindowPos(window, HWND_TOPMOST, x, y, w+2*pad, h+2*pad,
                                   SWP_NOACTIVATE | SWP_NOOWNERZORDER)) return false;
        POINT point{};
        int hot = -1;
        if (GetCursorPos(&point)) {
            point.x -= box.left;
            point.y -= box.top;
            for (std::size_t i = 0; i < snapshot->cells.size(); ++i)
                if (PtInRect(&snapshot->cells[i], point)) { hot = static_cast<int>(i); break; }
        }
        const auto selection = ControlCenterWindow::MaterialOverride();
        const auto now = GetTickCount64();
        if (initial || dockLook != look || overrideLook != selection) {
            dockLook = look;
            overrideLook = selection;
            started = now;
            dirty = true;
        }
        if (shown != snapshot || hover != hot) {
            if (!PaintTrayFrame(*canvas, *snapshot, hot, foreground)) return false;
            hover = hot;
            shown = snapshot;
            dirty = true;
        }
        if (surface.Check(now - started >= 1200) || moved || dirty) {
            dirty = false;
            if (!surface.Draw(window, source, dockLook, foreground, snapshot->dpi)) return false;
        }
        if (initial) {
            RECT latest{};
            if (!Visible(source, request->thread, latest) || !EqualRect(&latest, &box)) return false;
            ShowWindow(window, SW_SHOWNOACTIVATE);
            diag::Log("dock-tray", "Lens panel ready");
        }
        return true;
    }
};

TrayPanel::TrayPanel() : impl_(std::make_unique<Impl>()) {}
TrayPanel::~TrayPanel() { Close(); }

bool TrayPanel::Open(HINSTANCE instance, POINT anchor, TrayPlacement placement, unsigned dpi, bool custom) {
    if (Opening()) return false;
    Close();
    impl_->instance = instance;
    try {
        auto job = std::make_shared<Request>();
        impl_->request = job;
        // The worker never holds a Dock pointer, posts to a recycled HWND or
        // blocks the UI thread while the shell creates or closes the flyout.
        std::thread([job, anchor, placement, dpi, custom] { job->Run(anchor, placement, dpi, custom); }).detach();
        return true;
    } catch (...) {
        Close();
        return false;
    }
}

bool TrayPanel::Opening() const noexcept { return impl_->request && impl_->request->opening; }

bool TrayPanel::Poll(Material dockLook) {
    try {
        if (impl_->Update(dockLook)) return true;
    } catch (...) {
        diag::Log("dock-tray", "Rendering unavailable, using system panel");
    }
    Close();
    return false;
}

void TrayPanel::Close() noexcept {
    if (auto job = std::move(impl_->request)) job->cancel = true;
    impl_->ClearVisual();
}
} // namespace lume::platform::windows::control_center
