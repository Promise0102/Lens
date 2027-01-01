#include "apps/shell/render_audio.h"

#include <mmdeviceapi.h>
#include <audiopolicy.h>
#include <endpointvolume.h>
#include <dwmapi.h>
#include <wrl/client.h>
#include <algorithm>
#include <chrono>
#include <condition_variable>
#include <map>
#include <mutex>
#include <thread>
#include <utility>

namespace lume::shell {
namespace {
using Microsoft::WRL::ComPtr;

// Only render-session metadata and the system peak meter are inspected.
// Never start an audio stream, store levels, or change the endpoint volume.
constexpr ULONGLONG QuietGrace = 900;
constexpr ULONGLONG StaleAfter = 3000;

struct WindowChoice {
    HWND window = nullptr;
    long long area = 0;
    bool foreground = false;
};
using Windows = std::map<DWORD, WindowChoice>;
BOOL CALLBACK InspectWindow(HWND hwnd, LPARAM data) noexcept {
    auto& candidates = *reinterpret_cast<Windows*>(data);
    DWORD pid = 0;
    GetWindowThreadProcessId(hwnd, &pid);
    const auto found = candidates.find(pid);
    if (found == candidates.end() || found->second.foreground ||
        !IsWindowVisible(hwnd) || IsIconic(hwnd) ||
        (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOOLWINDOW)) return TRUE;
    RECT rect{};
    DWORD cloaked = 0;
    if (!GetWindowRect(hwnd, &rect) || IsRectEmpty(&rect) ||
        (SUCCEEDED(DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &cloaked, sizeof(cloaked))) && cloaked))
        return TRUE;
    const bool foreground = hwnd == GetForegroundWindow();
    const auto area = (static_cast<long long>(rect.right) - rect.left) *
                      (static_cast<long long>(rect.bottom) - rect.top);
    if (foreground || area > found->second.area) found->second = {hwnd, area, foreground};
    return TRUE;
}

void AppendDisplay(std::vector<RECT>& displays, const RECT& screen) {
    if (std::none_of(displays.begin(), displays.end(), [&](const RECT& existing) {
            return EqualRect(&existing, &screen) != FALSE;
        })) displays.push_back(screen);
}
std::vector<RECT> Locate(Windows& active) {
    std::vector<RECT> result;
    if (active.empty()) return result;
    EnumWindows(InspectWindow, reinterpret_cast<LPARAM>(&active));
    for (const auto& entry : active) {
        MONITORINFO info{};
        info.cbSize = sizeof(info);
        const auto hwnd = entry.second.window;
        DWORD current = 0;
        if (hwnd && GetWindowThreadProcessId(hwnd, &current) && current == entry.first) {
            if (const auto monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL))
                GetMonitorInfoW(monitor, &info);
        }
        // No reliable HWND (for example a browser audio process). Pass one
        // unmapped marker to the policy instead of guessing another PID.
        AppendDisplay(result, info.rcMonitor);
    }
    return result;
}

constexpr bool Eligible(DWORD pid, DWORD self, HRESULT systemSound) {
    return pid != 0 && pid != self && systemSound == S_FALSE;
}
constexpr bool Audible(float volume, BOOL muted) {
    return !muted && volume > 0.f && volume <= 1.f;
}
constexpr bool Signal(float peak) {
    return peak > 0.00005f && peak <= 1.f;
}
static_assert(!Eligible(0, 2, S_FALSE) && !Eligible(2, 2, S_FALSE) &&
              !Eligible(3, 2, S_OK) && !Eligible(3, 2, E_FAIL) && Eligible(3, 2, S_FALSE));
static_assert(!Audible(0.f, FALSE) && !Audible(.5f, TRUE) && Audible(.5f, FALSE) &&
              !Signal(0.f) && !Signal(1.1f) && Signal(.01f));

struct Session {
    DWORD pid = 0;
    ComPtr<IAudioSessionControl2> control;
    ComPtr<ISimpleAudioVolume> volume;
    ComPtr<IAudioMeterInformation> meter;
};
struct Output {
    ComPtr<IAudioEndpointVolume> volume;
    std::vector<Session> sessions;
};
struct Probe {
    ComPtr<IMMDeviceEnumerator> devices;
    std::vector<Output> outputs;
    std::map<DWORD, ULONGLONG> heard;
    ULONGLONG next = 0;

    void Discover() {
        outputs.clear();
        if (!devices && FAILED(CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr,
                CLSCTX_INPROC_SERVER, IID_PPV_ARGS(devices.GetAddressOf())))) return;
        ComPtr<IMMDeviceCollection> list;
        UINT count = 0;
        if (!devices || FAILED(devices->EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE, &list)) ||
            !list || FAILED(list->GetCount(&count))) {
            devices.Reset();
            return;
        }
        const auto self = GetCurrentProcessId();
        for (UINT i = 0; i < count && i < 32; ++i) {
            Output out;
            ComPtr<IMMDevice> endpoint;
            ComPtr<IAudioSessionManager2> manager;
            ComPtr<IAudioSessionEnumerator> items;
            int total = 0;
            if (FAILED(list->Item(i, &endpoint)) || !endpoint ||
                FAILED(endpoint->Activate(__uuidof(IAudioEndpointVolume), CLSCTX_INPROC_SERVER,
                    nullptr, reinterpret_cast<void**>(out.volume.GetAddressOf()))) || !out.volume ||
                FAILED(endpoint->Activate(__uuidof(IAudioSessionManager2), CLSCTX_INPROC_SERVER,
                    nullptr, reinterpret_cast<void**>(manager.GetAddressOf()))) || !manager ||
                FAILED(manager->GetSessionEnumerator(&items)) || !items ||
                FAILED(items->GetCount(&total))) continue;
            for (int j = 0; j < total && j < 256; ++j) {
                ComPtr<IAudioSessionControl> item;
                Session s;
                if (FAILED(items->GetSession(j, &item)) || !item ||
                    FAILED(item.As(&s.control)) || !s.control ||
                    s.control->GetProcessId(&s.pid) != S_OK ||
                    !Eligible(s.pid, self, s.control->IsSystemSoundsSession()) ||
                    FAILED(item.As(&s.volume)) || !s.volume ||
                    FAILED(item.As(&s.meter)) || !s.meter) continue;
                out.sessions.push_back(std::move(s));
            }
            if (!out.sessions.empty()) outputs.push_back(std::move(out));
        }
    }
    std::vector<RECT> Read() {
        const auto now = GetTickCount64();
        if (now >= next) {
            Discover();
            next = now + 1800;
        }
        // Bridge short gaps in music, but never carry muted, stopped or
        // expired sessions forward across a probe.
        std::map<DWORD,ULONGLONG> recent;
        Windows windows;
        for (auto& out : outputs) {
            BOOL muted = TRUE;
            float level = 0;
            if (FAILED(out.volume->GetMute(&muted)) ||
                FAILED(out.volume->GetMasterVolumeLevelScalar(&level)) || !Audible(level, muted)) continue;
            for (auto& s : out.sessions) {
                AudioSessionState state{};
                float peak = 0;
                if (FAILED(s.control->GetState(&state)) || state != AudioSessionStateActive ||
                    FAILED(s.volume->GetMute(&muted)) || FAILED(s.volume->GetMasterVolume(&level)) ||
                    !Audible(level, muted) || FAILED(s.meter->GetPeakValue(&peak))) continue;
                if (Signal(peak)) recent[s.pid] = now;
                else if (const auto it = heard.find(s.pid);
                         it != heard.end() && now - it->second < QuietGrace)
                    recent.emplace(s.pid, it->second);
            }
        }
        heard.swap(recent);
        for (const auto& item : heard) windows.try_emplace(item.first);
        return Locate(windows);
    }
};
}  // namespace

struct RenderAudio::Impl {
    std::mutex mutex;
    std::condition_variable wake;
    std::thread worker;
    bool enabled = false;
    bool stop = false;
    ULONGLONG epoch = 0;
    ULONGLONG sampled = 0;
    std::vector<RECT> displays;

    ~Impl() {
        {
            std::lock_guard lock(mutex);
            stop = true;
        }
        wake.notify_one();
        if (worker.joinable()) worker.join();
    }

    void Run() {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        const auto com = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
        if (FAILED(com)) return;
        for (;;) {
            std::unique_lock lock(mutex);
            wake.wait(lock, [&]{return enabled || stop;});
            if (stop) break;
            const auto generation = epoch;
            lock.unlock();
            Probe probe;
            for (;;) {
                std::vector<RECT> update;
                try { update = probe.Read(); } catch (...) { update.clear(); }
                lock.lock();
                const auto cancelled = [&]{return stop || epoch != generation;};
                if (!cancelled()) {
                    displays = std::move(update);
                    sampled = GetTickCount64();
                    wake.wait_for(lock, std::chrono::milliseconds(probe.outputs.empty() ? 900 : 320), cancelled);
                }
                const bool done = cancelled();
                lock.unlock();
                if (done) break;
            }
            // Drop all COM endpoints on the worker before parking.
        }
        CoUninitialize();
    }
};

RenderAudio::RenderAudio() : impl_(std::make_unique<Impl>()) {}
RenderAudio::~RenderAudio() = default;
void RenderAudio::Enable(bool enabled) {
    auto& p = *impl_;
    std::lock_guard lock(p.mutex);
    if (p.enabled == enabled) return;
    if (enabled && !p.worker.joinable()) {
        try { p.worker = std::thread([&p] { p.Run(); }); }
        catch (...) { return; }
    }
    ++p.epoch;
    p.enabled = enabled;
    p.displays.clear();
    p.wake.notify_one();
}
std::vector<RECT> RenderAudio::Displays() const {
    auto& p = *impl_;
    std::lock_guard lock(p.mutex);
    if (!p.enabled || GetTickCount64() - p.sampled > StaleAfter) return {};
    return p.displays;
}
}  // namespace lume::shell
