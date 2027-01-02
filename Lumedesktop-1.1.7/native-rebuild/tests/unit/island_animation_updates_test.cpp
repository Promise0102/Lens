#include "apps/shell/render_rules.h"
#include "platform/windows/dynamic_island/island_window.h"
#include <objbase.h>
#include <gdiplus.h>
#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <iostream>
#include <stdexcept>
#include <string>
#include <thread>
#include <utility>
#include <vector>

using namespace lume;
using namespace lume::platform::windows;
namespace {
constexpr UINT FrameMessage = WM_APP + 0x6e4;
unsigned checks = 0;
void Check(bool value, const char* reason) {
    ++checks;
    if (!value) throw std::runtime_error(reason);
}
bool Equal(const WidgetBitmap& a, const WidgetBitmap& b) {
    return a.width == b.width && a.height == b.height && a.pixels == b.pixels;
}
int Px(HWND hwnd, float dip) {
    const auto canvasDpi = static_cast<unsigned>(std::lround(static_cast<float>(GetDpiForWindow(hwnd)) * 1.2f));
    return static_cast<int>(std::lround(dip * static_cast<float>(canvasDpi) / 96.f));
}
LPARAM RowPoint(HWND hwnd) { return MAKELPARAM(Px(hwnd, 60), Px(hwnd, 68)); }
// The desktop is never made the input desktop: fixture messages alone own hover.
unsigned Pump(unsigned milliseconds, HWND subject, HWND reference = nullptr) {
    unsigned frames = 0;
    const auto end = GetTickCount64() + milliseconds;
    do {
        MSG message{};
        while (PeekMessageW(&message, nullptr, 0, 0, PM_REMOVE)) {
            if ((message.hwnd == subject || message.hwnd == reference) && message.message == WM_MOUSELEAVE) continue;
            if (message.hwnd == subject && message.message == FrameMessage) ++frames;
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        MsgWaitForMultipleObjects(0, nullptr, FALSE, 1, QS_ALLINPUT);
    } while (GetTickCount64() < end);
    return frames;
}
unsigned FinishNaturally(HWND subject, HWND reference) {
    unsigned frames = 0;
    auto lastFrame = GetTickCount64();
    const auto deadline = lastFrame + 6000;
    while (GetTickCount64() < deadline) {
        const auto count = Pump(10, subject, reference);
        frames += count;
        if (count) lastFrame = GetTickCount64();
        else if (GetTickCount64() - lastFrame >= 200) return frames;
    }
    throw std::runtime_error("animation did not stop posting frames naturally");
}
struct Inputs {
    std::vector<IslandTodo> rows;
    std::string edited;
    unsigned reads = 0;
    dynamic_island::Weather weather;
    IslandPresentation view;
    Inputs() {
        view.media.available = true;
        view.media.playing = false;
        view.media.id = "paused-probe";
        view.media.title = L"Before the animation update";
        view.media.artist = L"Lume";
        view.media.duration = 180;
        view.media.position = 45;
        view.time = L"10:08";
        view.date = L"Native animation state test";
        view.english = true;
        weather.enabled = weather.available = weather.hasRange = true;
        weather.city = L"Lume";
        weather.condition = L"Cloudy";
        weather.code = 3;
        Change(1);
    }
    void Change(unsigned revision) {
        const auto number = std::to_wstring(revision);
        view.media.title = L"Latest paused media " + number;
        weather.temperature = 10 + static_cast<int>(revision);
        weather.high = weather.temperature + 4;
        weather.low = weather.temperature - 3;
        rows = {{"latest-" + std::to_string(revision), L"Latest task " + number, L"10:08", false, false, 0x30d158, L""}};
    }
    void Bind(IslandWindow& window) {
        IslandTodoSource source;
        source.forDay = [this](calendar::Date) { ++reads; return rows; };
        source.hasTodos = [](calendar::Date) { return false; };
        source.writable = [] { return true; };
        source.edit = [this](const std::string& id, calendar::Date) { edited = id; };
        window.SetTodoSource(std::move(source));
    }
    void Apply(IslandWindow& window) const {
        window.Update(view);
        window.SetWeather(weather);
        window.RefreshTodos();
    }
};
void Compare(IslandWindow& subject, IslandWindow& reference, const char* reason) {
    const auto actual = subject.Frame();
    const auto expected = reference.Frame();
    if (!Equal(actual, expected)) {
        const auto common = std::min(actual.pixels.size(), expected.pixels.size());
        std::size_t first = common, different = 0;
        for (std::size_t i = 0; i < common; ++i) if (actual.pixels[i] != expected.pixels[i]) {
            if (first == common) first = i;
            ++different;
        }
        std::cerr << "Frame mismatch: actual=" << actual.width << 'x' << actual.height
                  << " expected=" << expected.width << 'x' << expected.height << " pixels=" << different;
        if (first != common)
            std::cerr << " first=" << first << " xy=" << first % actual.width << ',' << first / actual.width
                      << " BGRA=" << std::hex << actual.pixels[first] << '/' << expected.pixels[first] << std::dec;
        std::cerr << '\n';
    }
    Check(!actual.pixels.empty() && Equal(actual, expected), reason);
}
void ClickLatest(IslandWindow& window, Inputs& inputs) {
    inputs.edited.clear();
    SendMessageW(window.Handle(), WM_LBUTTONDOWN, 0, RowPoint(window.Handle()));
    SendMessageW(window.Handle(), WM_LBUTTONUP, 0, RowPoint(window.Handle()));
    Check(inputs.edited == inputs.rows.front().id, "final hit geometry edits the latest task");
}
void SuppressFallback(HWND hwnd) {
    // A one-second tick must not repair a missed final paint behind the test.
    KillTimer(hwnd, 1);
}
void ReadyForHover(IslandWindow& subject, HWND reference, LONG finalHeight) {
    const auto deadline = GetTickCount64() + 2000;
    RECT client{};
    do {
        Check(GetClientRect(subject.Handle(), &client) != FALSE, "read actual animated window geometry");
        // Hit() intentionally ignores workspace controls until Expansion() >= .9.
        // Use the actual target geometry so narrow displays with two rows obey
        // that contract too; 95% leaves time for the remaining spring tail.
        if (static_cast<double>(client.bottom) >= static_cast<double>(finalHeight) * .95) return;
        Pump(2, subject.Handle(), reference);
    } while (GetTickCount64() < deadline);
    Check(false, "opening reached interactive todo geometry before finishing");
}
void ApplyDuringOpening(IslandWindow& subject, IslandWindow& reference, Inputs& inputs,
                        bool animations, unsigned revision) {
    reference.Expand(true);
    reference.Settle();
    RECT finalClient{};
    Check(GetClientRect(reference.Handle(), &finalClient) != FALSE && finalClient.bottom > 0,
          "read reference target height before sending synthetic hover");
    subject.Expand(true);
    ReadyForHover(subject, reference.Handle(), finalClient.bottom);
    // Hover first: the next compositor frame must use the latest model.
    SendMessageW(subject.Handle(), WM_MOUSEMOVE, 0, RowPoint(subject.Handle()));
    inputs.Change(revision);
    const auto readsBefore = inputs.reads;
    inputs.Apply(subject);
    const bool deferred = inputs.reads == readsBefore;
    const auto remainingFrames = FinishNaturally(subject.Handle(), reference.Handle());
    if (animations) {
        Check(deferred, "media/weather/todo updates avoid synchronous redraw while opening");
        Check(remainingFrames != 0, "latest updates arrived before the last real animation frame");
    }
    inputs.Apply(reference);
    reference.Expand(true);
    reference.Settle();
    SendMessageW(reference.Handle(), WM_MOUSEMOVE, 0, RowPoint(reference.Handle()));
    reference.Settle();
    Compare(subject, reference, "natural final frame matches latest todo/weather state and hover pixels");
    ClickLatest(subject, inputs);
}
void CheckHoverBurst(IslandWindow& subject, HWND reference) {
    // Only target our own HWND on the fixture desktop. The pointer never
    // moves and no Windows input or real desktop contents enter this test.
    const auto hwnd = subject.Handle();
    const auto row = RowPoint(hwnd);
    SendMessageW(hwnd, WM_MOUSEMOVE, 0, row);
    subject.Settle();
    UpdateWindow(hwnd);
    const auto before = subject.Frame();
    const auto blank = MAKELPARAM(Px(hwnd, 4), Px(hwnd, 4));
    for (int i = 0; i < 255; ++i)
        SendMessageW(hwnd, WM_MOUSEMOVE, 0, (i & 1) ? row : blank);
    Check(Equal(before, subject.Frame()), "hover burst does not compose inside WM_MOUSEMOVE");
    MSG paint{};
    Check(PeekMessageW(&paint, hwnd, WM_PAINT, WM_PAINT, PM_REMOVE) != FALSE,
          "latest changed hover target schedules a paint");
    DispatchMessageW(&paint);
    Check(!PeekMessageW(&paint, hwnd, WM_PAINT, WM_PAINT, PM_NOREMOVE),
          "hover burst coalesces to a single paint");
    Pump(350, hwnd, reference);
    SendMessageW(hwnd, WM_MOUSEMOVE, 0, row);
    Pump(350, hwnd, reference);
    Check(Equal(before, subject.Frame()), "hover returns to the requested row without a periodic refresh");
}

void OverlayNoticeDuringPause(bool animations) {
    namespace layer = window_layer;
    using shell::game::Scope;
    IslandMonitor monitor{};
    monitor.bounds = {0,0,1280,800};
    monitor.work = {0,0,1280,760};
    monitor.primary = true;
    layer::Context context{};
    context.display = monitor.bounds;
    context.foregroundBounds = monitor.work;
    context.foreignForeground = context.maximized = true;
    shell::render::Environment environment{};
    environment.battery = Scope::All;
    bool battery = false;
    layer::contextReader = [&] { return context; };
    layer::balancedPolicy = [&](const layer::Context& state) {
        const bool full = !state.fullscreen.empty();
        const shell::game::Choice rule{full ? Scope::All : state.maximized ? Scope::Monitor : Scope::Keep, full, false};
        layer::renderPlan = shell::render::Resolve(state, rule, environment, battery, false, {}, monitor.bounds);
        return layer::renderPlan.hideAll;
    };
    struct ResetPolicy {
        ~ResetPolicy() { window_layer::Stop(); window_layer::contextReader = {}; }
    } reset;
    layer::Start(false);

    bool presented = false;
    IslandWindow island(GetModuleHandleW(nullptr), {}, [] { return true; });
    island.SetMonitor(monitor);
    IslandDisplay display;
    display.topmost = true;
    display.hideFullscreen = display.autoHide = display.compactTimeEnabled = false;
    display.material = IslandMaterial::None;
    widget::Preferences preferences;
    preferences.enabled = true;
    Check(island.Start(preferences, display), "start a synthetic overlay on a maximized monitor");
    const HWND hwnd = island.Handle();
    SuppressFallback(hwnd);
    layer::Refresh();
    FinishNaturally(hwnd, nullptr);
    Check(island.Shown() && IsWindowVisible(hwnd) && !layer::RenderPaused(hwnd),
          "a maximized foreground leaves the opted-in overlay live");
    RECT compact{};
    const auto idle = island.Frame();
    Check(GetClientRect(hwnd, &compact) && compact.bottom > 0 && !idle.pixels.empty(),
          "capture the initial compact foreground from the fixture");

    // The production notice and exit timers must restore both the lease and the
    // submitted frame. There is no forced settling or manually posted timeout.
    const auto message = [&](const char* id) {
        IslandNotification notice{id, L"Fixture", L"Synthetic message", {}, "qq"};
        notice.presented = [&](bool value) { presented = value; };
        Check(island.ShowNotification(notice) && presented, "accept a synthetic message over a maximized app");
        const auto frames = Pump(550, hwnd);
        RECT popup{};
        Check(presented && !layer::RenderPaused(hwnd) && GetClientRect(hwnd, &popup) &&
              popup.bottom > compact.bottom && !Equal(idle, island.Frame()),
              "switching to the temporary notification layer keeps the message live");
        if (animations) Check(frames > 0, "the visible message posts real compositor frames");
    };
    const auto awaitDismissal = [&] {
        const auto deadline = GetTickCount64() + 5000;
        while (presented && GetTickCount64() < deadline) Pump(10, hwnd);
        Check(!presented, "message releases its presentation without user input");
        FinishNaturally(hwnd, nullptr);
        RECT restored{};
        Check(island.Handle() == hwnd && IsWindowVisible(hwnd) && GetClientRect(hwnd, &restored) &&
              EqualRect(&compact, &restored) && Equal(idle, island.Frame()),
              "message pixels and expanded bounds disappear on the original island HWND");
    };
    display.hideFullscreen = true;
    Check(island.SetDisplay(display), "toggle fullscreen hiding on without recreating the island");
    layer::Refresh();
    Pump(60, hwnd);
    Check(layer::RenderPaused(hwnd), "the configured desktop pause is active on a maximized screen");
    display.hideFullscreen = false;
    Check(island.SetDisplay(display), "disable fullscreen hiding on the same HWND");
    layer::Refresh();
    FinishNaturally(hwnd, nullptr);
    Check(!layer::RenderPaused(hwnd) && island.Handle() == hwnd, "the live overlay resumes on the existing window");
    message("qq:maximized");
    awaitDismissal();

    context.maximized = false;
    context.foregroundBounds = {10,40,850,650};
    layer::Refresh();
    message("qq:ordinary");
    awaitDismissal();

    message("qq:paused");
    battery = true;
    layer::Refresh();
    Check(layer::RenderPaused(hwnd) && !layer::Suppressed(hwnd), "battery pause still parks a visible overlay");
    awaitDismissal();
    Check(layer::RenderPaused(hwnd), "clearing the popup does not override the battery rule");
    battery = false;
    context.maximized = false;
    context.fullscreen = {monitor.bounds};
    context.foregroundBounds = monitor.bounds;
    layer::Refresh();
    Pump(50, hwnd);
    Check(!island.ShowNotification({"qq:blocked", L"Fixture", L"Private message", {}, "qq"}),
          "ordinary fullscreen still protects private notifications on the target monitor");
    Check(layer::balancedIdle && !layer::RenderPaused(hwnd) && island.Shown(),
          "the global desktop budget keeps the visible overlay active");
    island.Expand(true);
    const auto overGame = Pump(550, hwnd);
    Check(island.Expanded() && (!animations || overGame != 0),
          "the overlay animates while ordinary fullscreen pauses desktop rendering");
    island.Expand(false);
    context.fullscreen.clear();
    context.foregroundBounds = {50,80,1050,730};
    layer::Refresh();
    display.autoHide = true;
    Check(island.SetDisplay(display), "restore automatic tucking");
    FinishNaturally(hwnd, nullptr);
    message("qq:after-fullscreen");
    const auto deadline = GetTickCount64() + 5000;
    while (presented && GetTickCount64() < deadline) Pump(10, hwnd);
    FinishNaturally(hwnd, nullptr);
    RECT after{};
    Check(!presented && GetClientRect(hwnd, &after) && after.bottom <= compact.bottom &&
          !layer::RenderPaused(hwnd), "auto-hide also retracts the notice after exiting fullscreen");
}

void Scenario(IslandShape shape, bool animations) {
    Inputs inputs;
    IslandWindow subject(GetModuleHandleW(nullptr), {}), reference(GetModuleHandleW(nullptr), {});
    inputs.Bind(subject);
    inputs.Bind(reference);
    IslandDisplay display;
    display.autoHide = false;
    // Expand(false) samples the wall clock even with the tick timer killed.
    // The animated and settled windows may collapse in different seconds.
    display.timeFont = IslandTimeFont::None;
    display.hideFullscreen = false;
    display.topmost = true;
    display.shape = shape;
    display.animationSpeed = IslandAnimationSpeed::Slow;
    display.bounce = IslandBounce::Normal;
    display.expandedWidgets = {dynamic_island::ExpandedWidget::Todos, dynamic_island::ExpandedWidget::CalendarWeather};
    widget::Preferences preferences;
    preferences.enabled = true;
    Check(subject.Start(preferences, display) && reference.Start(preferences, display), "isolated native windows start");
    SuppressFallback(subject.Handle());
    SuppressFallback(reference.Handle());
    inputs.Apply(subject);
    inputs.Apply(reference);
    subject.Settle();
    reference.Settle();

    ApplyDuringOpening(subject, reference, inputs, animations, 2);

    inputs.Change(3);
    inputs.Apply(subject);
    inputs.Apply(reference);
    reference.Settle();
    Compare(subject, reference, "updates after animation immediately paint the latest content");
    ClickLatest(subject, inputs);
    CheckHoverBurst(subject, reference.Handle());

    subject.Expand(false);
    FinishNaturally(subject.Handle(), reference.Handle());
    reference.Expand(false);
    reference.Settle();
    Compare(subject, reference, "natural collapse retains the latest paused-media title");

    subject.Stop();
    reference.Stop();
    Check(!subject.Handle() && subject.Frame().pixels.empty(), "stop releases native window and frame storage");
    Check(subject.Start(preferences, display) && reference.Start(preferences, display), "same objects restart after releasing state");
    SuppressFallback(subject.Handle());
    SuppressFallback(reference.Handle());
    inputs.Apply(subject);
    inputs.Apply(reference);
    subject.Settle();
    reference.Settle();
    ApplyDuringOpening(subject, reference, inputs, animations, 4);
    const auto topmost = [&] {
        return (GetWindowLongPtrW(subject.Handle(), GWL_EXSTYLE) & WS_EX_TOPMOST) != 0;
    };
    Check(topmost(), "hover and reopen preserve the above-applications layer");
    subject.Expand(false);
    subject.Settle();
    display.topmost = false;
    Check(subject.SetDisplay(display) && !topmost(), "desktop-only mode leaves the topmost band");
    display.topmost = true;
    Check(subject.SetDisplay(display) && topmost(), "reenabling above-applications mode restores the band");
    subject.Stop();
    reference.Stop();
}
void Run() {
    Check(SUCCEEDED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED)), "initialize COM on fixture desktop");
    Gdiplus::GdiplusStartupInput startup;
    ULONG_PTR token = 0;
    Check(Gdiplus::GdiplusStartup(&token, &startup, nullptr) == Gdiplus::Ok, "initialize fixture graphics");
    BOOL animations = TRUE;
    Check(SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &animations, 0) != FALSE, "read existing animation preference");
    try {
        Scenario(IslandShape::Capsule, animations != FALSE);
        Scenario(IslandShape::Standard, animations != FALSE);
        OverlayNoticeDuringPause(animations != FALSE);
    } catch (...) {
        Gdiplus::GdiplusShutdown(token);
        CoUninitialize();
        throw;
    }
    BOOL unchanged = TRUE;
    Check(SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &unchanged, 0) != FALSE && unchanged == animations,
          "system animation preference is unchanged");
    Gdiplus::GdiplusShutdown(token);
    CoUninitialize();
    std::cout << "PASS island latest animation state: " << checks << " checks, system animations="
              << (animations != FALSE) << '\n';
}
}
int main() {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    const auto name = L"LumeIslandAnimationUpdates-" + std::to_wstring(GetCurrentProcessId());
    const HDESK desktop = CreateDesktopW(name.c_str(), nullptr, nullptr, 0, GENERIC_ALL, nullptr);
    if (!desktop) { std::cerr << "FAIL: create isolated desktop\n"; return EXIT_FAILURE; }
    std::string failure;
    std::thread runner([&] {
        try {
            Check(SetThreadDesktop(desktop) != FALSE, "bind fixture thread to isolated desktop");
            BOOL input = TRUE;
            DWORD bytes = 0;
            Check(GetUserObjectInformationW(desktop, UOI_IO, &input, sizeof(input), &bytes) && !input,
                  "the fixture runs only on a non-input desktop");
            Run();
        } catch (const std::exception& error) { failure = error.what(); }
    });
    runner.join();
    if (!CloseDesktop(desktop) && failure.empty()) failure = "close fixture desktop";
    if (!failure.empty()) { std::cerr << "FAIL: " << failure << '\n'; return EXIT_FAILURE; }
    return EXIT_SUCCESS;
}
