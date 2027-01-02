// All input is synthetic. An optional PNG path enables a glass preview using
// the same foreground renderer and a generated wallpaper on a non-input desktop.
#include "platform/windows/control_center/tray_panel.h"
#include "platform/windows/control_center/tray_panel_surface.h"
#include "platform/windows/control_center/tray_opening.h"
#include "platform/windows/material/acrylic_background.h"
#include "platform/windows/material/glass_scope.h"
#include <windows.h>
#include <objbase.h>
#include <gdiplus.h>
#include <algorithm>
#include <cmath>
#include <iostream>
#include <optional>
#include <stdexcept>
#include <thread>

using namespace lume::platform::windows;
namespace cc = lume::platform::windows::control_center;
namespace {
void Check(bool ok, const char* reason) {
    if (!ok) throw std::runtime_error(reason);
}

// One timeline represents a single invocation of the native popup. Start
// reconnects only its capture session. No window, timer or sleep is involved.
using Step = cc::TrayOpening::Step;
struct Timeline {
    cc::TrayOpening opening;
    RECT box{-500,300,-292,428};
    unsigned dpi = 96;
    bool visible = true, active = false, presented = false, cancelled = false;
    unsigned starts = 0;
    Step At(unsigned ms) {
        const auto step = opening.Advance(0x100000100ULL + ms, box, dpi,
            visible, active, presented, cancelled);
        if (step == Step::Start) { ++starts; active = true; }
        return step;
    }
    void Begin() {
        Check(At(0) == Step::Wait && At(23) == Step::Wait && At(24) == Step::Start,
            "wait for 24 ms of stable geometry before capturing");
    }
};

void FirstClickScenarios() {
    Timeline normal;
    normal.Begin();
    Check(normal.At(32) == Step::Read, "read the first frame without a second click");
    normal.presented = true;
    Check(normal.At(225) == Step::Read && normal.At(2000) == Step::Read && normal.starts == 1,
        "opening timeouts no longer apply to a presented panel");
    normal.visible = false;
    Check(normal.At(2001) == Step::Stop, "closing a presented panel stops immediately");
    normal.visible = true;
    Check(normal.At(2026) == Step::Stop, "a closed request cannot follow a newly visible popup");

    // An empty first frame can be the only frame WGC emits for a static popup.
    Timeline blank;
    blank.Begin();
    Check(blank.At(35) == Step::Read && blank.At(223) == Step::Read,
        "allow the first capture session time to return a usable frame");
    Check(blank.At(224) == Step::Start && blank.At(235) == Step::Read,
        "a blank first capture reconnects after 200 ms on the same click");
    blank.presented = true;
    Check(blank.At(1800) == Step::Read && blank.starts == 2, "recovered panel stays active");

    Timeline transition;
    Check(transition.At(0) == Step::Wait, "observe initial Explorer geometry");
    transition.visible = false;
    Check(transition.At(12) == Step::Wait && transition.At(100) == Step::Wait,
        "a short invisible interval during the opening animation is recoverable");
    transition.visible = true;
    transition.box.right += 40;
    Check(transition.At(105) == Step::Wait, "a changed size needs a fresh stability interval");
    transition.dpi = 144;
    transition.box = {-500,300,-188,492};
    Check(transition.At(120) == Step::Wait && transition.At(143) == Step::Wait &&
        transition.At(144) == Step::Start, "settle again after a DPI transition");

    Timeline hidden;
    Check(hidden.At(0) == Step::Wait, "begin a popup that closes before capture");
    hidden.visible = false;
    Check(hidden.At(5) == Step::Wait && hidden.At(104) == Step::Wait &&
        hidden.At(105) == Step::Stop && hidden.starts == 0,
        "do not restart capture after the 100 ms visibility grace period");

    Timeline invalid;
    invalid.Begin();
    for (unsigned t = 34; t < 1500; t += 10) {
        const auto expected = (t == 224 || t == 624) ? Step::Start : Step::Read;
        Check(invalid.At(t) == expected, "unusable frames retry after 200 and then 400 ms");
    }
    Check(invalid.At(1500) == Step::Stop && invalid.starts == 3,
        "repeated unusable frames exhaust only three attempts");

    Timeline disconnected;
    disconnected.Begin();
    disconnected.active = false;
    Check(disconnected.At(50) == Step::Wait && disconnected.At(224) == Step::Start,
        "a lost capture session can recover before presentation");
    disconnected.presented = true;
    disconnected.active = false;
    Check(disconnected.At(260) == Step::Stop, "stop if a presented panel loses its source");

    Timeline moving;
    for (unsigned ms = 0; ms < 1500; ms += 20) {
        moving.box.right += 1;
        Check(moving.At(ms) == Step::Wait, "moving bounds cannot start a capture");
    }
    Check(moving.At(1500) == Step::Stop, "geometry changes do not extend the overall 1.5 s limit");

    Timeline cancel;
    cancel.Begin();
    cancel.cancelled = true;
    Check(cancel.At(224) == Step::Stop && cancel.starts == 1, "cancellation wins over a due retry");
    cancel.cancelled = false;
    Check(cancel.At(260) == Step::Stop, "cancellation is final for this request");
}

constexpr int Count = 13;
constexpr std::uint32_t Colors[Count] = {
    0xff2598ff,0xffffba39,0xff14cabb,0xff9072ff,0xfff05a70,
    0xff44c780,0xff4787ef,0xfffa7636,0xffed5f9f,0xff55c9f7,
    0xff35b8ad,0xff8962eb,0xffe34c54
};
int Px(int dip, unsigned dpi) { return MulDiv(dip, static_cast<int>(dpi), 96); }
std::vector<RECT> Slots(unsigned dpi) {
    std::vector<RECT> slots;
    for (int i = 0; i < Count; ++i) {
        const int x = 4 + 40 * (i % 5), y = 4 + 40 * (i / 5);
        slots.push_back({Px(x,dpi),Px(y,dpi),Px(x+40,dpi),Px(y+40,dpi)});
    }
    return slots;
}
std::uint32_t Pixel(const WidgetBitmap& image, int x, int y) {
    Check(x >= 0 && y >= 0 && static_cast<unsigned>(x) < image.width &&
        static_cast<unsigned>(y) < image.height, "pixel falls inside the frame");
    return image.pixels.at(static_cast<std::size_t>(y) * image.width + x);
}
void CheckPixels(const WidgetBitmap& image) {
    Check(image.pixels.size() == std::size_t(image.width) * image.height, "complete bitmap");
    for (const auto pixel : image.pixels) {
        const unsigned alpha = pixel >> 24;
        Check((pixel & 255) <= alpha && ((pixel >> 8) & 255) <= alpha &&
            ((pixel >> 16) & 255) <= alpha, "foreground stores premultiplied BGRA");
    }
}

void GlassOpeningScenarios() {
    cc::TrayGlassGate gate;
    const auto waiting = [&] { return !gate.CanOpen() && !gate.NeedsSolid() && !gate.Live(); };
    const auto live = [&] { return gate.CanOpen() && !gate.NeedsSolid() && gate.Live(); };
    const auto covered = [&] { return gate.CanOpen() && gate.NeedsSolid() && !gate.Live(); };
    constexpr ULONGLONG start = 0x100000100ULL;
    gate.Begin(true, start);
    Check(waiting(), "transparent warmup keeps Explorer closed");
    gate.Observe(false, false, true, start+2);
    Check(waiting(), "correct stacking alone does not imply a presented glass frame");
    gate.Observe(false, true, false, start+4);
    Check(waiting(), "a committed but misplaced frame cannot cover the native tray");
    gate.Observe(false, true, true, start+5);
    Check(live(), "the first ordered glass frame opens immediately without a fade");
    gate.Observe(false, true, true, start+6);
    Check(live(), "an ordered frame stays visible during the source handoff");
    gate.Observe(false, true, false, start+7);
    Check(covered(), "lost stacking covers the already open tray immediately");
    gate.Observe(false, true, true, start+8);
    Check(live(), "restored stacking removes the solid backing on the same tick");
    gate.Observe(false, false, true, start+9);
    Check(covered(), "a missing frame cannot expose the open tray");

    gate.Begin(true, start+1000);
    Check(waiting(), "a subsequent opening starts with no stale cover state");
    gate.Observe(false, false, false, start+1499);
    Check(waiting(), "a slow material has its full warmup interval");
    gate.Observe(false, false, false, start+1500);
    Check(covered(), "500 ms timeout permits only a covered opening");
    gate.Observe(false, true, true, start+1501);
    Check(live(), "a late glass frame replaces the timeout backing immediately");

    gate.Begin(true, start+2000);
    gate.Observe(true, false, false, start+2001);
    Check(covered(), "a failed renderer opens with an opaque backing without waiting");
    gate.Observe(false, true, true, start+2002);
    Check(live(), "recovered material can replace the failure backing");
    gate.Begin(false, start+3000);
    Check(gate.CanOpen(), "non-glass modes do not wait for a glass frame");
}

void GlassUnderlayPixels(WidgetCanvas& canvas, unsigned dpi) {
    constexpr WidgetRect bounds{0,0,232,152};
    const auto draw = [&](bool preparing, bool solid) {
        WidgetBitmap image;
        Check(canvas.Begin(bounds.width,bounds.height,dpi), "begin isolated glass background");
        cc::PaintTrayUnderlay(canvas,bounds,22.f,preparing,solid);
        Check(canvas.Finish(image), "read isolated glass background");
        CheckPixels(image);
        Check(!Pixel(image,0,0), "the underlay leaves the rounded corners clear");
        return image;
    };
    const auto warm = draw(true,false), ready = draw(false,false);
    const auto failed = draw(true,true), lost = draw(false,true);
    const int pad = Px(12,dpi), right = Px(220,dpi), bottom = Px(140,dpi);
    for (int y = pad; y < bottom; ++y) {
        for (int x = pad; x < right; ++x) {
            const auto alpha = Pixel(warm,x,y) >> 24;
            Check(alpha && alpha <= 4, "warmup keeps only a faint pointer hit surface");
            Check(!Pixel(ready,x,y), "ready glass has no tinted overlay");
            Check((Pixel(failed,x,y) >> 24) == 255 && (Pixel(lost,x,y) >> 24) == 255,
                "failure or lost coverage conceals the complete native icon area");
        }
    }
    // Premultiplied colors and alpha bound the change over any backdrop.
    Check(warm.pixels.size() == ready.pixels.size(), "warm and ready frames share one extent");
    for (std::size_t i = 0; i < warm.pixels.size(); ++i) {
        for (unsigned shift : {0u,8u,16u,24u}) {
            const int a = static_cast<int>((warm.pixels[i] >> shift) & 255);
            const int b = static_cast<int>((ready.pixels[i] >> shift) & 255);
            Check(std::abs(a-b) <= 4, "reveal does not flash a blue-gray placeholder");
        }
    }
}

// Runs only on the fixture's non-input desktop. All test HWNDs belong to this
// thread, so a hit-test query never sends input to another application.
void PreviewHandoff(const cc::TrayFrame& frame) {
    using Material = ControlCenterWindow::Material;
    constexpr POINT anchor{360,400};
    constexpr int pad = 12, width = 208, height = 128;
    const auto instance = GetModuleHandleW(nullptr);
    struct DpiContext {
        DPI_AWARENESS_CONTEXT previous = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE);
        ~DpiContext() { if (previous) SetThreadDpiAwarenessContext(previous); }
    } dpi;
    Check(dpi.previous && frame.dpi == 96 && frame.icons.width == width && frame.icons.height == height,
        "use a fixed 96 DPI synthetic popup");
    struct Fixture {
        HWND hwnd;
        ~Fixture() { if (hwnd) DestroyWindow(hwnd); }
    } source{CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, L"STATIC", L"", WS_POPUP,
        anchor.x - width/2, anchor.y - pad - height, width, height, nullptr, nullptr, instance, nullptr)};
    Check(source.hwnd && GetDpiForWindow(source.hwnd) == frame.dpi, "create a local popup at fixture DPI");
    ShowWindow(source.hwnd, SW_SHOWNOACTIVATE);
    Check(IsWindowVisible(source.hwnd) != FALSE, "synthetic source is visible on the private desktop");
    ControlCenterWindow::SetMaterialOverride(std::nullopt);
    cc::TrayPanel panel;
    const auto find = [] { return FindWindowW(L"Lens.Dock.TrayPanel", nullptr); };
    const auto blocked = [&](HWND window) {
        Check(window && GetWindowThreadProcessId(window,nullptr) == GetCurrentThreadId() &&
            IsWindowVisible(window) && panel.Opening(), "the preview stays visible until input handoff");
        const auto style = GetWindowLongPtrW(window,GWL_EXSTYLE);
        Check((style & WS_EX_NOACTIVATE) && !(style & WS_EX_TRANSPARENT) && GetActiveWindow() != window,
            "preview blocks click-through without taking activation");
        RECT bounds{};
        Check(GetWindowRect(window,&bounds) && !IsRectEmpty(&bounds), "preview covers a visible area");
        const auto point = MAKELPARAM(bounds.left + pad + 24, bounds.top + pad + 24);
        Check(SendMessageW(window,WM_NCHITTEST,0,point) == HTCLIENT &&
            SendMessageW(window,WM_MOUSEACTIVATE,reinterpret_cast<WPARAM>(window),
                         MAKELPARAM(HTCLIENT,WM_LBUTTONDOWN)) == MA_NOACTIVATEANDEAT,
            "the preview consumes a press over the first slot without activating");
    };
    const auto open = [&] {
        Check(!find(), "start without a leftover preview");
        Check(panel.OpenForTest(instance, anchor, cc::TrayPlacement::Above, frame.dpi,
            Material::None, source.hwnd), "open a synthetic preview");
        const auto window = find();
        blocked(window);
        Check(!panel.GuardForTest(), "the blocking preview has no icon holes or separate guard");
        return window;
    };
    const auto icon = [&](std::size_t index) {
        const auto* image = panel.ForegroundForTest();
        Check(image != nullptr, "the preview has a foreground before its first poll");
        const auto& slot = frame.cells.at(index);
        return Pixel(*image, pad + (slot.left + slot.right)/2, pad + (slot.top + slot.bottom)/2);
    };
    const auto checkA = [&] {
        Check(icon(0) == Colors[0] && icon(1) == Colors[1] && icon(Count-1) == Colors[Count-1],
            "the first successful grid is visible without waiting for another capture");
    };
    const auto early = open();
    Check(!icon(0) && !icon(1), "the cold preview has no cached icons");
    panel.Close();
    Check(!IsWindow(early) && !find() && !panel.Opening() && IsWindowVisible(source.hwnd),
        "early close removes the preview and leaves the source alone");

    const auto window = open();
    const auto higher = [](HWND above, HWND below) {
        for (unsigned i = 0; above && i < 64; ++i) {
            above = GetWindow(above, GW_HWNDNEXT);
            if (above == below) return true;
        }
        return false;
    };
    const auto promoteSource = [&] {
        Check(SetWindowPos(source.hwnd, HWND_TOPMOST, 0, 0, 0, 0,
              SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) != FALSE, "simulate asynchronous shell activation");
        if (!higher(source.hwnd, window)) {
            Check(SetWindowPos(window, source.hwnd, 0, 0, 0, 0,
                  SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) != FALSE,
                  "place test panel under the mock tray");
        }
        Check(higher(source.hwnd, window), "fixture has exposed the native layer");
    };
    promoteSource();
    Check(panel.Poll(Material::None) && panel.Opening() && higher(window, source.hwnd),
          "keep the native flyout underneath the first Lens paint");
    panel.SupplyForTest(frame);
    Check(panel.Poll(Material::None) && !panel.Opening() && find() == window &&
        IsWindowVisible(window), "present icons on the original preview HWND");
    RECT expected{}, actual{};
    Check(GetWindowRect(source.hwnd,&expected) && GetWindowRect(window,&actual),
        "read private popup positions");
    InflateRect(&expected,pad,pad);
    Check(EqualRect(&expected,&actual) && actual.bottom == anchor.y &&
        (actual.left + actual.right)/2 == anchor.x, "align icons with the source inside the Lens padding");
    const auto style = GetWindowLongPtrW(window,GWL_EXSTYLE);
    Check((style & WS_EX_TRANSPARENT) && (style & WS_EX_NOACTIVATE) && GetActiveWindow() != window &&
        SendMessageW(window,WM_NCHITTEST,0,MAKELPARAM(actual.left+pad+24,actual.top+pad+24)) == HTTRANSPARENT,
        "presented icons pass clicks through to the source without activating Lens");
    const auto checkGuard = [&](HWND cover, bool lastSlotEmpty) {
        const HWND guard = panel.GuardForTest();
        RECT pane{}, bounds{};
        Check(guard && IsWindowVisible(guard) && GetWindowThreadProcessId(guard,nullptr) == GetCurrentThreadId() &&
              GetWindowRect(cover,&pane) && GetWindowRect(guard,&bounds) && higher(guard, source.hwnd),
              "the input guard sits above the synthetic flyout");
        struct Region {
            HRGN shape = CreateRectRgn(0,0,0,0);
            ~Region() { if (shape) DeleteObject(shape); }
        } region;
        Check(region.shape && GetWindowRgn(guard, region.shape) == COMPLEXREGION,
              "the input guard has an explicit region with cutouts");
        const auto intercepts = [&](int x, int y) {
            return PtInRegion(region.shape, pane.left - bounds.left + x, pane.top - bounds.top + y) != FALSE;
        };
        Check(intercepts(1, pad+height/2) && intercepts(pad+44, pad+24) && intercepts(pad+144, pad+104),
              "the surround, inter-icon gap and unused slot block the native flyout");
        Check(!intercepts(pad+24, pad+24) && !intercepts(0, 0),
              "the first icon and the transparent outer corner remain open");
        Check(intercepts(pad+104, pad+104) == lastSlotEmpty,
              "only an occupied final slot has a hit-test opening");
        return guard;
    };
    Check(panel.ShowingAt(anchor, cc::TrayPlacement::Above, frame.dpi) &&
          !panel.ShowingAt({anchor.x + 100, anchor.y}, cc::TrayPlacement::Above, frame.dpi) &&
          !panel.ShowingAt(anchor, cc::TrayPlacement::Below, frame.dpi) &&
          !panel.ShowingAt(anchor, cc::TrayPlacement::Above, frame.dpi + 24),
          "repeat presses reuse only a still-open panel at the same Dock position");
    const auto guardA = checkGuard(window, false);
    Sleep(340); // Exercise the steady state after the old 300 ms opening guard.
    promoteSource();
    Check(panel.Poll(Material::None) && higher(window, source.hwnd),
          "an activation long after opening cannot cover the Lens panel");
    checkGuard(window, false);
    ShowWindow(source.hwnd,SW_HIDE);
    Check(!panel.ShowingAt(anchor, cc::TrayPlacement::Above, frame.dpi),
          "a hidden source can reopen even before the next Dock tick");
    Check(!panel.Poll(Material::None) && !IsWindow(window) && !find() &&
          !IsWindow(guardA) && !panel.GuardForTest(),
          "hiding the source removes the Lens panel and its input guard on the next poll");

    // Closing via the source is a normal dismissal. Reopening must already
    // show A when OpenForTest returns, before a fresh request gets any data.
    ShowWindow(source.hwnd, SW_SHOWNOACTIVATE);
    const auto cancelled = open();
    checkA();
    Check(panel.Poll(Material::None) && find() == cancelled, "an empty request keeps the preview");
    blocked(cancelled);
    checkA();
    panel.Close();
    Check(!find() && !panel.ForegroundForTest(), "cancel drops only the active presentation");
    const auto warm = open();
    checkA();

    // B has identical window geometry but two swapped icons and one removed
    // slot. The old slot must lose both its glyph and its translucent tile.
    auto changed = frame;
    changed.cells.pop_back();
    for (auto& pixel : changed.icons.pixels) {
        if (pixel == Colors[0]) pixel = Colors[1];
        else if (pixel == Colors[1]) pixel = Colors[0];
        else if (pixel == Colors[Count-1]) pixel = 0;
    }
    const auto checkB = [&] {
        Check(icon(0) == Colors[1] && icon(1) == Colors[0] && !icon(Count-1),
            "the refreshed foreground replaces both reordered and removed slots");
    };
    panel.SupplyForTest(changed);
    Check(panel.Poll(Material::None) && find() == warm, "replace the cache on the same cover");
    checkB();
    blocked(warm);
    Sleep(60);
    Check(panel.Poll(Material::None) && !panel.Opening() && find() == warm &&
          (GetWindowLongPtrW(warm, GWL_EXSTYLE) & WS_EX_TRANSPARENT) &&
          SendMessageW(warm, WM_NCHITTEST, 0, MAKELPARAM(actual.left+pad+24,actual.top+pad+24)) == HTTRANSPARENT,
          "only the committed replacement grid passes clicks to the source");
    checkB();
    const auto guardB = checkGuard(warm, true);
    panel.Close();
    Check(!IsWindow(guardB) && !panel.GuardForTest(), "normal close leaves no guard behind");
    open();
    checkB();
    panel.Invalidate();
    Check(!find() && !panel.Opening() && !panel.ForegroundForTest(),
          "explicit invalidation retires the warm preview");
    open();
    Check(!icon(0) && !icon(1) && !icon(Count-1), "invalidation also clears the saved grid");

    // Changing physical dimensions makes a preview stale even at the same DPI.
    panel.SupplyForTest(frame);
    Check(panel.Poll(Material::None) && !panel.Opening(), "seed the cache after invalidation");
    panel.Close();
    const auto resized = open();
    checkA();
    Check(SetWindowPos(source.hwnd, nullptr, 0, 0, width+40, height,
          SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE) && panel.Poll(Material::None) && find() == resized,
          "realign the original preview with a wider synthetic tray");
    blocked(resized);
    const auto* resizedImage = panel.ForegroundForTest();
    Check(resizedImage && resizedImage->width == width+40+2*pad && !icon(0) && !icon(1),
          "a wrong-size cached grid is never stretched over new hit targets");
    panel.Close();
}

void Scenario(WidgetCanvas& canvas, unsigned dpi, std::uint32_t gray) {
    const auto slots = Slots(dpi);
    const auto w = static_cast<unsigned>(Px(208,dpi)), h = static_cast<unsigned>(Px(128,dpi));
    WidgetBitmap source{w, h, std::vector<std::uint32_t>(w * h, gray)};
    cc::TrayFrame frame;
    Check(!cc::ExtractTrayFrame({}, dpi, slots, frame), "reject empty bitmap");
    Check(!cc::ExtractTrayFrame(source, dpi, {}, frame), "reject a blank inferred grid");
    Check(!cc::ExtractTrayFrame(source, dpi, slots, frame), "reject a blank pane with stale slots");
    for (int i = 0; i < Count; ++i) {
        const auto& slot = slots[i];
        const int inset = Px(12,dpi);
        for (int y = slot.top + inset; y < slot.bottom - inset; ++y) {
            const auto row = source.pixels.begin() + y * w;
            std::fill(row + slot.left + inset, row + slot.right - inset, Colors[i]);
        }
    }
    Check(cc::ExtractTrayFrame(source, dpi, {}, frame), "infer the native grid from its dimensions");
    cc::TrayFrame explicitLayout;
    Check(cc::ExtractTrayFrame(source, dpi, slots, explicitLayout) &&
        explicitLayout.cells.size() == slots.size() && explicitLayout.icons.pixels == frame.icons.pixels,
        "explicit slots and inferred grid preserve identical pixels");
    Check(frame.dpi == dpi && frame.cells.size() == slots.size(), "retain DPI and partial row");
    Check(frame.icons.width == w && frame.icons.height == h, "preserve native coordinates");
    CheckPixels(frame.icons);
    WidgetBitmap idle, hover, cleared;
    constexpr int target = Count-1;
    Check(cc::PaintTrayFrame(canvas, frame, -1, idle) &&
        cc::PaintTrayFrame(canvas, frame, target, hover), "paint normal and hovered foregrounds");
    const int pad = Px(12,dpi);
    Check(idle.width == w + 2 * pad && idle.height == h + 2 * pad &&
        hover.width == idle.width && hover.height == idle.height, "12 DIP padding on all sides");
    CheckPixels(idle);
    CheckPixels(hover);
    Check(!Pixel(idle,0,0) && !Pixel(idle,pad/2,pad+Px(24,dpi)), "transparent outer margin");
    for (int i = 0; i < Count; ++i) {
        const auto& slot = slots[i];
        const int x = (slot.left + slot.right) / 2, y = (slot.top + slot.bottom) / 2;
        Check(PtInRect(&frame.cells[i], {x,y}) != FALSE, "slot order and hit position");
        Check(Pixel(frame.icons,x,y) == Colors[i], "preserve icon center and channel order");
        Check(!Pixel(frame.icons,x+Px(13,dpi),y), "remove gray near each icon");
        Check(Pixel(idle,pad+x,pad+y) == Colors[i] && Pixel(hover,pad+x,pad+y) == Colors[i],
            "hover stays behind the icon and preserves its position");
        const int side = pad+x+Px(12,dpi);
        const auto a = Pixel(idle,side,pad+y), b = Pixel(hover,side,pad+y);
        Check((a >> 24) < 128 && (b >> 24) < 255, "glass remains visible through the tile");
        Check((a != b) == (i == target), "only the selected slot highlights");
    }
    Check(!Pixel(hover,pad+Px(44,dpi),pad+Px(24,dpi)), "clear gap between adjacent slots");
    Check(!Pixel(hover,pad+Px(144,dpi),pad+Px(104,dpi)), "no ghost tile in the incomplete row");
    Check(cc::PaintTrayFrame(canvas, frame, -1, cleared) && cleared.pixels == idle.pixels,
        "moving off a slot clears the highlight on a reused canvas");
    if (dpi == 96 && gray == 0xffe6e6e6u) PreviewHandoff(frame);
    auto stale = slots;
    stale.back() = stale.front();
    Check(!cc::ExtractTrayFrame(source, dpi, stale, frame), "reject overlapping button locations");
    source.pixels.pop_back();
    Check(!cc::ExtractTrayFrame(source, dpi, slots, frame), "reject truncated backing storage");
}

// Symbols deliberately use both solid fills and holes to exercise extraction
// of curved edges, fine strokes and negative space in the exported sample.
void Symbol(WidgetCanvas& c, int index) {
    const auto color = Colors[index] & 0xffffff;
    constexpr unsigned white = 0xffffff, ink = 0x232738;
    if (index == 5) {
        c.Ellipse({0,6,10,10},color); c.Ellipse({6,0,10,10},0x9be875);
        c.Line(4,12,12,4,white,1,1.5f);
        return;
    }
    if (index == 6) {
        c.Ellipse({0,6,8,8},color); c.Ellipse({4,2,10,11},0x76c7ff);
        c.Rounded({3,7,13,7},3.5f,color);
        return;
    }
    if (index % 3 == 0) c.Ellipse({0,0,16,16},color);
    else c.Rounded({0,0,16,16},4,color);
    switch (index) {
    case 0: c.Polygon({8,1,10,6,15,8,10,10,8,15,6,10,1,8,6,6},white); break;
    case 1: c.Polygon({9,1,3,9,7,9,6,15,13,6,9,6},ink); break;
    case 2:
        for (int i = -2; i <= 2; ++i) {
            const auto h = 6.f - 2.f * std::abs(i);
            c.Rounded({7.25f+i*2.5f,8-h,1.5f,2*h},.75f,ink);
        }
        break;
    case 3:
        c.Rounded({2,3,12,9},4,white); c.Polygon({4,10,4,14,9,10},white);
        c.Ellipse({5,6,2,2},color); c.Ellipse({9,6,2,2},color); break;
    case 4: c.AnnularSector(8,8,3,5.5f,0,360,white); c.Ellipse({11,1,3,3},white); break;
    case 7: c.Polygon({5,3,13,8,5,13},white); break;
    case 8: c.Ellipse({2,4,7,7},white); c.Ellipse({7,4,7,7},white);
        c.Polygon({3,10,8,14,13,10},white); break;
    case 9: c.Polygon({1,9,15,2,11,14,8,10,5,12,5,10,12,5,4,9},ink); break;
    case 10: c.AnnularSector(8,7,2,3.5f,270,180,white); c.Rounded({3,7,10,6},1.5f,white); break;
    case 11: c.Ellipse({2,9,5,5},white); c.Ellipse({9,7,5,5},white);
        c.Polygon({5,12,5,4,14,2,14,10,12,10,12,5,7,6,7,12},white); break;
    case 12: c.Rounded({2,4,12,8},1.5f,white); c.Line(2,5,8,9,color); c.Line(8,9,14,5,color); break;
    }
}

void Preview(WidgetCanvas& canvas, const wchar_t* path) {
    constexpr unsigned dpi = 288, scale = dpi / 96;
    Check(canvas.Begin(208,128,dpi), "begin synthetic icon grid");
    canvas.Rounded({0,0,208,128},0,0x252525);
    for (int i = 0; i < Count; ++i) {
        canvas.Offset(16.f + 40.f * (i % 5),16.f + 40.f * (i / 5));
        Symbol(canvas,i);
    }
    WidgetBitmap source, foreground;
    cc::TrayFrame frame;
    Check(canvas.Finish(source) && cc::ExtractTrayFrame(source,dpi,Slots(dpi),frame) &&
        frame.cells.size() == Count && cc::PaintTrayFrame(canvas,frame,7,foreground),
        "extract and paint the preview foreground");

    auto paper = std::make_shared<WidgetBitmap>();
    paper->width = 320 * scale;
    paper->height = 216 * scale;
    paper->pixels.reserve(paper->width * paper->height);
    for (unsigned y = 0; y < paper->height; ++y) {
        for (unsigned x = 0; x < paper->width; ++x) {
            const double u = double(x) / paper->width, v = double(y) / paper->height;
            const double wave = v - .55 + .34 * std::sin(4*u - 1.5);
            const auto glow = [](double t) { return std::exp(-t*t); };
            const double blue = glow(4*wave) * (1-u), rose = glow(5*wave-1) * u;
            const double violet = glow(4*wave+1.6);
            const auto r = static_cast<unsigned>(15 + 30*blue + 192*rose + 90*violet);
            const auto g = static_cast<unsigned>(28 + 143*blue + 66*rose + 29*violet);
            const auto b = static_cast<unsigned>(65 + 128*blue + 62*rose + 95*violet);
            paper->pixels.push_back(0xff000000u | (r << 16) | (g << 8) | b);
        }
    }
    const auto backdrop = PrepareAcrylicPreview(*paper);
    Check(backdrop != nullptr, "prepare the generated wallpaper");
    constexpr WidgetRect panel{44,32,232,152};
    auto glass = std::make_shared<WidgetBitmap>(RenderAcrylicPreview(*backdrop,
        glass_scope::Dock,{44*scale,32*scale,276*scale,184*scale},22*scale));
    Check(canvas.Begin(320,216,dpi) && canvas.ImageFrame(paper,{0,0,320,216}), "paint wallpaper");
    for (float spread = 1; spread <= 16; spread += 1)
        canvas.Rounded({44-spread,38-spread,232+2*spread,152+2*spread},22+spread,0x060b21,.028f);
    canvas.Rounded({43.5f,31.5f,233,153},22.5f,0xffffff,.38f);
    canvas.Rounded(panel,22,0x1e1e22);
    WidgetBitmap output;
    Check(canvas.ImageFrame(glass,panel) &&
        canvas.ImageFrame(std::make_shared<WidgetBitmap>(std::move(foreground)),panel) &&
        canvas.Finish(output), "composite the acrylic preview");
    Gdiplus::GdiplusStartupInput startup;
    ULONG_PTR token{};
    Check(Gdiplus::GdiplusStartup(&token,&startup,nullptr) == Gdiplus::Ok, "start PNG encoder");
    Gdiplus::Status status;
    {
        const CLSID png{0x557cf406,0x1a04,0x11d3,{0x9a,0x73,0x00,0x00,0xf8,0x1e,0xf3,0x2e}};
        Gdiplus::Bitmap image(static_cast<int>(output.width),static_cast<int>(output.height),
            static_cast<int>(output.width*4),PixelFormat32bppPARGB,reinterpret_cast<BYTE*>(output.pixels.data()));
        status = image.Save(path,&png);
    }
    Gdiplus::GdiplusShutdown(token);
    Check(status == Gdiplus::Ok, "save requested preview PNG");
}
} // namespace

int wmain(int argc, wchar_t** argv) {
    if (argc > 2) return 2;
    const auto name = L"LensTrayPanel-" + std::to_wstring(GetCurrentProcessId());
    const auto desktop = CreateDesktopW(name.c_str(), nullptr, nullptr, 0, GENERIC_ALL, nullptr);
    if (!desktop) { std::cerr << "Could not create private desktop\n"; return 1; }
    std::string failure;
    std::thread worker([&] {
        try {
            BOOL input = TRUE;
            DWORD bytes = 0;
            Check(SetThreadDesktop(desktop) && GetUserObjectInformationW(desktop, UOI_IO, &input,
                sizeof(input), &bytes) && !input, "bind a private non-input desktop");
            FirstClickScenarios();
            GlassOpeningScenarios();
            Check(SUCCEEDED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)), "initialize UI COM");
            struct Apartment { ~Apartment() { CoUninitialize(); } } apartment;
            WidgetCanvas canvas;
            for (unsigned dpi : {96u,120u,144u,192u}) {
                GlassUnderlayPixels(canvas, dpi);
                for (auto gray : {0xffe6e6e6u,0xff252525u}) Scenario(canvas, dpi, gray);
            }
            if (argc == 2) Preview(canvas, argv[1]);
        } catch (const std::exception& error) { failure = error.what(); }
    });
    worker.join();
    CloseDesktop(desktop);
    if (!failure.empty()) { std::cerr << "FAIL " << failure << '\n'; return 1; }
    std::cout << "Tray panel passed at 96, 120, 144 and 192 DPI on light and dark backgrounds.\n";
    return 0;
}
