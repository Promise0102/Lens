#include "apps/shell/system_backdrop.h"
#include <windows.h>
#include <dwmapi.h>
#include <array>
#include <cwchar>
#include <new>
#include <string_view>

namespace lume::shell {
namespace {
constexpr unsigned Start = 1, Explorer = 2, Panels = 4, Settings = 8;
constexpr unsigned FullWindowTargets = Explorer | Settings;
constexpr unsigned ShellFlyouts = Start | Panels;
using Material = DWM_SYSTEMBACKDROP_TYPE;

struct Target {
    HWND window = nullptr;
    DWORD pid = 0, tid = 0;
    unsigned kind = 0;
    HWND child = nullptr;
    DWORD childPid = 0;

    bool Same(const Target& b) const {
        return window && window == b.window && pid == b.pid && tid == b.tid &&
            kind == b.kind && child == b.child && childPid == b.childPid;
    }
};

bool Equal(std::wstring_view a, std::wstring_view b) {
    return !a.empty() && !b.empty() && CompareStringOrdinal(a.data(), static_cast<int>(a.size()),
        b.data(), static_cast<int>(b.size()), TRUE) == CSTR_EQUAL;
}

// Only known OS binaries in their actual Windows locations qualify. Checking
// the name of an arbitrary process or the window class alone isn't enough.
bool SystemImage(DWORD pid, std::wstring_view& path, wchar_t (&buffer)[1024]) {
    HANDLE process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
    if (!process) return false;
    DWORD length = ARRAYSIZE(buffer);
    const bool read = QueryFullProcessImageNameW(process, 0, buffer, &length) != FALSE;
    CloseHandle(process);
    if (!read || !length || length >= ARRAYSIZE(buffer)) return false;
    wchar_t windows[MAX_PATH]{};
    const auto n = GetSystemWindowsDirectoryW(windows, ARRAYSIZE(windows));
    if (!n || n >= ARRAYSIZE(windows) || length <= n || buffer[n] != L'\\' ||
        !Equal({windows,n}, {buffer,n})) return false;
    path = {buffer + n, length - n};
    return true;
}

constexpr auto SettingsPath = L"\\ImmersiveControlPanel\\SystemSettings.exe";
constexpr auto CoreClass = L"Windows.UI.Core.CoreWindow";

Target Identify(HWND hwnd, unsigned mask) {
    Target result{};
    if (!hwnd || !mask || GetAncestor(hwnd, GA_ROOT) != hwnd) return {};
    wchar_t cls[80]{};
    if (!GetClassNameW(hwnd, cls, ARRAYSIZE(cls))) return {};
    const bool cabinet = (mask & Explorer) && (Equal(cls,L"CabinetWClass") || Equal(cls,L"ExploreWClass"));
    const bool core = (mask & Settings) && Equal(cls,CoreClass);
    const bool frame = (mask & Settings) && Equal(cls,L"ApplicationFrameWindow");
    if (!cabinet && !core && !frame) return {};

    result.window = hwnd;
    result.tid = GetWindowThreadProcessId(hwnd,&result.pid);
    if (!result.tid || !result.pid || result.pid == GetCurrentProcessId()) return {};
    wchar_t storage[1024]{};
    std::wstring_view image;
    if (!SystemImage(result.pid,image,storage)) return {};
    if (cabinet && Equal(image,L"\\explorer.exe")) {
        result.kind = Explorer;
    } else if ((mask & Settings) && (frame || core) && Equal(image,SettingsPath)) {
        result.kind = Settings;
    } else if (frame && Equal(image,L"\\System32\\ApplicationFrameHost.exe")) {
        // ApplicationFrameHost is shared by many UWP apps. Only accept a
        // frame with a direct CoreWindow child owned by Windows Settings.
        result.child = FindWindowExW(hwnd,nullptr,CoreClass,nullptr);
        if (!result.child || !GetWindowThreadProcessId(result.child,&result.childPid) ||
            !SystemImage(result.childPid,image,storage) || !Equal(image,SettingsPath)) return {};
        result.kind = Settings;
    } else return {};
    return result;
}

bool SafeSurface(const Target& target) {
    if (target.kind != Explorer && target.kind != Settings) return false;
    const auto style = GetWindowLongPtrW(target.window,GWL_STYLE);
    const auto extended = GetWindowLongPtrW(target.window,GWL_EXSTYLE);
    if (!style || (style & WS_CHILD) || (extended & (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW)))
        return false;
    return !(style & WS_POPUP) || (style & WS_CAPTION) == WS_CAPTION;
}
bool Read(HWND window, Material& material) {
    return SUCCEEDED(DwmGetWindowAttribute(window,DWMWA_SYSTEMBACKDROP_TYPE,&material,sizeof(material))) &&
           material >= DWMSBT_AUTO && material <= DWMSBT_TABBEDWINDOW;
}
bool Write(HWND window, Material material) {
    return SUCCEEDED(DwmSetWindowAttribute(window,DWMWA_SYSTEMBACKDROP_TYPE,&material,sizeof(material)));
}
bool EffectsAllowed() {
    HIGHCONTRASTW contrast{};
    contrast.cbSize = sizeof(contrast);
    return SystemParametersInfoW(SPI_GETHIGHCONTRAST,sizeof(contrast),&contrast,0) &&
        !(contrast.dwFlags & HCF_HIGHCONTRASTON);
}

struct Entry {
    Target target;
    Material original = DWMSBT_AUTO, written = DWMSBT_AUTO;
    bool owned = false, confirmed = false, refused = false;
    void Restore() const {
        // Only undo our last write. Never overwrite a newer selection made
        // by the shell or an independent styling application.
        Material current{};
        if (owned && target.Same(Identify(target.window,target.kind)) &&
            Read(target.window,current) && current == written) {
            Write(target.window,original);
        }
    }
    void Apply(Material material) {
        if (refused) return;
        confirmed = false;
        Material current{};
        if (!SafeSurface(target)) {
            Restore(); owned = false; refused = true; return;
        }
        if (!Read(target.window,current)) { refused = true; return; }
        if (owned && current != written) {
            // The owner changed its own appearance. Leave it untouched until
            // it next opens or this particular option is explicitly reset.
            owned = false; refused = true; return;
        }
        if (current == material) { confirmed = true; return; }
        if (!owned) original = current;
        if (!Write(target.window,material)) { refused = true; return; }
        written = material;
        owned = true;
        if (!Read(target.window,current)) { refused = true; return; }
        if (current != written) { owned = false; refused = true; return; }
        confirmed = true;
    }
};
}  // namespace

struct SystemBackdrop::Impl {
    // No frame buffer, worker, browser, IPC service, or polling timer. Event
    // callbacks run on the thread which registered the out-of-context hooks.
    inline static thread_local Impl* instance = nullptr;
    std::array<Entry,64> entries{};
    HWINEVENTHOOK foreground = nullptr, visibility = nullptr;
    unsigned requested = 0, overflow = 0;
    Material material = DWMSBT_TRANSIENTWINDOW;
    bool busy = false;

    ~Impl() { Stop(); }
    void Stop() {
        if (instance == this) instance = nullptr;
        if (visibility) UnhookWinEvent(visibility);
        if (foreground) UnhookWinEvent(foreground);
        visibility = foreground = nullptr;
        for (auto& e : entries) { e.Restore(); e = {}; }
        requested = overflow = 0;
    }
    void Forget(HWND window, bool destroyed) {
        for (auto& e : entries) if (e.target.window == window) {
            if (!destroyed) e.Restore();
            e = {};
            break;
        }
    }
    void Observe(HWND window) {
        if (!IsWindowVisible(window) || IsIconic(window)) return;
        const auto target = Identify(window,requested);
        if (!target.kind) return;
        DWORD cloaked = 0;
        if (SUCCEEDED(DwmGetWindowAttribute(window,DWMWA_CLOAKED,&cloaked,sizeof(cloaked))) && cloaked) {
            Forget(window,false);
            return;
        }
        Entry* empty = nullptr;
        for (auto& e : entries) {
            if (!e.target.window) { if (!empty) empty = &e; continue; }
            if (e.target.window == window) {
                if (e.target.Same(target)) { e.Apply(material); return; }
                e = {}; empty = &e;
            }
        }
        if (!empty) { overflow |= target.kind; return; }
        empty->target = target;
        empty->Apply(material);
    }
    static BOOL CALLBACK Inspect(HWND hwnd, LPARAM data) {
        reinterpret_cast<Impl*>(data)->Observe(hwnd);
        return TRUE;
    }
    static void CALLBACK OnEvent(HWINEVENTHOOK hook, DWORD event, HWND hwnd,
                                 LONG object, LONG child, DWORD, DWORD) {
        auto* self = instance;
        if (!self || self->busy || !hwnd || (hook != self->foreground && hook != self->visibility)) return;
        if (event != EVENT_SYSTEM_FOREGROUND && (object != OBJID_WINDOW || child != CHILDID_SELF)) return;
        self->busy = true;
        if (event == EVENT_OBJECT_HIDE || event == EVENT_OBJECT_DESTROY)
            self->Forget(hwnd,event == EVENT_OBJECT_DESTROY);
        else {
            // A UWP frame may be created before its Settings view is attached.
            const auto root = GetAncestor(hwnd,GA_ROOT);
            if (root && (root == hwnd || event == EVENT_SYSTEM_FOREGROUND)) self->Observe(root);
            else if (root && (self->requested & Settings)) {
                wchar_t cls[64]{};
                if (GetClassNameW(hwnd,cls,ARRAYSIZE(cls)) && Equal(cls,CoreClass)) self->Observe(root);
            }
        }
        self->busy = false;
    }
    bool Configure(unsigned mask, Material next) {
        if (instance && instance != this) return false;
        if (!instance) {
            const auto flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
            foreground = SetWinEventHook(EVENT_SYSTEM_FOREGROUND,EVENT_SYSTEM_FOREGROUND,nullptr,
                                           OnEvent,0,0,flags);
            visibility = SetWinEventHook(EVENT_OBJECT_DESTROY,EVENT_OBJECT_HIDE,nullptr,
                                           OnEvent,0,0,flags);
            if (!foreground || !visibility) { Stop(); return false; }
            instance = this;
        }
        busy = true;
        for (auto& e : entries) {
            if (!e.target.window) continue;
            if (!(e.target.kind & mask) || !IsWindowVisible(e.target.window) || IsIconic(e.target.window) ||
                !e.target.Same(Identify(e.target.window,mask))) {
                e.Restore(); e = {};
            } else if (material != next) e.refused = false;
        }
        material = next; requested = mask; overflow = 0;
        const bool ok = EnumWindows(Inspect,reinterpret_cast<LPARAM>(this)) != FALSE;
        busy = false;
        return ok;
    }
    unsigned Status(bool accepted) const {
        unsigned result = accepted ? 0u : overflow;
        for (const auto& e : entries)
            if (accepted ? e.confirmed : e.refused) result |= e.target.kind;
        return result & requested;
    }
};

SystemBackdrop::SystemBackdrop() = default;
SystemBackdrop::~SystemBackdrop() = default;
void SystemBackdrop::Configure(unsigned mask, int material) {
    // ShellHost may reserve transparent padding around a flyout. Both
    // narrow full-height strips and normal-sized search windows do this.
    // A whole-HWND backdrop fills that padding regardless of its dimensions.
    // Exclude these targets even if an older settings file enables them.
    const auto unsupported = mask & ShellFlyouts;
    mask &= FullWindowTargets;
    if (!mask) { Shutdown(); unavailable_ = unsupported; return; }
    if (material < DWMSBT_MAINWINDOW || material > DWMSBT_TABBEDWINDOW) material = DWMSBT_TRANSIENTWINDOW;
    if (!impl_) impl_.reset(new(std::nothrow) Impl{});
    if (!impl_ || !EffectsAllowed() || !impl_->Configure(mask,static_cast<Material>(material))) {
        Shutdown();
        unavailable_ = mask | unsupported;
    } else unavailable_ = unsupported;
}
void SystemBackdrop::Shutdown() {
    impl_.reset();
    unavailable_ = 0;
}
unsigned SystemBackdrop::AppliedMask() const { return impl_ ? impl_->Status(true) : 0u; }
unsigned SystemBackdrop::UnavailableMask() const {
    return unavailable_ | (impl_ ? impl_->Status(false) : 0u);
}
}  // namespace lume::shell
