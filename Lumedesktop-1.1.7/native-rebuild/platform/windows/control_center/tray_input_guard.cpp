#include "tray_input_guard.h"
#include "tray_panel.h"

#include <algorithm>
#include <cmath>
#include <cwchar>

namespace lume::platform::windows::control_center {
namespace {
constexpr wchar_t GuardClass[] = L"Lens.Dock.TrayInputGuard";

bool TrayBounds(HWND owner, RECT& box) noexcept {
    DWORD pid = 0;
    wchar_t name[64]{};
    return owner && GetWindowThreadProcessId(owner, &pid) == GetCurrentThreadId() &&
        pid == GetCurrentProcessId() && GetClassNameW(owner, name, ARRAYSIZE(name)) &&
        !std::wcscmp(name, L"Lens.Dock.TrayPanel") && IsWindowVisible(owner) && !IsIconic(owner) &&
        GetWindowRect(owner, &box) && !IsRectEmpty(&box);
}

HRGN Rounded(int left, int top, int right, int bottom, int diameter) noexcept {
    // GDI's rounded region omits the last scanline and column.
    if (diameter < 2) return CreateRectRgn(left, top, right, bottom);
    return CreateRoundRectRgn(left, top, right + 1, bottom + 1, diameter, diameter);
}

bool ApplyRegion(HWND window, const TrayFrame& frame, int pad, int diameter) noexcept {
    const auto w = static_cast<int>(frame.icons.width), h = static_cast<int>(frame.icons.height);
    const HRGN mask = Rounded(0, 0, w + 2 * pad, h + 2 * pad, diameter);
    if (!mask) return false;
    const float dip = 96.f / frame.dpi;
    for (const auto& cell : frame.cells) {
        if (cell.left < 0 || cell.top < 0 || cell.right > w || cell.bottom > h || IsRectEmpty(&cell)) {
            DeleteObject(mask);
            return false;
        }
        // Match PaintTrayFrame's tile, including its inset and rounded corners.
        const float side = std::clamp(static_cast<float>(std::min(cell.right - cell.left,
            cell.bottom - cell.top)) * dip - 6.f, 20.f, 36.f) / dip;
        const float x = pad + (cell.left + cell.right) * .5f;
        const float y = pad + (cell.top + cell.bottom) * .5f;
        const HRGN button = Rounded(std::lround(x - side * .5f), std::lround(y - side * .5f),
            std::lround(x + side * .5f), std::lround(y + side * .5f), std::lround(side * .62f));
        const auto result = button ? CombineRgn(mask, mask, button, RGN_DIFF) : ERROR;
        if (button) DeleteObject(button);
        if (result == ERROR || result == NULLREGION) {
            DeleteObject(mask);
            return false;
        }
    }
    if (SetWindowRgn(window, mask, TRUE)) return true;  // USER owns the region now.
    DeleteObject(mask);
    return false;
}
}  // namespace

LRESULT CALLBACK TrayInputGuard::Proc(HWND hwnd, UINT message, WPARAM wp, LPARAM lp) noexcept {
    if (message == WM_NCCREATE) {
        const auto* create = reinterpret_cast<const CREATESTRUCTW*>(lp);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(create->lpCreateParams));
    } else if (message == WM_NCDESTROY) {
        auto* self = reinterpret_cast<TrayInputGuard*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
        if (self && self->window_ == hwnd) self->window_ = nullptr;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
    }
    if (message == WM_NCHITTEST) return HTCLIENT;
    if (message == WM_MOUSEACTIVATE) return MA_NOACTIVATEANDEAT;
    if (message == WM_POINTERACTIVATE) return PA_NOACTIVATE;
    if (message >= WM_XBUTTONDOWN && message <= WM_XBUTTONDBLCLK) return TRUE;
    if ((message >= WM_MOUSEFIRST && message <= WM_MOUSELAST) || message == WM_CONTEXTMENU ||
        message == WM_POINTERDOWN || message == WM_POINTERUP || message == WM_POINTERUPDATE ||
        message == WM_POINTERWHEEL || message == WM_POINTERHWHEEL) return 0;
    return DefWindowProcW(hwnd, message, wp, lp);
}

bool TrayInputGuard::Sync(HWND owner, const TrayFrame& frame, int paddingPx, float radiusPx) noexcept {
    const auto fail = [this] { Close(); return false; };
    RECT box{};
    if (!TrayBounds(owner, box) || paddingPx < 0 || paddingPx > 96 ||
        !std::isfinite(radiusPx) || radiusPx < 0 || frame.dpi < 48 || frame.dpi > 768 ||
        !frame.icons.width || !frame.icons.height || frame.icons.width > 2048 || frame.icons.height > 2048 ||
        frame.cells.empty() || frame.cells.size() > cells_.size()) return fail();
    const int w = box.right - box.left, h = box.bottom - box.top;
    if (w != static_cast<int>(frame.icons.width) + 2 * paddingPx ||
        h != static_cast<int>(frame.icons.height) + 2 * paddingPx) return fail();
    const int diameter = std::lround(std::min(radiusPx * 2.f, static_cast<float>(std::min(w, h))));
    if (window_ && GetWindow(window_, GW_OWNER) != owner) Close();
    const bool layout = !window_ || dpi_ != frame.dpi || padding_ != paddingPx || diameter_ != diameter ||
        w != bounds_.right - bounds_.left || h != bounds_.bottom - bounds_.top ||
        count_ != frame.cells.size() || !std::equal(frame.cells.begin(), frame.cells.end(), cells_.begin(),
            [](const RECT& a, const RECT& b) { return EqualRect(&a, &b) != FALSE; });
    if (!window_) {
        WNDCLASSEXW wc{sizeof(wc)};
        wc.hInstance = reinterpret_cast<HINSTANCE>(GetWindowLongPtrW(owner, GWLP_HINSTANCE));
        wc.lpfnWndProc = Proc;
        wc.lpszClassName = GuardClass;
        wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        wc.hbrBackground = static_cast<HBRUSH>(GetStockObject(BLACK_BRUSH));
        if (!RegisterClassExW(&wc) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) return fail();
        window_ = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED, GuardClass, L"",
            WS_POPUP, box.left, box.top, w, h, owner, nullptr, wc.hInstance, this);
        if (!window_ || !SetLayeredWindowAttributes(window_, 0, 1, LWA_ALPHA)) return fail();
    }
    if (layout) {
        if (!ApplyRegion(window_, frame, paddingPx, diameter)) return fail();
        std::copy(frame.cells.begin(), frame.cells.end(), cells_.begin());
        count_ = frame.cells.size();
        dpi_ = frame.dpi;
        padding_ = paddingPx;
        diameter_ = diameter;
    }
    // Keep this owned popup immediately above the tray. Never raise the tray,
    // its backing or the guard over a context menu or another application.
    const HWND above = GetWindow(owner, GW_HWNDPREV);
    const bool show = !IsWindowVisible(window_);
    if (!show && above == window_ && EqualRect(&box, &bounds_)) return true;
    UINT flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    if (show) flags |= SWP_SHOWWINDOW;
    if (above == window_) flags |= SWP_NOZORDER;
    if (!SetWindowPos(window_, above == window_ ? nullptr : above, box.left, box.top, w, h, flags)) return fail();
    bounds_ = box;
    return true;
}

void TrayInputGuard::Close() noexcept {
    if (window_) DestroyWindow(window_);
    window_ = nullptr;
    bounds_ = {};
    count_ = 0;
}
}  // namespace lume::platform::windows::control_center
