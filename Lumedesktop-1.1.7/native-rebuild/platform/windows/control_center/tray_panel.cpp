#include "platform/windows/control_center/tray_panel.h"
#include "platform/windows/control_center/tray_icon_source.h"
#include "platform/windows/control_center/tray_input_guard.h"
#include "platform/windows/control_center/tray_opening.h"
#include "platform/windows/control_center/tray_panel_surface.h"
#include "platform/windows/material/acrylic_background.h"
#include "platform/windows/widget_ui/widget_corner.h"
#include "platform/windows/diagnostics/runtime_log.h"
#include "platform/windows/tray_window_ids.h"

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
constexpr UINT AlignCoverMessage = WM_APP + 0x65e;
WPARAM NextCookie() {
    static std::atomic<WPARAM> next{1};
    return next.fetch_add(1);
}
constexpr auto ClassName = window_ids::TrayPanelClass;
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
bool SameIcons(const TrayFrame& a, const TrayFrame& b) {
    return a.dpi == b.dpi && a.icons.width == b.icons.width && a.icons.height == b.icons.height &&
        a.cells.size() == b.cells.size() && std::equal(a.cells.begin(), a.cells.end(), b.cells.begin(),
            [](const RECT& x, const RECT& y) { return EqualRect(&x, &y) != FALSE; }) &&
        a.icons.pixels == b.icons.pixels;
}

DWORD ShellOwner() noexcept {
    DWORD pid = 0;
    const HWND shell = GetShellWindow();
    return shell && GetWindowThreadProcessId(shell, &pid) ? pid : 0;
}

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
    std::atomic_bool opening{true}, presented{false}, cancel{false}, done{false};
    HWND source = nullptr;
    DWORD thread = 0;
    HWND cover = nullptr;
    WPARAM cookie = 0;
    unsigned anchorDpi = 96;
    // One manual-reset event per opening. Only the Explorer worker waits.
    HANDLE backingReady = nullptr;
    bool released = false; // UI thread only
    ~Request() { if (backingReady) CloseHandle(backingReady); }
    void ReleaseBacking() noexcept {
        if (!released && backingReady) released = SetEvent(backingReady) != FALSE;
    }
    void Cancel() noexcept { cancel = true; ReleaseBacking(); }
    bool AwaitBacking() const noexcept {
        if (cancel) return false;
        return !backingReady || (WaitForSingleObject(backingReady, 1500) == WAIT_OBJECT_0 && !cancel);
    }
    std::mutex mutex;
    std::shared_ptr<const TrayFrame> frame;

    void Stream() {
        TrayIconSource capture;
        TrayOpening openingState;
        using Step = TrayOpening::Step;
        const auto start = GetTickCount64();
        std::shared_ptr<const TrayFrame> last;
        WidgetBitmap input;
        RECT previous{};
        unsigned dpi = 0, reads = 0, rejected = 0, misaligned = 0;
        ULONGLONG queryAfter = start + 95, invalidSince = 0;
        std::vector<RECT> slots;
        bool pending = false;
        const char* reason = "timeout";
        while (!cancel) {
            RECT box{};
            const bool visible = Visible(source, thread, box);
            const auto scale = visible ? GetDpiForWindow(source) : 0u;
            const auto now = GetTickCount64();
            const auto step = openingState.Advance(now, box, scale, visible, capture.Active(), presented, cancel);
            if (step == Step::Stop) {
                if (!visible) reason = "closed";
                else if (!capture.Active()) reason = "source";
                break;
            }
            if (!EqualRect(&previous, &box) || dpi != scale) {
                slots.clear();
                previous = box;
                dpi = scale;
                queryAfter = now + 70;
                // WGC may have delivered a final-size frame before Explorer
                // committed the same bounds. Keep it until the two agree.
                if (!input.pixels.empty()) pending = true;
            }
            if (step == Step::Wait) { Sleep(8); continue; }
            if (step == Step::Start) {
                // Never invoke Explorer a second time. Reattach only while
                // the same popup is visible, on its original UI thread.
                if (cancel || presented) continue;
                if (GetWindowThreadProcessId(source, nullptr) != thread) {
                    reason = "retired";
                    break;
                }
                if (!capture.Start(source)) {
                    reason = "attach";
                    continue;
                }
                openingState.AttachedAt(GetTickCount64());
                if (openingState.Attempts() > 1) slots.clear();
                reason = "no-frame";
            }
            if (capture.Next(input)) {
                ++reads;
                pending = true;
            }
            if (cancel) break;
            if (!input.pixels.empty() && (pending || (invalidSince && now >= queryAfter))) {
                RECT current{};
                if (!Visible(source, thread, current) || !EqualRect(&current, &box) ||
                    !dpi || dpi != GetDpiForWindow(source) ||
                    input.width != static_cast<unsigned>(box.right - box.left) ||
                    input.height != static_cast<unsigned>(box.bottom - box.top)) {
                    if (pending) ++misaligned;
                    pending = false;
                    reason = "geometry";
                    if (last && !invalidSince) invalidSince = now;
                } else {
                    pending = false;
                    auto next = std::make_shared<TrayFrame>();
                    // A transient layout must never poison the automatic grid.
                    // Only retain UIA slots after they actually yielded icons.
                    bool found = ExtractTrayFrame(input, dpi, {}, *next);
                    if (!found && !slots.empty()) {
                        found = ExtractTrayFrame(input, dpi, slots, *next);
                        if (!found) slots.clear();
                    }
                    if (!found && now >= queryAfter && !cancel && capture.Active()) {
                        auto candidate = ButtonSlots(source, box, dpi);
                        queryAfter = GetTickCount64() + 240;
                        if (!candidate.empty() && ExtractTrayFrame(input, dpi, candidate, *next)) {
                            slots = std::move(candidate);
                            found = true;
                        }
                    }
                    if (found) {
                        invalidSince = 0;
                        reason = "not-presented";
                        if (!last || !SameIcons(*last, *next)) {
                            last = std::move(next);
                            std::lock_guard lock(mutex);
                            frame = last;
                        }
                    } else {
                        ++rejected;
                        reason = "layout";
                        if (!invalidSince) invalidSince = now;
                    }
                }
            }
            if (presented && invalidSince && now - invalidSince >= 360) break;
            Sleep(presented ? 38 : 10);
        }
        if (!presented && !cancel) {
            diag::Log("dock-tray", std::string("Native fallback stage=") + reason +
                " attempts=" + std::to_string(openingState.Attempts()) +
                " frames=" + std::to_string(reads) + " mismatches=" + std::to_string(misaligned) +
                " rejected=" + std::to_string(rejected) + " elapsed-ms=" + std::to_string(GetTickCount64() - start));
        }
    }
    void Run(POINT anchor, TrayPlacement placement, bool custom) noexcept {
        try {
            TrayCover prepare;
            if (cover) {
                prepare = [this](HWND overflow) -> HWND {
                    DWORD pid = 0;
                    if (cancel || !GetWindowThreadProcessId(cover, &pid) || pid != GetCurrentProcessId())
                        return nullptr;
                    DWORD_PTR result = 0;
                    if (SendMessageTimeoutW(cover, AlignCoverMessage, cookie, reinterpret_cast<LPARAM>(overflow),
                        SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT, 100, &result) && result)
                        return reinterpret_cast<HWND>(result);
                    return !cancel && IsWindowVisible(cover) ? cover : nullptr;
                };
            }
            if (!cancel && OpenTrayOverflow(anchor, placement, &source, custom ? Inset(anchorDpi) : 0,
                                            prepare, [this]() noexcept { return AwaitBacking(); })) {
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
    bool dirty = false;

    // Share a single immutable, extracted glyph layer with the renderer.
    // Raw captures, hover state, glass surfaces and HWNDs never enter the cache.
    // This is a preview only: never hand it to Request::frame or the input path.
    std::shared_ptr<const TrayFrame> cache;
    TrayInputGuard guard;
    DWORD cacheOwner = 0, sessionOwner = 0;
    bool cacheEnabled = true, previewIcons = false;
    ULONGLONG acceptAfter = 0;
    void Forget() noexcept {
        cache.reset();
        cacheOwner = 0;
        previousSizeDip = {208, 128};
    }
    void Remember(const std::shared_ptr<const TrayFrame>& frame) noexcept {
        // One normal 5 x 3 tray costs 104 KiB. Bound unusual grids to 4 MiB.
        if (!cacheEnabled || !sessionOwner || frame->icons.pixels.size() > 1024u * 1024u) {
            cache.reset();
            return;
        }
        cache = frame;
        cacheOwner = sessionOwner;
    }

    SIZE previousSizeDip{208, 128};
    POINT anchor{};
    TrayPlacement placement{};
    unsigned openingDpi = 96;
    HWND preparingSource = nullptr;
    ULONGLONG previewAt = 0;
    bool preparing = false, painting = false, synthetic = false;

    bool SourceRect(HWND source, RECT& box) const {
        if (synthetic) {
            return source == request->source && IsWindowVisible(source) && GetWindowRect(source, &box);
        }
        return Visible(source, request->thread, box);
    }

    HWND Front() const noexcept {
        if (const auto backing = surface.Backing()) return backing;
        return window;
    }

    void KeepBehindCover(HWND source) const {
        // Activation is asynchronous across Explorer's input queue. If a late
        // activation put the tray back above us, lower only that flyout, never
        // raise Lens over another application, context menu or tooltip.
        if (!window || !source || (!synthetic && !ShellOverflow(source))) return;
        HWND above = window;
        for (int i = 0; i != 16; ++i) {
            above = GetWindow(above, GW_HWNDPREV);
            if (!above) break;
            if (above != source) continue;
            SetWindowPos(source, Front(), 0, 0, 0, 0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS);
            break;
        }
    }

    bool Position(RECT box, unsigned dpi, bool& moved) {
        const int pad = Inset(dpi);
        InflateRect(&box, pad, pad);
        RECT current{};
        moved = !GetWindowRect(window, &current) || !EqualRect(&current, &box);
        return !moved || SetWindowPos(window, HWND_TOPMOST, box.left, box.top,
            box.right - box.left, box.bottom - box.top, SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    }

    bool Prepare(RECT box, unsigned dpi, HWND source) {
        if (!window || !preparing || painting || IsRectEmpty(&box) || dpi < 48 || dpi > 768) return false;
        const int w = box.right - box.left + 2 * Inset(dpi);
        const int h = box.bottom - box.top + 2 * Inset(dpi);
        if (w < 16 || h < 16 || w > 2240 || h > 2240) return false;
        painting = true;
        struct Finish { bool& flag; ~Finish() { flag = false; } } finish{painting};
        bool moved = false;
        if (!Position(box, dpi, moved)) return false;
        const bool size = foreground.width != static_cast<unsigned>(w) ||
                          foreground.height != static_cast<unsigned>(h) || openingDpi != dpi;
        if (size) {
            previewIcons = cache && cache->dpi == dpi &&
                cache->icons.width == static_cast<unsigned>(box.right - box.left) &&
                cache->icons.height == static_cast<unsigned>(box.bottom - box.top) &&
                PaintTrayFrame(*canvas, *cache, -1, foreground);
            openingDpi = dpi;
        }
        if (size && !previewIcons) {
            const float unit = 96.f / dpi, width = w * unit, height = h * unit;
            if (!canvas->Begin(width, height, dpi)) return false;
            // A small lens glint while waiting for fresh glyphs. These are
            // deliberately not a clickable grid of placeholder applications.
            for (int i = -1; i <= 1; ++i) {
                const float r = i == 0 ? 2.8f : 2.1f;
                canvas->Ellipse({width * .5f + i * 10.f - r, height * .5f - r, 2 * r, 2 * r},
                                0xf3f7ff, i == 0 ? .90f : .5f);
            }
            if (!canvas->Finish(foreground)) return false;
        }
        if (surface.Check() || source != preparingSource || size || moved || dirty) {
            dirty = false;
            if (!surface.Draw(window, source, dockLook, foreground, dpi, true)) return false;
            preparingSource = source;
        }
        if (!IsWindowVisible(window)) ShowWindow(window, SW_SHOWNOACTIVATE);
        return IsWindowVisible(window) != FALSE;
    }

    bool BeginCover(POINT point, TrayPlacement side, unsigned dpi, Material look) {
        anchor = point;
        placement = side;
        preparing = true;
        dockLook = look;
        overrideLook = ControlCenterWindow::MaterialOverride();
        previewAt = GetTickCount64();
        sessionOwner = synthetic ? GetCurrentProcessId() : ShellOwner();
        if (cache && (!cacheEnabled || !sessionOwner || cacheOwner != sessionOwner)) Forget();
        const SIZE size = cache && cache->dpi == dpi
            ? SIZE{static_cast<LONG>(cache->icons.width), static_cast<LONG>(cache->icons.height)}
            : SIZE{MulDiv(previousSizeDip.cx, static_cast<int>(dpi), 96),
                   MulDiv(previousSizeDip.cy, static_cast<int>(dpi), 96)};
        if (!Create()) return false;
        HWND existing = nullptr;
        if (!synthetic) {
            for (const auto* cls : {L"TopLevelWindowForOverflowXamlIsland", L"NotifyIconOverflowWindow"}) {
                const auto candidate = FindWindowW(cls, nullptr);
                if (ShellOverflow(candidate) && IsWindowVisible(candidate)) {
                    existing = candidate;
                    SetPropW(window, window_ids::TrayOverflowSourceProp, candidate);
                    break;
                }
            }
        }
        return Prepare(TrayTarget(point, side, size, Inset(dpi)), dpi, existing);
    }

    // Handle both the early Explorer SHOW event and the post-Invoke handoff.
    // Never move an unknown window, or change an Explorer window's styles.
    HWND CoverSource(HWND source, bool early) {
        if (!request || !request->opening || !request->cover || !preparing || !window || synthetic ||
            !ShellOverflow(source) || !IsWindowVisible(source)) return nullptr;
        RECT box{};
        if (!GetWindowRect(source, &box) || IsRectEmpty(&box)) return nullptr;
        const SIZE size{box.right-box.left, box.bottom-box.top};
        // Mark the shell source before it moves underneath the lens. The
        // glass engine must never treat that opaque grid as a backdrop.
        if (!SetPropW(window, window_ids::TrayOverflowSourceProp, source)) return nullptr;
        const auto target = TrayTarget(anchor, placement, size, Inset(request->anchorDpi));
        if (IsRectEmpty(&target)) return nullptr;
        if (early) {
            // Do not wait on Explorer from its accessibility callback.
            SetWindowPos(source, Front(), target.left, target.top, 0, 0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS);
            return window;
        }
        if (!Prepare(target, request->anchorDpi, source)) return nullptr;
        return Front();
    }

    bool PassInput() {
        if (!preparing) return true;
        const auto style = GetWindowLongPtrW(window, GWL_EXSTYLE);
        SetLastError(ERROR_SUCCESS);
        if (!SetWindowLongPtrW(window, GWL_EXSTYLE, style | WS_EX_TRANSPARENT) &&
            GetLastError() != ERROR_SUCCESS) return false;
        preparing = false;
        return true;
    }

    static LRESULT CALLBACK Proc(HWND hwnd, UINT message, WPARAM wp, LPARAM lp) {
        auto* self = reinterpret_cast<Impl*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
        if (message == WM_NCCREATE) {
            self = static_cast<Impl*>(reinterpret_cast<CREATESTRUCTW*>(lp)->lpCreateParams);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
        }
        if (message == WM_NCHITTEST) return self && self->preparing ? HTCLIENT : HTTRANSPARENT;
        if (message == WM_MOUSEACTIVATE) return self && self->preparing ? MA_NOACTIVATEANDEAT : MA_NOACTIVATE;
        if (message == AlignCoverMessage) {
            if (self && self->request && wp && self->request->cookie == wp) {
                try { return reinterpret_cast<LRESULT>(self->CoverSource(reinterpret_cast<HWND>(lp), false)); }
                catch (...) { return 0; }
            }
            return 0;
        }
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
        // Never activate. Block blind clicks during the preview only. Once
        // the icons match their targets, input goes directly to Explorer.
        const DWORD flags = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST |
                            WS_EX_LAYERED | (preparing ? 0u : WS_EX_TRANSPARENT);
        window = CreateWindowExW(flags, ClassName, L"", WS_POPUP, 0, 0, 0, 0,
                                 nullptr, nullptr, instance, this);
        if (!window) return false;
        canvas = std::make_unique<WidgetCanvas>();
        return true;
    }

    void ClearVisual() noexcept {
        guard.Close();
        if (window) ShowWindow(window, SW_HIDE);
        surface.Detach();
        if (window) {
            RemovePropW(window, window_ids::TrayOverflowSourceProp);
            DestroyWindow(window);
        }
        window = nullptr;
        shown.reset();
        foreground = {};
        canvas.reset();
        hover = -1;
        preparing = false;
        preparingSource = nullptr;
        previewAt = acceptAfter = 0;
        previewIcons = false;
        dirty = false;
    }

    bool Update(Material look) {
        if (!request || request->done) return false;
        if (painting) return true;
        const auto now = GetTickCount64();
        // A stalled Explorer or a cancelled operation must not leave a
        // non-click-through preview on the user's desktop.
        if (preparing && now - previewAt > 3600) return false;
        if (request->opening) {
            if (preparing && window && (surface.Check() || dirty)) {
                dirty = false;
                if (!surface.Draw(window, preparingSource, dockLook, foreground, openingDpi, true))
                    return false;
            }
            if (surface.CanOpen() && !request->released) {
                request->ReleaseBacking();
                diag::Log("dock-tray", surface.Live() ? "Glass ready before shell" : "Backing fallback before shell");
            }
            return true;
        }
        RECT box{};
        const auto source = request->source;
        if (!SourceRect(source, box)) return !synthetic && !request->presented;
        // Explorer may raise the flyout after a click or a menu dismissal
        // at any point during the lifetime of the panel.
        KeepBehindCover(source);
        const auto dpi = GetDpiForWindow(source);
        if (!dpi) return false;
        std::shared_ptr<const TrayFrame> snapshot;
        {
            std::lock_guard lock(request->mutex);
            snapshot = request->frame;
        }
        const int w = box.right - box.left, h = box.bottom - box.top;
        if (!snapshot || w != static_cast<int>(snapshot->icons.width) ||
            h != static_cast<int>(snapshot->icons.height) || dpi != snapshot->dpi) {
            // During the system transition keep the cover, but never let a
            // stale icon be used against a changed grid after presentation.
            if (preparing) return Prepare(box, dpi, source);
            if (window) ClearVisual();
            return true;
        }
        const bool first = !request->presented || !window;
        if (!window && !Create()) return false;
        bool moved = false;
        if (!Position(box, dpi, moved)) return false;
        POINT point{};
        int hot = -1;
        if (!synthetic && GetCursorPos(&point)) {
            point.x -= box.left;
            point.y -= box.top;
            for (std::size_t i = 0; i < snapshot->cells.size(); ++i)
                if (PtInRect(&snapshot->cells[i], point)) { hot = static_cast<int>(i); break; }
        }
        const auto selection = ControlCenterWindow::MaterialOverride();
        if (dockLook != look || overrideLook != selection) {
            dockLook = look;
            overrideLook = selection;
            dirty = true;
        }
        const bool different = shown != snapshot;
        if (first && previewIcons && !shown && cache && !SameIcons(*cache, *snapshot))
            acceptAfter = now + 32;
        if (first || different || hover != hot) {
            if (!PaintTrayFrame(*canvas, *snapshot, hot, foreground)) return false;
            hover = hot;
            shown = snapshot;
            dirty = true;
        }
        // Never replay a click from the preview. Give changed icons a paint
        // interval to settle before permitting native pointer input.
        const bool held = first && previewIcons && !synthetic &&
            ((GetAsyncKeyState(VK_LBUTTON) | GetAsyncKeyState(VK_RBUTTON) |
              GetAsyncKeyState(VK_MBUTTON)) & 0x8000);
        const bool wait = first && (now < acceptAfter || held);
        const bool redraw = surface.Check() || moved || dirty;
        if (redraw) {
            dirty = false;
            if (!surface.Draw(window, source, dockLook, foreground, dpi, wait)) return false;
        }
        if (wait) return true;
        if (first) {
            RECT latest{};
            if (!SourceRect(source, latest) || !EqualRect(&latest, &box) || GetDpiForWindow(source) != dpi) {
                // Explorer moved between composition and the flip. Keep the
                // same window and realign without showing native chrome.
                shown.reset();
                if (preparing) {
                    foreground = {};
                    return true;
                }
                ClearVisual();
                return true;
            }
            if (!IsWindowVisible(window)) ShowWindow(window, SW_SHOWNOACTIVATE);
            if (!IsWindowVisible(window)) return false;
        }
        if ((first || redraw) && !guard.Sync(window, *snapshot, Inset(dpi), surface.RadiusPixels()))
            return false;
        if (first) {
            if (!PassInput()) return false;
            request->presented = true;
            previousSizeDip = {MulDiv(w, 96, static_cast<int>(dpi)), MulDiv(h, 96, static_cast<int>(dpi))};
            diag::Log("dock-tray", "Lens panel ready");
        }
        if (first || different) Remember(snapshot);
        return true;
    }
};

TrayPanel::TrayPanel() : impl_(std::make_unique<Impl>()) {}
TrayPanel::~TrayPanel() { Close(); }

bool TrayPanel::Open(HINSTANCE instance, POINT anchor, TrayPlacement placement, unsigned dpi, bool custom,
                     Material dockLook) {
    if (Opening()) return false;
    Close();
    impl_->instance = instance;
    try {
        auto job = std::make_shared<Request>();
        impl_->request = job;
        job->anchorDpi = dpi;
        if (!custom) impl_->Forget();
        if (custom) {
            job->backingReady = CreateEventW(nullptr, TRUE, FALSE, nullptr);
            if (job->backingReady && impl_->BeginCover(anchor, placement, dpi, dockLook)) {
                job->cover = impl_->window;
                if (impl_->surface.CanOpen()) job->ReleaseBacking();
                job->cookie = NextCookie();
                diag::Log("dock-tray", impl_->previewIcons ? "Lens cached icons ready" : "Lens cover ready");
            } else {
                impl_->ClearVisual();
                job->ReleaseBacking();
                custom = false;
            }
        }
        // The worker owns only a request, never the Dock session or UI state.
        std::thread([job, anchor, placement, custom] { job->Run(anchor, placement, custom); }).detach();
        return true;
    } catch (...) {
        Close();
        return false;
    }
}

void TrayPanel::OnShellShow(HWND hwnd) noexcept {
    try { impl_->CoverSource(hwnd, true); } catch (...) {}
}

bool TrayPanel::OpenForTest(HINSTANCE instance, POINT anchor, TrayPlacement placement, unsigned dpi,
                            Material dockLook, HWND source) {
    BOOL input = TRUE;
    DWORD size = 0;
    const auto thread = GetCurrentThreadId();
    if (!source || GetWindowThreadProcessId(source, nullptr) != thread ||
        !GetUserObjectInformationW(GetThreadDesktop(thread), UOI_IO, &input, sizeof(input), &size) ||
        input || !IsWindowVisible(source)) return false;
    Close();
    impl_->instance = instance;
    impl_->synthetic = true;
    auto job = std::make_shared<Request>();
    job->source = source;
    job->thread = thread;
    job->anchorDpi = dpi;
    job->opening = false;
    impl_->request = job;
    if (impl_->BeginCover(anchor, placement, dpi, dockLook)) return true;
    Close();
    return false;
}

void TrayPanel::SupplyForTest(const TrayFrame& frame) {
    if (impl_->synthetic && impl_->request)
        impl_->request->frame = std::make_shared<TrayFrame>(frame);
}

const WidgetBitmap* TrayPanel::ForegroundForTest() const noexcept {
    return impl_->synthetic && !impl_->foreground.pixels.empty() ? &impl_->foreground : nullptr;
}

HWND TrayPanel::GuardForTest() const noexcept {
    return impl_->synthetic ? impl_->guard.Handle() : nullptr;
}

void TrayPanel::Invalidate() noexcept {
    Close();
    impl_->Forget();
}

void TrayPanel::DisableCache() noexcept {
    impl_->cacheEnabled = false;
    Invalidate();
}

bool TrayPanel::ShowingAt(POINT point, TrayPlacement side, unsigned dpi) const noexcept {
    // A second press on a still-open popup must not tear down its real
    // backing and briefly uncover Explorer. A closed source starts fresh.
    const auto& job = impl_->request;
    RECT box{};
    return job && job->presented && !job->done && !job->cancel && impl_->window &&
           IsWindowVisible(impl_->window) && impl_->anchor.x == point.x &&
           impl_->anchor.y == point.y && impl_->placement == side && job->anchorDpi == dpi &&
           impl_->SourceRect(job->source, box);
}

bool TrayPanel::Opening() const noexcept {
    // Do not tear down a still-pending first frame on a rapid second click.
    return impl_->request && !impl_->request->done && !impl_->request->presented;
}

bool TrayPanel::Poll(Material dockLook) {
    try {
        if (impl_->Update(dockLook)) return true;
        const auto& job = impl_->request;
        if (job && !job->done && !job->presented && !job->opening)
            diag::Log("dock-tray", "Native fallback stage=panel-draw");
    } catch (...) {
        diag::Log("dock-tray", "Rendering unavailable, using system panel");
    }
    Close();
    return false;
}

void TrayPanel::Close() noexcept {
    if (auto job = std::move(impl_->request)) job->Cancel();
    impl_->ClearVisual();
    impl_->synthetic = false;
}
} // namespace lume::platform::windows::control_center
