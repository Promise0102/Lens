#include "apps/shell/netease_visible_lyrics.h"

#include <windows.h>
#include <dwmapi.h>
#include <objbase.h>
#include <oleauto.h>
#include <uiautomation.h>
#include <wrl/client.h>
#include <algorithm>
#include <chrono>
#include <condition_variable>
#include <cstdint>
#include <cwchar>
#include <mutex>
#include <string_view>
#include <utility>

namespace lume::shell {
namespace {
using Microsoft::WRL::ComPtr;
using Line = std::optional<std::wstring>;
using View = std::wstring_view;
constexpr ULONGLONG LiveInterval = 250;
constexpr ULONGLONG Expiry = 1400;
constexpr ULONGLONG IdleInterval = 2500;
constexpr std::size_t MaxLine = 350;

bool IsPlayerPath(View path) {
    const auto sep = path.find_last_of(L"\\/");
    if (sep == path.npos) return false;
    path.remove_prefix(sep + 1);
    return path.size() == 14 && CompareStringOrdinal(path.data(), static_cast<int>(path.size()),
        L"cloudmusic.exe", 14, TRUE) == CSTR_EQUAL;
}

bool PlayerProcess(DWORD pid) {
    DWORD ours = 0, theirs = 0;
    if (!pid || !ProcessIdToSessionId(GetCurrentProcessId(), &ours) ||
        !ProcessIdToSessionId(pid, &theirs) || ours != theirs) return false;
    const auto handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
    if (!handle) return false;
    wchar_t path[1024]{};
    DWORD n = ARRAYSIZE(path);
    const bool ok = QueryFullProcessImageNameW(handle, 0, path, &n) && n < ARRAYSIZE(path) &&
        IsPlayerPath({path, n});
    CloseHandle(handle);
    return ok;
}

// Match identifiers, not arbitrary words in a song title. For example the
// caption of the main player can itself contain "Lyrics".
std::wstring Identifier(View value) {
    if (value.size() > 256) return {};
    std::wstring out;
    for (auto c : value) {
        if (c == L' ' || c == L'-' || c == L'_' || c == L'.') continue;
        if (c >= L'A' && c <= L'Z') c = static_cast<wchar_t>(c + L'a' - L'A');
        out.push_back(c);
    }
    return out;
}
bool Dedicated(View tag) {
    return tag.find(L"desktoplyric") != tag.npos || tag.find(L"desklyric") != tag.npos ||
        tag.find(L"desktoplrc") != tag.npos || tag.find(L"desklrc") != tag.npos ||
        tag.find(L"taskbarlyric") != tag.npos || tag.find(L"taskbarlrc") != tag.npos ||
        tag.find(L"orpheuslyric") != tag.npos || tag.find(L"cloudmusiclyric") != tag.npos ||
        tag.find(L"桌面歌词") != tag.npos || tag.find(L"任务栏歌词") != tag.npos;
}
bool LyricTag(View tag) {
    return tag.find(L"lyric") != tag.npos || tag.find(L"lrc") != tag.npos ||
        tag.find(L"歌词") != tag.npos;
}
bool CurrentTag(View tag) {
    return tag.find(L"current") != tag.npos || tag.find(L"highlight") != tag.npos ||
        (tag.find(L"active") != tag.npos && tag.find(L"inactive") == tag.npos) ||
        tag.find(L"当前") != tag.npos;
}
bool CurrentAria(View aria) {
    while (!aria.empty()) {
        const auto split = aria.find(L';');
        const auto token = aria.substr(0, split);
        if (token == L"current=true" || token == L"current=step" || token == L"aria-current=true") return true;
        if (split == aria.npos) break;
        aria.remove_prefix(split + 1);
    }
    return false;
}
bool ExplicitRow(View id, View cls, View aria) {
    if (!LyricTag(id) && !LyricTag(cls)) return false;
    for (auto tag : {id, cls}) {
        for (auto denied : {L"next", L"prev", L"inactive", L"notcurrent", L"noncurrent", L"highlightedsearch",
                            L"search", L"history", L"recommend", L"playlist", L"button", L"toolbar", L"toggle",
                            L"设置", L"历史", L"推荐", L"搜索", L"歌单"})
            if (tag.find(denied) != tag.npos) return false;
    }
    return aria.find(L"current=false") == aria.npos &&
        (CurrentAria(aria) || CurrentTag(id) || CurrentTag(cls));
}
bool IsSpace(wchar_t c) { return c == L' ' || c == L'\t' || c == 0xa0 || c == 0x3000; }
Line Sanitize(View text) {
    while (!text.empty() && IsSpace(text.front())) text.remove_prefix(1);
    while (!text.empty() && IsSpace(text.back())) text.remove_suffix(1);
    if (text.empty() || text.size() > MaxLine) return {};
    // A multiline accessible name usually represents a whole document or
    // two unordered rows. Never treat it as the current line.
    bool pureTime = true;
    for (std::size_t i = 0; i < text.size(); ++i) {
        const auto c = text[i];
        if (c < 32 || c == 127 || (c >= 0x2028 && c <= 0x202e) ||
            (c >= 0x2066 && c <= 0x2069) || (c >= 0xdc00 && c <= 0xdfff)) return {};
        if (c >= 0xd800 && c <= 0xdbff) {
            if (++i >= text.size() || text[i] < 0xdc00 || text[i] > 0xdfff) return {};
        }
        if (!(c >= L'0' && c <= L'9') && c != L':' && c != L'/' && !IsSpace(c)) pureTime = false;
    }
    if (pureTime && text.find(L':') != text.npos) return {};
    for (const auto* label : {L"网易云音乐", L"桌面歌词", L"任务栏歌词", L"歌词", L"暂无歌词", L"歌词加载中",
        L"正在加载歌词", L"纯音乐，请欣赏", L"播放", L"暂停", L"下一首", L"上一首", L"设置", L"关闭",
        L"锁定", L"解锁", L"Desktop Lyrics", L"Lyrics", L"Taskbar Lyrics", L"NetEase Cloud Music"})
        if (text == label) return {};
    return std::wstring(text);
}

struct Selection {
    Line line;
    int rank = 0;
    bool ambiguous = false;
    void Consider(bool dedicated, View id, View cls, View aria, View text) {
        const bool marked = LyricTag(id) || LyricTag(cls);
        if (!dedicated && !marked) return;
        const bool current = CurrentTag(id) || CurrentTag(cls) ||
            aria.find(L"current=true") != aria.npos || aria.find(L"current=step") != aria.npos;
        if (id.find(L"next") != id.npos || cls.find(L"next") != cls.npos ||
            id.find(L"prev") != id.npos || cls.find(L"prev") != cls.npos ||
            aria.find(L"current=false") != aria.npos) return;
        auto valid = Sanitize(text);
        if (!valid) return;
        const int score = current ? 3 : marked ? 2 : 1;
        if (score > rank) { rank = score; line = std::move(valid); ambiguous = false; }
        else if (score == rank && line != valid) ambiguous = true;
    }
    Line Value() const { return ambiguous ? Line{} : line; }
};

struct Surface {
    HWND window = nullptr;
    DWORD pid = 0;
    bool dedicated = false;
    bool main = false;
};
bool InView(HWND window, RECT& rect) {
    if (!IsWindowVisible(window) || IsIconic(window) || !GetWindowRect(window, &rect) ||
        rect.right <= rect.left || rect.bottom <= rect.top ||
        !MonitorFromRect(&rect, MONITOR_DEFAULTTONULL)) return false;
    DWORD cloaked = 0;
    return FAILED(DwmGetWindowAttribute(window, DWMWA_CLOAKED, &cloaked, sizeof(cloaked))) || !cloaked;
}
bool Small(HWND window, const RECT& rect) {
    const auto dpi = std::max<UINT>(GetDpiForWindow(window), 96u);
    const auto width = static_cast<long long>(rect.right) - rect.left;
    const auto height = static_cast<long long>(rect.bottom) - rect.top;
    return width >= 64 && height >= 10 && height * 96 <= 230LL * dpi && width >= height;
}
bool SameOwner(const Surface& s) {
    DWORD pid = 0;
    return GetWindowThreadProcessId(s.window, &pid) && pid == s.pid;
}
struct Candidates {
    Surface items[8]{};
    Surface player{};
    unsigned count = 0;
    bool taskbar = false;
    static BOOL CALLBACK Visit(HWND window, LPARAM context) noexcept {
        auto& self = *reinterpret_cast<Candidates*>(context);
        if (self.count >= ARRAYSIZE(self.items)) return FALSE;
        try {
            DWORD pid = 0;
            RECT rect{};
            if (!IsWindowVisible(window) || IsIconic(window) || !GetWindowRect(window, &rect)) return TRUE;
            const bool compact = Small(window, rect);
            if (!compact && (self.taskbar || self.player.window || GetWindow(window, GW_OWNER) ||
                rect.right - rect.left < 460 || rect.bottom - rect.top < 250)) return TRUE;
            if (!GetWindowThreadProcessId(window, &pid) || !PlayerProcess(pid) || !InView(window, rect)) return TRUE;
            if (!compact) {
                self.player = {window, pid, false, true};
                return TRUE;
            }
            wchar_t cls[128]{}, caption[256]{};
            GetClassNameW(window, cls, ARRAYSIZE(cls));
            GetWindowTextW(window, caption, ARRAYSIZE(caption));
            const bool named = Dedicated(Identifier(cls)) || Dedicated(Identifier(caption));
            const auto style = GetWindowLongPtrW(window, GWL_EXSTYLE);
            // Untitled CEF surfaces require explicit lyric identifiers.
            if (!named && !self.taskbar && !(style & (WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW))) return TRUE;
            self.items[self.count++] = {window, pid, named};
        } catch (...) {}
        return TRUE;
    }
    void Discover() {
        EnumWindows(Visit, reinterpret_cast<LPARAM>(this));
        taskbar = true;
        for (auto cls : {L"Shell_TrayWnd", L"Shell_SecondaryTrayWnd"}) {
            HWND bar = nullptr;
            while (count < ARRAYSIZE(items) && (bar = FindWindowExW(nullptr, bar, cls, nullptr)))
                EnumChildWindows(bar, Visit, reinterpret_cast<LPARAM>(this));
        }
    }
};

struct StringValue {
    BSTR value = nullptr;
    ~StringValue() { SysFreeString(value); }
    View Get() const { return value ? View(value, SysStringLen(value)) : View{}; }
};
struct AccessibleSource {
    ComPtr<IUIAutomation> api;
    ComPtr<IUIAutomationCondition> text, lyricText;
    ComPtr<IUIAutomationCacheRequest> cache;
    Surface target{};
    // Provider-side filtering by identifier only. Never query Name or Value
    // across the full player, including library, search and history items.
    bool BuildFilter() {
        ComPtr<IUIAutomationCondition> any;
        const auto flags = static_cast<PropertyConditionFlags>(
            PropertyConditionFlags_MatchSubstring | PropertyConditionFlags_IgnoreCase);
        for (auto property : {UIA_AutomationIdPropertyId, UIA_ClassNamePropertyId}) {
            for (auto token : {L"lyric", L"lrc", L"歌词"}) {
                VARIANT value{};
                value.vt = VT_BSTR;
                value.bstrVal = SysAllocString(token);
                if (!value.bstrVal) return false;
                ComPtr<IUIAutomationCondition> part, combined;
                const auto hr = api->CreatePropertyConditionEx(property, value, flags, &part);
                VariantClear(&value);
                if (FAILED(hr) || !part) return false;
                if (!any) { any = std::move(part); continue; }
                if (FAILED(api->CreateOrCondition(any.Get(), part.Get(), &combined))) return false;
                any = std::move(combined);
            }
        }
        return SUCCEEDED(api->CreateAndCondition(text.Get(), any.Get(), &lyricText));
    }
    bool Ready() {
        if (api) return cache && text;
        if (FAILED(CoCreateInstance(__uuidof(CUIAutomation8), nullptr, CLSCTX_INPROC_SERVER,
            IID_PPV_ARGS(api.GetAddressOf()))) || !api) return false;
        ComPtr<IUIAutomation2> timed;
        if (SUCCEEDED(api.As(&timed)) && timed) {
            timed->put_ConnectionTimeout(200);
            timed->put_TransactionTimeout(240);
        }
        VARIANT type{};
        type.vt = VT_I4;
        type.lVal = UIA_TextControlTypeId;
        if (FAILED(api->CreatePropertyCondition(UIA_ControlTypePropertyId, type, &text)) ||
            FAILED(api->CreateCacheRequest(&cache))) return false;
        for (auto id : {UIA_IsOffscreenPropertyId, UIA_IsPasswordPropertyId,
                        UIA_BoundingRectanglePropertyId, UIA_AutomationIdPropertyId,
                        UIA_ClassNamePropertyId, UIA_AriaPropertiesPropertyId})
            if (FAILED(cache->AddProperty(id))) { cache.Reset(); return false; }
        // An older provider may lack substring matching. A dedicated lyrics
        // panel still works, but never fall back to unfiltered main-page text.
        BuildFilter();
        return true;
    }
    Line Read(const Surface& s) {
        RECT rect{};
        if (!SameOwner(s) || !InView(s.window, rect) || Small(s.window, rect) == s.main || !Ready()) return {};
        auto* condition = s.dedicated ? text.Get() : lyricText.Get();
        if (!condition) return {};
        ComPtr<IUIAutomationElement> panel;
        ComPtr<IUIAutomationElementArray> nodes;
        if (FAILED(api->ElementFromHandle(s.window, &panel)) || !panel ||
            FAILED(panel->FindAllBuildCache(TreeScope_Descendants, condition, cache.Get(), &nodes)) || !nodes)
            return {};
        int count = 0;
        if (FAILED(nodes->get_Length(&count)) || count <= 0 || count > (s.main ? 512 : 32)) return {};
        ComPtr<IUIAutomationElement> selected;
        Selection selection;
        for (int i = 0; i < count; ++i) {
            ComPtr<IUIAutomationElement> entry;
            BOOL hidden = TRUE, password = TRUE;
            RECT box{}, overlap{};
            if (FAILED(nodes->GetElement(i, &entry)) || !entry ||
                FAILED(entry->get_CachedIsOffscreen(&hidden)) || hidden ||
                FAILED(entry->get_CachedIsPassword(&password)) || password ||
                FAILED(entry->get_CachedBoundingRectangle(&box)) || !IntersectRect(&overlap, &rect, &box)) continue;
            StringValue name, identifier, cls, aria;
            entry->get_CachedAutomationId(&identifier.value);
            entry->get_CachedClassName(&cls.value);
            entry->get_CachedAriaProperties(&aria.value);
            const auto id = Identifier(identifier.Get()), type = Identifier(cls.Get());
            if (!s.dedicated) {
                if (!ExplicitRow(id, type, aria.Get())) continue;
                if (selected) return {};
                selected = std::move(entry);
                continue;
            }
            if (SUCCEEDED(entry->get_CurrentName(&name.value)))
                selection.Consider(true, id, type, aria.Get(), name.Get());
        }
        if (selected && SameOwner(s)) {
            StringValue name;
            BOOL hidden = TRUE, password = TRUE;
            if (SUCCEEDED(selected->get_CurrentIsOffscreen(&hidden)) && !hidden &&
                SUCCEEDED(selected->get_CurrentIsPassword(&password)) && !password &&
                SUCCEEDED(selected->get_CurrentName(&name.value))) return Sanitize(name.Get());
        }
        return SameOwner(s) ? selection.Value() : Line{};
    }
    Line Poll() {
        const auto previous = target.window;
        if (target.window) {
            if (auto line = Read(target)) return line;
            target = {};
        }
        Candidates scan;
        scan.Discover();
        for (unsigned i = 0; i < scan.count; ++i) {
            if (previous == scan.items[i].window) continue;
            if (auto line = Read(scan.items[i])) { target = scan.items[i]; return line; }
        }
        if (scan.player.window && previous != scan.player.window) {
            if (auto line = Read(scan.player)) { target = scan.player; return line; }
        }
        return {};
    }
};
} // namespace

struct NeteaseVisibleLyrics::State {
    std::mutex mutex;
    std::condition_variable wake;
    bool stop = false, done = false, requested = false, release = false;
    std::uint64_t generation = 0;
    ULONGLONG due = 0, sampled = 0;
    Line current;
    void Run() noexcept {
        const auto initialized = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
        std::unique_ptr<AccessibleSource> source;
        for (;;) {
            std::unique_lock lock(mutex);
            if (!wake.wait_for(lock, std::chrono::seconds(3), [&] { return stop || requested || release; })) {
                current.reset();
                lock.unlock();
                source.reset();
                lock.lock();
                wake.wait(lock, [&] { return stop || requested || release; });
            }
            if (stop) break;
            if (release) {
                release = false;
                lock.unlock();
                source.reset();
                continue;
            }
            const auto token = generation;
            requested = false;
            lock.unlock();
            Line line;
            const auto start = GetTickCount64();
            try {
                if (SUCCEEDED(initialized)) {
                    if (!source) source = std::make_unique<AccessibleSource>();
                    line = source->Poll();
                }
            } catch (...) { source.reset(); }
            const auto now = GetTickCount64();
            if (!line || now - start >= Expiry) { source.reset(); line.reset(); }
            lock.lock();
            if (token != generation || stop) continue;
            current = std::move(line);
            sampled = now;
            due = now + (current ? (source && source->target.main ? 440 : LiveInterval) : IdleInterval);
        }
        source.reset();
        if (SUCCEEDED(initialized)) CoUninitialize();
        { std::lock_guard lock(mutex); done = true; }
        wake.notify_all();
    }
};
NeteaseVisibleLyrics::NeteaseVisibleLyrics() : state_(std::make_shared<State>()) {}
NeteaseVisibleLyrics::~NeteaseVisibleLyrics() {
    if (!worker_.joinable()) return;
    std::unique_lock lock(state_->mutex);
    state_->stop = true;
    state_->wake.notify_all();
    const bool done = state_->wake.wait_for(lock, std::chrono::milliseconds(180), [&] { return state_->done; });
    lock.unlock();
    if (done) worker_.join(); else worker_.detach();
}
void NeteaseVisibleLyrics::Clear() {
    std::lock_guard lock(state_->mutex);
    if (!state_->due && !state_->current && !state_->requested) return;
    ++state_->generation;
    state_->current.reset();
    state_->requested = false;
    state_->due = 0;
    if (worker_.joinable()) { state_->release = true; state_->wake.notify_one(); }
}
std::optional<std::wstring> NeteaseVisibleLyrics::Snapshot() {
    std::lock_guard lock(state_->mutex);
    const auto now = GetTickCount64();
    if (now >= state_->due) {
        if (!worker_.joinable()) {
            try { worker_ = std::thread([state = state_] { state->Run(); }); }
            catch (...) { state_->due = now + IdleInterval; return {}; }
        }
        state_->requested = true;
        state_->due = ~ULONGLONG{};
        state_->wake.notify_one();
    }
    return now - state_->sampled < Expiry ? state_->current : Line{};
}
} // namespace lume::shell
