#pragma once
#include <windows.h>
#include <cstddef>
#include <cstdint>
#include <limits>

// The Rust session owns policy and sequencing. Only individual operations on
// native components cross this boundary. All calls are synchronous, on the UI
// thread. Exceptions must be caught by the callback before returning to Rust.
struct LensDesktop;
struct LensDesktopConfig {
    bool verification, hidden, radial, notes, minimize;
    bool builtInMusic, musicWidget, library, musicPreferences;
};
struct LensDesktopView { bool exiting, visible, ready, foreground, idle; };
struct LensStartup { bool hidden, radial, notes, minimize; };
struct LensOwnedDesktop {
    LensDesktop* session;
    void* owner;
    void (*destroy)(void*, int) noexcept;
};
enum class LensService : std::uint8_t {
    Clock, Calendar, Performance, Mifi, SystemGlass, HomeBackdrop, Link,
    IslandLyrics, Spectrum, Pomodoro, Countdown, Moments, Almanac, TodayTodo,
    Weather, Organizer, Icons, Taskbar, Minimize, Radial, Dock, BongoCat,
    Island, MusicDesktop, Notes, Settings, Material, MusicBackground,
    MusicLibrary, MusicFonts, SaveQueue, Music, MusicOnline, MusicAccounts,
    Flush, Join, Reminders, ControlCenter, DockMiddle, Notifications, Glass,
    MusicPreferences,
};
enum class LensOperation : std::uint8_t { Restore, Active, Stop, Publish };
enum class LensCommand : std::uint8_t {
    Attach, Watch, Observe, Backdrop, ResumeLink, MusicTimer, StartReminders,
    CreateTray, LogPath, Detach, DestroyTray, Unwatch, StopTimer,
    RefreshDock, Scale, RunManager, ClosePlayer, HidePlayer, Tools, PreviewOff,
    CancelRadial, CancelEditor, CancelPermission, StopReminders, HasWindow,
    RequestClose, Present, PageReady, PostNavigation, Wake, GlassChanged,
    PublishGlass, PasteCount, DrainLink, SetIdle, DropSources, FeedLyrics,
    Covered, DrainMaterial, FeedWidgets, PlayerCommand, PlayerDrain, Trace,
};
struct LensDesktopHost {
    void* context;
    int (*service)(void*, LensService, LensOperation) noexcept;
    int (*command)(void*, LensCommand, std::uintptr_t, std::size_t) noexcept;
    void (*slow)(void*, const MSG*, double, double) noexcept;
};
static_assert(sizeof(LensDesktopConfig) == 9 && sizeof(LensDesktopView) == 5);
static_assert(sizeof(LensStartup) == 4 && sizeof(LensDesktopHost) == 4 * sizeof(void*));

// A thrown service call is different from a negative answer to an Active
// query. A failed Stop remains eligible for retry when the owner is destroyed.
template<class T>
LensDesktopHost BindLensDesktop(T* context) {
    return {
        context,
        [](void* p, LensService service, LensOperation op) noexcept -> int {
            try { return static_cast<T*>(p)->Service(service, op); }
            catch (...) { return -1; }
        },
        [](void* p, LensCommand action, std::uintptr_t arg, std::size_t len) noexcept -> int {
            try { return static_cast<T*>(p)->Command(action, arg, len); }
            catch (...) { return (std::numeric_limits<int>::min)(); }
        },
        [](void* p, const MSG* message, double start, double duration) noexcept {
            static_cast<T*>(p)->Slow(*message, start, duration);
        }
    };
}

extern "C" {
LensOwnedDesktop lens_native_create_desktop(HINSTANCE, LensStartup) noexcept;
LensDesktop* lens_desktop_new(LensDesktopHost, LensDesktopConfig);
void lens_desktop_free(LensDesktop*);
int lens_desktop_run(const LensDesktop*);
bool lens_desktop_shutdown(const LensDesktop*);
LensDesktopView lens_desktop_view(const LensDesktop*);
void lens_desktop_open(const LensDesktop*, std::uint32_t page, const char* section, std::size_t);
void lens_desktop_ready(const LensDesktop*);
void lens_desktop_visibility(const LensDesktop*, bool visible);
void lens_desktop_close(const LensDesktop*);
void lens_desktop_exit(const LensDesktop*);
void lens_desktop_tray(const LensDesktop*, std::uint32_t action);
void lens_desktop_game(const LensDesktop*, bool idle, bool covered);
void lens_desktop_drain(const LensDesktop*);
bool lens_desktop_post(const LensDesktop*, const wchar_t*, std::size_t);
}
