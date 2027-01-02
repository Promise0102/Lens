#include <winsock2.h>
#include <iptypes.h>
#include "apps/shell/dock_session.h"
#include "core/dock/dock_ffi.h"
#include "platform/windows/control_center/control_center_window.h"
#include "platform/windows/control_center/tray_panel.h"
#include "apps/shell/control_center_appearance.h"
#include "platform/windows/diagnostics/runtime_log.h"
#include "platform/windows/dock/dock_sources.h"
#include "platform/windows/taskbar_middle_close.h"
#include "platform/windows/dock/dock_summon_edge.h"
#include "platform/windows/shell_location.h"
#include "platform/windows/dock/dock_window.h"
#include "platform/windows/dock/launchpad_window.h"
#include "platform/windows/local_settings_file_store.h"
#include "platform/windows/organizer/organizer_icon_client.h"
#include "platform/windows/organizer/organizer_icons.h"
#include "platform/windows/organizer/organizer_drop_target.h"
#include "platform/windows/organizer/organizer_text.h"
#include "platform/windows/widget_ui/LumeWidgetMenu.h"
#include "platform/windows/taskbar/taskbar_visibility.h"
#include <shlobj.h>
#include <shobjidl.h>
#include <shellapi.h>
#include <iphlpapi.h>
#include <imm.h>
#include <mmdeviceapi.h>
#include <endpointvolume.h>
#include <objidl.h>
#include <gdiplus.h>
#include <wincodec.h>
#include <wrl/client.h>
#include <algorithm>
#include <array>
#include <atomic>
#include <cctype>
#include <chrono>
#include <cmath>
#include <cwctype>
#include <filesystem>
#include <future>
#include <map>
#include <thread>
#include <utility>
#include <vector>

namespace lume::shell {
using namespace platform::windows;
using dock::ffi::EditSession;
using dock::ffi::SessionEdit;
namespace {
struct TrayAnchor { POINT point; control_center::TrayPlacement placement; };
extern "C" TrayAnchor lens_tray_anchor(RECT,RECT,dock::Edge,int) noexcept;
constexpr UINT IconsUpdated = WM_APP + 0x7b1, RecycleDropped = WM_APP + 0x7b5, SummonedDockDismissed = WM_APP + 0x7b6;
constexpr UINT EdgeSummonRequested = WM_APP + 0x7b7;
constexpr UINT_PTR SettleTimer = 0x7b2, PollTimer = 0x7b3, PrepareTimer = 0x7b4;
constexpr UINT_PTR EdgeSummonTimer = 0x7b8;
constexpr UINT_PTR MotionTimer = 0x7b9;
constexpr int SummonHotkeyId = 0x7b6;
// LumeWidgetMenu command codes for the Dock menus.
enum Command : UINT {
    Close = 1, CloseWindow = 24, NoMaterial = 7, Liquid = 8, Frosted = 9, Settings = 11,
    Pin = 20, Unpin = 21, Reveal = 22, RemoveAdded = 23, AddFiles = 30, AddFolders = 31,
    NewCollectionCommand = 40, RenameCollectionCommand = 40, DeleteCollectionCommand = 41,
    RemoveFromCollectionCommand = 42
};
namespace session {
using dock::ffi::View;
using dock::ffi::Text;
struct Monitor { View<wchar_t> identity; bool primary; };
struct Selection { int display; std::size_t bind,count; };
static_assert(sizeof(Monitor)==3*sizeof(std::size_t)&&sizeof(Selection)==3*sizeof(std::size_t));
std::vector<Monitor> Inventory(const std::vector<DisplayMonitor>& monitors) {
    std::vector<Monitor> rows;
    rows.reserve(monitors.size());
    for(const auto& m:monitors)rows.push_back({{m.identity.data(),m.identity.size()},m.primary});
    return rows;
}
struct Mode {
    dock::Edge edge;
    bool enabled,launcher,animation,summon,edgeTrigger;
};
Mode Describe(const dock::Preferences& p) {
    return {p.edge,p.enabled,p.launchpadEnabled,p.animation,p.summonEnabled,p.summonMode==dock::SummonMode::Edge};
}
enum class Effect:unsigned {
    Dismiss,Swap,Resolve,JoinMotion,Disable,Enable,Launchpad,StopLaunchpad,Visible,BeginMotion,
    Configure,Save,CancelRetry,Retry,EndSummon,ResetTriggers,UpdateTriggers
};
struct Ports { void* host; bool (*run)(void*,Effect) noexcept; };
enum class Outcome:unsigned { Ok,Runtime,Save,Rollback };
struct Triggers { UINT modifiers,key; bool edge,end; };
enum class Summon:unsigned { Ignore,End,Raise,Resume,Cancel,Arm,Show,Dismiss,Post };
struct Shortcut {
    std::size_t active;
    bool stopped,capturing,enabled,summon,shortcut,assigned,registered,shown,idle,cursor;
};
struct Choice {Summon action;std::size_t slot;};
enum class Probe:unsigned {Desktop,Taskbar,Temporary,Buttons,OwnWindow};
struct Input {const void* context;bool (*probe)(const void*,Probe,POINT) noexcept;};
struct Edge {ULONGLONG due,now;dock::Edge side;bool elapsed,pending,enabled,cursor,shown;};
struct Dwell {Summon action;UINT ms;};
struct Hook {Summon action;bool cancel;};
struct Poll {UINT poll,prepare;bool prewarm,refresh;};
struct Watch {bool reset,hook,cancel,release;};
struct InputKey {WORD vk;bool extended,up;};
struct Start {InputKey keys[4];UINT count;};
static_assert(sizeof(InputKey)==4&&sizeof(Start)==20&&VK_LWIN==0x5b&&'X'==0x58);
struct Timing {bool checkScreens;UINT artwork;};
struct Refresh {bool skip,reset,notify,prewarm;};
struct Startup {bool active,running,idle,animation,stopped,helper,task,applying;};
struct Motion {bool enabled,poll;UINT delay;};
enum class MotionCompletion : unsigned { Done, Reconcile, Error };
enum class Restore:unsigned {Wait,Cancel,Retry};
enum class Drop:unsigned {None,Recycle,Group,Pin};
enum class Group:unsigned {Ignore,Rename,Delete,Pin,Unpin,Reveal,Move};
enum class MenuSource:unsigned {Launcher,Popup,Entry};
enum class Icon:unsigned {Ignore,Open,Rename,Delete,Reveal,Command};
enum class IconSource:unsigned {Skip,Manager,Path,Preview};
struct IconCommand {Icon action;UINT command;};
static_assert(sizeof(Watch)==4&&sizeof(Startup)==8&&sizeof(Motion)==8&&sizeof(Refresh)==4);
static_assert(sizeof(IconCommand)==8&&sizeof(Timing)==8&&DockWindow::None==SIZE_MAX);
static_assert(static_cast<unsigned>(DockShellMenuAction::Open)==7&&static_cast<unsigned>(DockShellMenuAction::RenameCollection)==16);
enum class Add:unsigned {Cancel,Create,Choose,Files,Folders};
enum class Edit:unsigned {AddMenu,FlatMenu,Create,Delete,Rename,Arrange,Member,Drop};
enum class Commit:unsigned {Ignore,Limit,Apply};
struct Completion {Commit action;bool refreshFailure,icons,back,rename;};
static_assert(sizeof(Shortcut)==24&&sizeof(Edge)==32&&sizeof(Choice)==16&&sizeof(Completion)==8);
static_assert(sizeof(Dwell)==8&&sizeof(Hook)==8&&sizeof(Poll)==12&&static_cast<int>(dock::Change::Limit)==3);
static_assert(AddFiles==30&&AddFolders==31&&NewCollectionCommand==40);
enum class Action:unsigned { None,Collection,Notification,ControlCenter,Launchpad,Start,Manager,Switch,Window };
enum class Route:unsigned { Background,Start,Shell,Collection,Item };
struct MenuRoute { Route route;bool closeCenter,onBar,canClose; };
static_assert(sizeof(MenuRoute)==8);
enum class MenuEffect:unsigned { Ignore,Settings,Create,Pin,Unpin,ShowManager,HideManager,Close,Refresh };
enum class Game:unsigned { NoChange,Record,Retry,Pause,Resume };
enum class Launcher:unsigned { Ignore,Hide,Show };
enum class Discard:unsigned { None,Start,Manager,Unpin,Close };
enum class Placement:unsigned { Ignore,Pin,Move,Reveal };
enum class Target:unsigned { None,Path,Program,Shortcut,Manager };
struct Activation { Action action; Target target; UINT settle; bool dismissPopup,dismissLauncher,fallback; };
struct PinInfo { Text path,target,program; std::size_t rank; };
struct Position { std::size_t existing,pinned,manager; };
static_assert(sizeof(Mode)==12 && sizeof(Triggers)==12 && sizeof(Activation)==16);
static_assert(sizeof(PinInfo)==7*sizeof(std::size_t) && sizeof(Position)==3*sizeof(std::size_t));
static_assert(sizeof(DockShellMenuOptions)==12 && static_cast<unsigned>(DockShellMenuAction::Reveal)==18);
static_assert(LumeWidgetMenu::AcrylicCommand==1461 && LumeWidgetMenu::AddStartMenu==60);
static_assert(MOD_NOREPEAT==0x4000 && MOD_ALT==1 && MOD_CONTROL==2 && MOD_SHIFT==4 && MOD_WIN==8);
struct Bins;
enum class BinEvent:unsigned {Check,Post,Cancel,Begin,Finish};
enum class BinEffect:unsigned {Notify,Edit,Update,Refresh};
struct BinArtwork {bool full,reload;};
extern "C" {
Bins* lens_dock_bins_new() noexcept;
void lens_dock_bins_drop(Bins*) noexcept;
int lens_dock_bin_read(const Bins*,Text) noexcept;
void lens_dock_bin_store(Bins*,Text,bool) noexcept;
bool lens_dock_bin_event(Bins*,BinEvent,bool,bool) noexcept;
void lens_dock_bin_complete(bool,void*,bool(*)(void*,BinEffect) noexcept) noexcept;
BinArtwork lens_dock_bin_art(std::int64_t,bool,bool) noexcept;
Choice lens_dock_shortcut_summon(const Shortcut*,POINT,const DockDisplays*) noexcept;
Dwell lens_dock_dwell(const Edge*,POINT,const DockArea*,const Input*) noexcept;
Hook lens_dock_hook(const Input*,POINT,bool,bool,bool,bool,bool) noexcept;
Poll lens_dock_poll(bool,bool,bool,bool) noexcept;
Add lens_dock_add_choice(UINT,bool) noexcept;
Completion lens_dock_launch_commit(Edit,dock::Change,bool) noexcept;
Selection lens_dock_displays(View<Monitor>,int,View<wchar_t>,std::size_t*) noexcept;
bool lens_dock_screen_choice(View<Monitor>,View<Monitor>,int) noexcept;
Outcome lens_dock_transition(const Ports*,Mode,Mode,bool,bool) noexcept;
UINT lens_dock_retry(unsigned,bool,bool) noexcept;
Triggers lens_dock_triggers(Mode,bool,bool,bool,UINT) noexcept;
MenuRoute lens_dock_menu_route(int,bool,bool,bool) noexcept;
MenuEffect lens_dock_menu_effect(UINT,int,bool,bool) noexcept;
Game lens_dock_game(bool,bool,bool,bool,bool,bool,unsigned,bool) noexcept;
Launcher lens_dock_launcher(bool,bool,bool) noexcept;
Target lens_dock_close_target(dock::Kind,bool,bool,bool,bool,bool,bool,bool,bool) noexcept;
bool lens_dock_middle_enabled(Text) noexcept;
Discard lens_dock_discard(dock::Kind,bool,bool) noexcept;
Placement lens_dock_placement(dock::Kind,bool) noexcept;
Activation lens_dock_activation(dock::Kind,bool,bool,bool) noexcept;
DockShellMenuOptions lens_dock_menu(dock::Kind,bool,bool,bool,bool,bool,bool,bool) noexcept;
Start lens_dock_start_keys(bool,bool,bool,bool,bool,bool,bool) noexcept;
UINT lens_dock_start_release(UINT,UINT) noexcept;
RECT lens_dock_control_anchor(RECT,RECT,dock::Edge) noexcept;
Watch lens_dock_watch(bool,bool,bool,bool,bool) noexcept;
Timing lens_dock_timing(bool,ULONGLONG,ULONGLONG,ULONGLONG,bool) noexcept;
Refresh lens_dock_refresh(bool,bool,bool,bool,bool,bool,bool) noexcept;
Motion lens_dock_motion_plan(const Startup*) noexcept;
MotionCompletion lens_dock_motion_complete(bool,bool,bool) noexcept;
Restore lens_dock_restore_tick(bool,bool,bool,bool) noexcept;
UINT lens_dock_restore_delay(UINT,bool,bool,bool) noexcept;
UINT lens_dock_event_delay(bool,bool) noexcept;
Drop lens_dock_popup_drop(bool,bool,std::size_t) noexcept;
Group lens_dock_group_command(MenuSource,UINT,bool,bool) noexcept;
IconCommand lens_dock_icon_command(DockShellMenuAction,UINT,bool,bool,bool) noexcept;
std::size_t lens_dock_lookup(View<Text>,Text) noexcept;
IconSource lens_dock_icon_source(dock::Kind,bool) noexcept;
int lens_dock_menu_setting(UINT,bool) noexcept;
UINT lens_dock_middle_apply(const dock::ffi::Files*,bool,bool,bool,bool) noexcept;
Text lens_dock_middle_state(bool,bool,bool,UINT) noexcept;
Position lens_dock_repin(Text,View<PinInfo>,std::size_t,std::size_t,std::size_t) noexcept;
}
} // namespace session
const char* MaterialStatus(WidgetMaterialState state) {
    switch (state) {
    case WidgetMaterialState::Ready: return "native-ready";
    case WidgetMaterialState::Starting: return "native-starting";
    case WidgetMaterialState::TransparentFallback: return "transparent-fallback";
    default: return "inactive";
    }
}
std::shared_ptr<const WidgetBitmap> DockPixels(IWICImagingFactory* factory, IWICBitmapSource* source) {
    using Microsoft::WRL::ComPtr;
    ComPtr<IWICFormatConverter> converted;
    UINT width = 0, height = 0;
    if (FAILED(source->GetSize(&width, &height)) || width != 256 || height != 256 ||
        FAILED(factory->CreateFormatConverter(&converted)) ||
        FAILED(converted->Initialize(source, GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone,
                                     nullptr, 0, WICBitmapPaletteTypeCustom))) return {};
    auto bitmap = std::make_shared<WidgetBitmap>();
    bitmap->width = width;
    bitmap->height = height;
    bitmap->pixels.resize(static_cast<std::size_t>(width) * height);
    if (FAILED(converted->CopyPixels(nullptr, width * 4, width * height * 4,
                                     reinterpret_cast<BYTE*>(bitmap->pixels.data())))) return {};
    if (std::none_of(bitmap->pixels.begin(), bitmap->pixels.end(), [](auto pixel) { return pixel >> 24; })) return {};
    return bitmap;
}
std::shared_ptr<const WidgetBitmap> ReadDockArtwork(const std::filesystem::path& file) {
    using Microsoft::WRL::ComPtr;
    ComPtr<IWICImagingFactory> factory;
    ComPtr<IWICBitmapDecoder> decoder;
    ComPtr<IWICBitmapFrameDecode> frame;
    if (FAILED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&factory))) ||
        FAILED(factory->CreateDecoderFromFilename(file.c_str(), nullptr, GENERIC_READ, WICDecodeMetadataCacheOnLoad, &decoder)) ||
        FAILED(decoder->GetFrame(0, &frame))) return {};
    return DockPixels(factory.Get(), frame.Get());
}
std::shared_ptr<const WidgetBitmap> RecycleStockIcon(bool full) {
    using Microsoft::WRL::ComPtr;
    SHSTOCKICONINFO stock{sizeof(stock)};
    ComPtr<IWICImagingFactory> factory;
    ComPtr<IWICBitmap> source;
    if (FAILED(SHGetStockIconInfo(full ? SIID_RECYCLERFULL : SIID_RECYCLER, SHGSI_ICONLOCATION, &stock)) ||
        FAILED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&factory)))) return {};
    HICON icon = nullptr;
    if (FAILED(SHDefExtractIconW(stock.szPath, stock.iIcon, 0, &icon, nullptr, 256)) || !icon) return {};
    const auto result = factory->CreateBitmapFromHICON(icon, &source);
    DestroyIcon(icon);
    return SUCCEEDED(result) ? DockPixels(factory.Get(), source.Get()) : nullptr;
}
// A shell query can touch several disks. Poll only a pinned bin, off the UI
// thread, and decode a stock icon only when its empty/full state changes.
struct RecycleArtwork {
    std::shared_ptr<const WidgetBitmap> bitmap;
    std::atomic_bool busy{false};
    bool full = false; // Only accessed by the single in-flight worker.
    struct Query {
        std::shared_ptr<RecycleArtwork> cache;
        HWND target;
        std::weak_ptr<std::atomic_bool> notification;
    };
    static void CALLBACK Read(PTP_CALLBACK_INSTANCE, void* context) {
        std::unique_ptr<Query> query(static_cast<Query*>(context));
        auto& cache = *query->cache;
        if (SUCCEEDED(CoInitializeEx(nullptr, COINIT_MULTITHREADED))) {
            SHQUERYRBINFO info{sizeof(info)};
            if (SUCCEEDED(SHQueryRecycleBinW(nullptr, &info))) {
                const auto art=session::lens_dock_bin_art(info.i64NumItems,cache.full,
                    std::atomic_load(&cache.bitmap)!=nullptr);
                if (art.reload) {
                    const auto full=art.full;
                    try {
                        if (auto icon = RecycleStockIcon(full)) {
                            cache.full = full;
                            std::atomic_store(&cache.bitmap, std::move(icon));
                            if (auto pending = query->notification.lock())
                                if (!pending->exchange(true) && !PostMessageW(query->target, IconsUpdated, 0, 0))
                                    pending->store(false);
                        }
                    } catch (...) { /* Keep the last good icon and retry on the next poll. */ }
                }
            }
            CoUninitialize();
        }
        cache.busy = false;
    }
};
// The shared widget menu draws with GDI+; it is started only around a menu.
template<class Show> UINT Menu(Show show) {
    Gdiplus::GdiplusStartupInput input;
    ULONG_PTR token = 0;
    if (Gdiplus::GdiplusStartup(&token, &input, nullptr) != Gdiplus::Ok) return 0;
    const UINT result = show();
    Gdiplus::GdiplusShutdown(token);
    return result;
}
void RevealPath(const std::string& path) {
    PIDLIST_ABSOLUTE item = ILCreateFromPathW(OrganizerWide(path).c_str());
    if (!item) return;
    SHOpenFolderAndSelectItems(item, 0, nullptr, 0);
    ILFree(item);
}
std::vector<std::string> Choose(HWND owner, bool folders) {
    std::vector<std::string> paths;
    IFileOpenDialog* dialog = nullptr;
    if (FAILED(CoCreateInstance(CLSID_FileOpenDialog, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&dialog)))) return paths;
    FILEOPENDIALOGOPTIONS options = 0;
    dialog->GetOptions(&options);
    options |= FOS_FORCEFILESYSTEM | FOS_ALLOWMULTISELECT | FOS_PATHMUSTEXIST | (folders ? FOS_PICKFOLDERS : FOS_FILEMUSTEXIST);
    dialog->SetOptions(options);
    dialog->SetTitle(folders ? L"添加文件夹到启动台" : L"添加文件到启动台");
    IShellItemArray* results = nullptr;
    if (SUCCEEDED(dialog->Show(owner)) && SUCCEEDED(dialog->GetResults(&results))) {
        DWORD count = 0;
        results->GetCount(&count);
        for (DWORD i = 0; i < count; ++i) {
            IShellItem* item = nullptr;
            PWSTR name = nullptr;
            if (SUCCEEDED(results->GetItemAt(i, &item)) && SUCCEEDED(item->GetDisplayName(SIGDN_FILESYSPATH, &name)) && name) {
                if (const auto normalized = organizer::NormalizeLocalPath(OrganizerUtf8(name))) paths.push_back(*normalized);
            }
            CoTaskMemFree(name);
            if (item) item->Release();
        }
        results->Release();
    }
    dialog->Release();
    return paths;
}
bool SameItems(const std::vector<dock::Item>& a, const std::vector<dock::Item>& b) {
    return a.size() == b.size() && std::equal(a.begin(), a.end(), b.begin(), [](const auto& x, const auto& y) {
        return x.kind == y.kind && x.path == y.path && x.name == y.name && x.running == y.running &&
               x.target == y.target && x.runningProgram == y.runningProgram &&
               x.orderIndex == y.orderIndex && x.previewPaths == y.previewPaths && x.window == y.window &&
               x.animationWindows == y.animationWindows && x.collectionPrograms == y.collectionPrograms;
    });
}
bool CurrentDesktopAcceptsInput() {
    const HDESK input = OpenInputDesktop(0, FALSE, DESKTOP_READOBJECTS);
    if (!input) return false;
    const HDESK thread = GetThreadDesktop(GetCurrentThreadId());
    wchar_t inputName[256]{}, threadName[256]{};
    DWORD bytes = 0;
    const bool active = thread && GetUserObjectInformationW(input, UOI_NAME, inputName, sizeof(inputName), &bytes) &&
        GetUserObjectInformationW(thread, UOI_NAME, threadName, sizeof(threadName), &bytes) && _wcsicmp(inputName, threadName) == 0;
    CloseDesktop(input);
    return active;
}
bool ExplorerTaskbarAt(POINT point) {
    const HWND hit = WindowFromPoint(point);
    const HWND tray = hit ? GetAncestor(hit, GA_ROOT) : nullptr;
    if (!tray) return false;
    wchar_t name[32]{};
    if (!GetClassNameW(tray, name, 32) ||
        (wcscmp(name, L"Shell_TrayWnd") && wcscmp(name, L"Shell_SecondaryTrayWnd"))) return false;
    DWORD shellPid = 0, trayPid = 0;
    GetWindowThreadProcessId(GetShellWindow(), &shellPid);
    GetWindowThreadProcessId(tray, &trayPid);
    return shellPid && trayPid == shellPid;
}
}  // namespace

struct DockSession::Impl {
    HINSTANCE instance;
    DockSessionOptions options;
    MinimizeAnimationRuntime animation{[this] {
        auto scope = options.animationScope;
        if (options.verification && !scope.threadId) {
            scope.threadId = GetCurrentThreadId();
            scope.processId = GetCurrentProcessId();
            scope.requireBothArchitectures = false;
        }
        return scope;
    }()};
    Notify notify;
    std::function<void()> openManager, openSettings;
    std::function<bool()> managerVisible;
    MaterialSelectionHandler materialSelection;
    LocalSettingsFileStore local;
    settings::IFileStore& files;
    bool middleClose = false;
    TaskbarMiddleClose taskbarMiddle;
    dock::TextKey pathKey = dock_sources::PathKey, searchKey = dock_sources::SearchKey;
    dock::Preferences prefs;
    std::vector<std::string> targets;
    std::map<std::string, std::vector<std::string>> collectionTargets;
    std::vector<dock::Item> items;
    std::string load = "fresh", error;
    std::string lumePath;
    std::string collectionId;
    std::string popupId;
    bool stopped = false, applying = false, ready = false, gameIdle = false;
    struct PendingMenu {
        UINT_PTR token;
        HWND owner;
        POINT point;
        dock::Item item;
        DockShellMenuOptions options;
    };
    std::optional<PendingMenu> pendingMenu;
    static inline thread_local UINT_PTR nextMenuToken = 0;
    // Restoration can fail before the helper exists. Its retry must outlive
    // teardown of a partially constructed Dock, but never the session.
    static inline thread_local std::map<UINT_PTR, Impl*> restoreTimers;
    UINT_PTR restoreTimer = 0;
    unsigned restoreAttempts = 0, motionAttempts = 0;
    std::future<bool> motionTask;
    bool motionEnabling = false;
    std::vector<std::string> launchpadDesktop;
    HWND helper = nullptr;
    static constexpr UINT_PTR OverflowTimer=0x7c8;
    taskbar_visibility::OverflowGuard overflowGuard;
    control_center::TrayPanel trayPanel;
    void ReleaseOverflow(bool forgetIcons = false) noexcept {
        if(helper)KillTimer(helper,OverflowTimer);
        if(forgetIcons)trayPanel.Invalidate();
        else trayPanel.Close();
        overflowGuard.Release();
    }
    HWINEVENTHOOK hook = nullptr, minimizeHook = nullptr;
    HHOOK summonMouseHook = nullptr;
    bool summonCapturing = false, summoned = false, summonHotkeyRegistered = false;
    DockSummonEdge summonEdge;
    std::optional<std::size_t> pendingEdgeSummon;
    ULONGLONG edgeSummonAt = 0;
    // Cover of the music playing elsewhere, polled at most once a second.
    std::optional<NowPlaying> playing;
    ULONGLONG playingCheckedAt = 0;
    DockSystemTrayStatus trayStatus;
    lume::platform::windows::ControlCenterWindow controlCenter;
    lume::platform::windows::ControlCenterWindow::Material ControlCenterLook() const {
        using M = lume::platform::windows::ControlCenterWindow::Material;
        return prefs.transparent ? M::None : prefs.acrylic ? M::Acrylic : prefs.frosted ? M::Frosted : M::Liquid;
    }
    unsigned iconPixels = 0;
    OrganizerIconCache icons;
    std::shared_ptr<RecycleArtwork> recycleArtwork = std::make_shared<RecycleArtwork>();
    ULONGLONG nextRecycleCheck = 0;
    enum class Artwork { Launchpad, RecycleBin, ControlCenter, SystemTray, Count };
    struct ArtworkSlot { std::shared_ptr<const WidgetBitmap> bitmap; bool attempted = false; };
    std::array<ArtworkSlot, static_cast<std::size_t>(Artwork::Count)> artwork;
    std::filesystem::path artworkDirectory;
    std::shared_ptr<std::atomic_bool> iconNotificationPending=std::make_shared<std::atomic_bool>(false);
    std::vector<std::unique_ptr<DockWindow>> docks;
    std::vector<DisplayMonitor> screens, projected;
    ULONGLONG checkedScreens = 0;
    std::size_t activeSlot = 0, summonedSlot = 0;
    DockWindow& ActiveDock() const { return *docks[activeSlot]; }
    DockWindowPorts Ports(std::size_t slot) {
        return DockWindowPorts{[this](const dock::Item& item) { return Icon(item); },
            [this,slot](std::size_t index) { activeSlot=slot; Activate(ResolveDockItem(index)); },
            [this,slot](std::size_t index, POINT point) { activeSlot=slot; DockMenu(ResolveDockItem(index), point); },
            [this,slot](std::size_t index, std::size_t pinnedSlot, std::size_t lumePosition) {
                activeSlot=slot; Place(ResolveDockItem(index), pinnedSlot, lumePosition);
            },
            [this](const std::vector<std::string>& paths, std::size_t slot) { return DropPaths(paths, slot); },
            [this](const std::string& path, const std::string& key) {
                if (!dock::IsCollectionKey(key)) return false;
                return DropIntoCollection({path}, key.substr(11));
            },
            [this](const std::vector<std::string>& paths, const std::string& key) {
                return dock::IsCollectionKey(key) && DropIntoCollection(paths, key.substr(11));
            },
            [this](const dock::Item& item) { return RecycleBinItem(item.path); },
            [this,slot](const std::vector<std::string>& paths, const dock::Item& bin) {
                return QueueRecycle(slot, paths, bin.path);
            },
            [this](const dock::Item& item) { Discard(item); },
            [this](const dock::Item& item) { return Cover(item); }, {},
            [this](const dock::Item& item) {
                const auto& target = !item.runningProgram.empty() ? item.runningProgram :
                                     !item.target.empty() ? item.target : item.path;
                if (IsLumePath(target) && options.managerWindow) {
                    const HWND window = options.managerWindow();
                    std::vector<dock::ProgramWindow> result;
                    if (window && IsWindowVisible(window))
                        result.push_back({target, "Lens", reinterpret_cast<std::uint64_t>(window), IsIconic(window) != FALSE});
                    return result;
                }
                return dock_sources::ProgramWindowsFor(target);
            },
            [this](std::uint64_t handle) {
                EndSummon();
                dock_sources::FocusWindow(handle);
            },
            [this] { return trayStatus; }, slot == 0,
            // Internal drops use Discard to unpin only. A pin may be the executable itself.
            // Only the external dropOnto callback above may queue files for recycling.
            {},
            [this](const dock::Item& item, std::uint64_t handle) {
                const auto selected=session::lens_dock_close_target(item.kind,item.running,handle!=0,middleClose,ready,
                    stopped,options.verification,!item.runningProgram.empty(),!item.target.empty());
                if(selected==session::Target::None)return;
                const auto& target=selected==session::Target::Program?item.runningProgram:
                    selected==session::Target::Shortcut?item.target:item.path;
                if (target.empty() || IsLumePath(target)) return;
                if (dock_sources::CloseOneWindow(target, handle)) SetTimer(helper, SettleTimer, 250, nullptr);
            }, [this] { return middleClose && ready && !stopped && !options.verification; }};
    }
    std::vector<DisplayMonitor> ReadScreens() const {
        return options.monitors ? options.monitors() : ConnectedDisplayMonitors();
    }
    session::Selection Displays(std::size_t* targetsOut=nullptr) const {
        const auto identity=OrganizerWide(prefs.screenIdentity);
        return session::lens_dock_displays(dock::ffi::Span(session::Inventory(screens)),prefs.screen,
            {identity.data(),identity.size()},targetsOut);
    }
    void BindLegacyScreen() {
        const auto index=Displays().bind;
        if(index<screens.size())prefs.screenIdentity=OrganizerUtf8(screens[index].identity);
    }
    std::vector<DisplayMonitor> Targets() const {
        std::vector<std::size_t> indices(screens.size());
        const auto selection=Displays(indices.data());
        std::vector<DisplayMonitor> result;
        result.reserve(selection.count);
        for(std::size_t i=0;i<selection.count;++i)result.push_back(screens[indices[i]]);
        return result;
    }
    void StopDocks() {
        ReleaseOverflow(true);
        EndSummon();
        for (auto& window : docks) window->Stop();
        projected.clear();
        activeSlot = 0;
    }
    bool DragHover(POINT point) {
        for (std::size_t slot = 0; slot < projected.size(); ++slot) {
            if (!docks[slot]->DragHover(point)) continue;
            if (slot != activeSlot) ActiveDock().DragLeave();
            activeSlot = slot;
            return true;
        }
        ActiveDock().DragLeave();
        return false;
    }
    LaunchpadWindow launchpad;
    LaunchpadWindow collectionPopup;
    static inline Impl* current = nullptr;
    Impl(HINSTANCE i, DockSessionOptions o, Notify n, std::function<void()> manager, std::function<void()> settings,
         std::function<bool()> visible, settings::IFileStore* f)
        : instance(i), options(std::move(o)), notify(std::move(n)), openManager(std::move(manager)),
          openSettings(std::move(settings)), managerVisible(std::move(visible)), files(f ? *f : local),
          launchpad(i, LaunchpadPorts{
              [this] {
                  if (!collectionId.empty()) {
                      if (const auto* collection = dock::FindCollection(prefs, collectionId))
                          return dock::CollectionItems(*collection, pathKey);
                      return std::vector<dock::Entry>{};
                  }
                  launchpadDesktop = dock_sources::DesktopPaths();
                  return dock::LaunchpadItems(launchpadDesktop, prefs.added, prefs.order, pathKey,
                                              searchKey, prefs.collections, prefs.removed);
              },
              [this](const std::vector<dock::Entry>& all, const std::string& query) { return dock::Filter(all, query, searchKey); },
              [this](const std::string& path) { return icons.Find(OrganizerWide(path)); },
              [this](const dock::Entry& entry) { OpenEntry(entry); },
              [this](const dock::Entry& entry, POINT point) { EntryMenu(entry, point); },
              [this](POINT point) { AddMenu(point); },
              [this] { UpdateIcons(); },
              [this] { BackCollection(); },
              [this](const std::string& id, const std::string& title) { RenameCollectionEntry(id, title); },
              [this](const std::vector<std::string>& paths, const std::string& id) { return DropIntoCollection(paths, id); },
              [this](const std::vector<std::string>& paths) { return DropPathsToLaunchpad(paths); },
              [this](const dock::Entry& entry, const std::string& id) { return MoveIntoCollection(entry, id); },
              [this](const dock::Entry& entry) { return RemoveCollectionMember(entry); },
              [this](std::vector<std::string> order) { ArrangeLaunchpad(std::move(order)); },
              [this](POINT screen) { return DragHover(screen); },
              [this](const dock::Entry& entry, POINT screen) {
                  if (!DragHover(screen)) return false;
                  const bool accepted = ActiveDock().DropPathsAt({entry.path}, screen);
                  ActiveDock().DragLeave();
                  return accepted;
              },
              [this] { ActiveDock().DragLeave(); },
              {},
              [this](bool maximized) {
                  auto next = prefs;
                  if (dock::ffi::UpdateSettings(next,51,maximized)) Update(next);
              }}),
          collectionPopup(i, PopupPorts(), LaunchpadWindow::Presentation::CollectionPopup) {
        std::wstring module(32768, L'\0');
        const auto moduleLength = GetModuleFileNameW(nullptr, module.data(), static_cast<DWORD>(module.size()));
        if (moduleLength && moduleLength < module.size()) {
            module.resize(moduleLength);
            artworkDirectory = std::filesystem::path(module).parent_path() / L"ui/assets/dock";
        } else module.clear();
        if (const auto normalized = organizer::NormalizeLocalPath(OrganizerUtf8(module))) lumePath = *normalized;
        docks.push_back(std::make_unique<DockWindow>(instance, Ports(0)));
        screens = ReadScreens();
        Load();
        std::string text;
        if (!options.preferencesPath.empty() && files.ReadBounded(options.preferencesPath + ".middle.json", 128, text))
            middleClose=session::lens_dock_middle_enabled(dock::ffi::Bytes(text));
        BindLegacyScreen();
    }
    LaunchpadPorts PopupPorts() {
        LaunchpadPorts p;
        p.entries = [this] {
            const auto* collection = dock::FindCollection(prefs, popupId);
            return collection ? dock::CollectionItems(*collection, pathKey) : std::vector<dock::Entry>{};
        };
        p.icon = [this](const std::string& path) { return icons.Find(OrganizerWide(path)); };
        p.open = [this](const dock::Entry& entry) {
            if (prefs.animation) {
                const auto key = dock::CollectionKey(popupId);
                const auto group = std::find_if(items.begin(), items.end(), [&](const auto& item) { return item.path == key; });
                if (group != items.end()) ActiveDock().RecordAppClick(group - items.begin(), dock_sources::ShortcutTarget(entry.path));
            }
            OpenOrganizerTarget(OrganizerWide(entry.path));
        };
        p.context = [this](const dock::Entry& entry, POINT point) { PopupEntryMenu(entry, point); };
        p.backgroundContext = [this](POINT point) { PopupMenu(point); };
        p.back = [this] { collectionPopup.Hide(); };
        p.rename = [this](const std::string& id, const std::string& title) { RenameCollectionEntry(id, title); };
        p.dropIntoCollection = [this](const std::vector<std::string>& paths, const std::string& id) { return DropIntoCollection(paths, id); };
        p.dropPaths = [this](const std::vector<std::string>& paths) { return DropIntoCollection(paths, popupId); };
        p.arrange = [this](std::vector<std::string> paths) {
            auto next = prefs;
            if (dock::ArrangeCollection(next, popupId, std::move(paths), pathKey) == dock::Change::Changed) Update(next);
        };
        p.dragOutside = [this](POINT point) { return DragHover(point); };
        p.dropOutside = [this](const dock::Entry& entry, POINT point) { return DropFromPopup(entry, point); };
        p.leaveOutside = [this] { ActiveDock().DragLeave(); };
        return p;
    }
    bool OnDock(const std::string& id) const {
        std::vector<session::Text> groups;groups.reserve(prefs.dockCollections.size());
        for(const auto& key:prefs.dockCollections)groups.push_back(dock::ffi::Bytes(key));
        return session::lens_dock_lookup(dock::ffi::Span(groups),dock::ffi::Bytes(id))!=SIZE_MAX;
    }
    void ShowCollection(const std::string& id) {
        const auto* collection = dock::FindCollection(prefs, id);
        if (!collection) return;
        if (collectionPopup.Visible() && popupId == id) { collectionPopup.Hide(); return; }
        launchpad.Hide();
        popupId = id;
        collectionPopup.SetCollection(id, collection->title);
        RECT anchor = ActiveDock().ScreenBounds();
        for (std::size_t n = 0; n < items.size(); ++n)
            if (items[n].kind == dock::Kind::Collection && items[n].path == dock::CollectionKey(id)) { anchor = ActiveDock().IconBounds(n); break; }
        if (!collectionPopup.Show(anchor, prefs.frosted, prefs.edge, prefs.transparent, prefs.acrylic)) { error = "collection-popup"; Changed(false); }
    }
    void SyncPopup() {
        if (!collectionPopup.Visible()) return;
        const auto* collection = dock::FindCollection(prefs, popupId);
        if (!collection || !OnDock(popupId)) { collectionPopup.Hide(); return; }
        collectionPopup.SetCollection(popupId, collection->title);
        collectionPopup.SetMaterial(prefs.frosted, prefs.transparent, prefs.acrylic);
    }
    void CollectionMenu(const std::string& id, HWND owner, POINT point) {
        const auto* found = dock::FindCollection(prefs, id);
        if (!found) return;
        const auto title = found->title;
        const UINT command = Menu([&] { return LumeWidgetMenu::ShowLaunchpadCollection(owner, point); });
        const auto action=session::lens_dock_group_command(session::MenuSource::Popup,command,ready,stopped);
        if (action==session::Group::Rename) {
            if (!collectionPopup.Visible() || popupId != id) ShowCollection(id);
            collectionPopup.BeginRename(id, title);
        } else if (action==session::Group::Delete) DeleteCollection(id);
    }
    void PopupMenu(POINT point) { const auto id = popupId; CollectionMenu(id, collectionPopup.Handle(), point); }
    bool DropFromPopup(const dock::Entry& entry, POINT point) {
        if (!DragHover(point)) { ActiveDock().DragLeave(); return false; }
        const auto target = ActiveDock().CollectionTarget();
        const auto slot = ActiveDock().DragSlot();
        const auto drop=session::lens_dock_popup_drop(!target.empty()&&RecycleBinItem(target),dock::IsCollectionKey(target),slot);
        if (drop==session::Drop::Recycle) {
            const bool accepted = ActiveDock().DropPathsAt({entry.path}, point);
            ActiveDock().DragLeave();
            return accepted;
        }
        ActiveDock().DragLeave();
        if (drop==session::Drop::Group) return DropIntoCollection({entry.path}, target.substr(11));
        if (drop==session::Drop::None) return false;
        auto next = prefs;
        const auto change=EditSession(next,pathKey,SessionEdit::DropOut,{popupId,entry.path,{lumePath},0,slot});
        if (change != dock::Change::Changed) { error = "limit"; Changed(false); return false; }
        const bool ok = Apply(std::move(next)); Changed(ok); return ok;
    }
    void PopupEntryMenu(const dock::Entry& entry, POINT point) {
        const auto path = entry.path;
        const auto id = popupId;
        const auto command = Menu([&] { return LumeWidgetMenu::ShowDockItem(collectionPopup.Handle(), point, false, false, true,
            false, false, false, false, true, false, false, !IsManagedShellLocationShortcut(path)); });
        const auto action=session::lens_dock_group_command(session::MenuSource::Entry,command,ready,stopped);
        if (action==session::Group::Reveal) { collectionPopup.Hide(); RevealPath(path); return; }
        if (action!=session::Group::Move) return;
        auto next = prefs;
        if (dock::MoveFromDockCollection(next, id, path, 0, pathKey) == dock::Change::Changed) Update(next);
    }
    ~Impl() { Shutdown(); }
    // IFileStore is also the test seam. Rust chooses fallback order, isolation
    // names, backup sequencing and rollback; this adapter opens only that store.
    struct Storage {
        Impl& host;
        std::string encoded,prior;
        dock::Preferences restored;
        static bool Access(void* ctx,unsigned op,dock::ffi::Text suffix,dock::ffi::Text argument) noexcept {
            auto& self=*static_cast<Storage*>(ctx);
            auto& fs=self.host.files;
            try {
                const auto& base=self.host.options.preferencesPath;
                const auto path=base+std::string(suffix.data,suffix.len);
                switch (op) {
                case 0:return fs.Exists(path);
                case 1:return fs.ReadBounded(path,dock::MaxPreferencesBytes,self.prior)&&
                              dock::Decode(self.prior,self.restored,self.host.pathKey);
                case 2:return fs.Rename(path,base+std::string(argument.data,argument.len));
                case 3:return fs.Write(path,self.encoded);
                case 4:return fs.Write(path,self.prior);
                case 5:return fs.Remove(path);
                case 6:return self.host.taskbarMiddle.Start();
                case 7:self.host.taskbarMiddle.Stop(); return true;
                case 8:return fs.Write(path,std::string(argument.data,argument.len));
                default:return false;
                }
            } catch (...) { return false; }
        }
        int Run(bool save) {
            const dock::ffi::Files ops{this,Access};
            return dock::ffi::lens_dock_files(&ops,save);
        }
    };
    std::wstring MiddleState(UINT failure) const {
        const auto text=session::lens_dock_middle_state(middleClose,taskbarMiddle.Running(),options.verification,failure);
        return OrganizerWide(std::string(text.data,text.len));
    }
    void Load() {
        if (options.preferencesPath.empty()) {load="failed";return;}
        Storage storage{*this};
        const int status=storage.Run(false);
        static constexpr const char* labels[]={"fresh","loaded","recovered","failed"};
        load=labels[status];
        if (status==1||status==2) {
            prefs=std::move(storage.restored);
            if(dock::ffi::UpdateSettings(prefs,52,0))Save(prefs);
        }
    }
    bool Save(const dock::Preferences& value) {
        Storage storage{*this};
        return !options.preferencesPath.empty() && dock::Encode(value,storage.encoded) && storage.Run(true)==1;
    }
    static DockAppearance Look(const dock::Preferences& value) {
        DockAppearance look;
        look.frosted = value.frosted;
        look.transparent = value.transparent;
        look.acrylic = value.acrylic;
        look.animation = value.animation;
        look.reflection = value.reflection;
        look.reflectionRatio = value.reflectionRatio;
        look.reflectionTransparency = value.reflectionTransparency;
        look.iconScale = value.iconScale;
        look.position = value.position;
        look.positionMode = value.positionMode;
        look.positionOffset = value.positionOffset;
        look.bottomOffset = value.bottomOffset;
        look.edge = value.edge;
        look.iconSpacing = value.iconSpacing;
        return look;
    }
    bool Running() const { return ready && ActiveDock().Visible(); }
    std::wstring State(bool applied = false, bool saved = false) const {
        std::size_t missingIcons=0;
        for(const auto& item:items){
            const auto src=session::lens_dock_icon_source(item.kind,true);
            if(src!=session::IconSource::Skip&&!icons.Find(OrganizerWide(src==session::IconSource::Manager?lumePath:item.path)))
                ++missingIcons;
        }
        const auto& inventory = screens;
        const int selected=Displays().display;
        std::vector<std::string> names;
        for (const auto& screen : inventory) names.push_back(OrganizerUtf8(screen.friendlyName));
        std::vector<dock::ffi::Text> labels;
        for (const auto& name:names) labels.push_back(dock::ffi::Bytes(name));
        const dock::ffi::Status status{dock::ffi::Span(labels),dock::ffi::Bytes(MaterialStatus(ActiveDock().MaterialState())),
            dock::ffi::Bytes(load),dock::ffi::Bytes(error),items.size(),missingIcons,icons.CachedPaths(),
            prefs.pinned.size(),prefs.added.size(),prefs.removed.size(),selected,
            Running(),ActiveDock().LayersVisible(),summonHotkeyRegistered,applied,saved};
        return OrganizerWide(dock::ffi::State(prefs,status));
    }
    std::shared_ptr<const WidgetBitmap> DockArtwork(Artwork id) {
        static constexpr std::array names{L"launchpad.png", L"recycle-bin.png", L"control-center.png", L"system-tray.png"};
        const auto index = static_cast<std::size_t>(id);
        auto& cached = artwork[index];
        if (!cached.attempted && !artworkDirectory.empty()) {
            cached.attempted = true;
            cached.bitmap = ReadDockArtwork(artworkDirectory / names[index]);
        }
        return cached.bitmap;
    }
    std::shared_ptr<const WidgetBitmap> Icon(const dock::Item& item) {
        const auto slot = dock::ffi::lens_dock_artwork(item.kind,dock::ffi::Bytes(item.path));
        if (slot == static_cast<int>(Artwork::RecycleBin)) {
            if (RecycleBinItem(item.path)) {
                if (const auto bitmap = std::atomic_load(&recycleArtwork->bitmap)) return bitmap;
                if (const auto bitmap = DockArtwork(Artwork::RecycleBin)) return bitmap;
            }
        } else if (slot >= 0 && slot < static_cast<int>(Artwork::Count)) {
            return DockArtwork(static_cast<Artwork>(slot));
        }
        const auto& path = item.kind == dock::Kind::Lume ? lumePath : item.path;
        return path.empty() ? nullptr : icons.Find(OrganizerWide(path));
    }
    std::vector<std::wstring> BarIconPaths() const {
        std::vector<std::wstring> paths;
        for (const auto& item : items) {
            const auto src=session::lens_dock_icon_source(item.kind,false);
            if (src==session::IconSource::Preview) {
                for (const auto& member : item.previewPaths) paths.push_back(OrganizerWide(member));
            } else {
                const auto& path=src==session::IconSource::Manager?lumePath:item.path;
                if (!path.empty()) paths.push_back(OrganizerWide(path));
            }
        }
        if (!lumePath.empty()) paths.push_back(OrganizerWide(lumePath));
        return paths;
    }
    void UpdateIcons() {
        if (!helper) return;
        auto paths = BarIconPaths();
        // Keep collection previews warm before the rest of a large launchpad.
        for (const auto& collection : prefs.collections)
            for (const auto& member:dock::ffi::PreviewPaths(collection,pathKey))
                paths.push_back(OrganizerWide(member));
        // Prepare/Show inventories the desktop. Do not enumerate both desktop
        // folders on the first frame or on every running-window change.
        for (const auto& entry : dock::LaunchpadItems(launchpadDesktop, prefs.added, prefs.order, pathKey, searchKey,
                                                      {}, prefs.removed))
                paths.push_back(OrganizerWide(entry.path));
        unsigned dpi = 96;
        for (std::size_t slot = 0; slot < projected.size(); ++slot)
            dpi = std::max(dpi, GetDpiForWindow(docks[slot]->Handle()));
        iconPixels = dock::ffi::lens_dock_icon_pixels(dpi,prefs.iconScale,prefs.launchpadIconScale);
        static_assert(sizeof(wchar_t)==2);
        std::vector<dock::ffi::View<wchar_t>> inputs;
        inputs.reserve(paths.size());
        for (const auto& path : paths) inputs.push_back({path.data(),path.size()});
        const dock::ffi::Rows plan(dock::ffi::lens_dock_icons(dock::ffi::Span(inputs),MaxIconPaths));
        std::vector<std::wstring> unique;
        unique.reserve(plan.size());
        for (const auto& row : plan) unique.push_back(std::move(paths[row.source]));
        const HWND target = helper;
        if (!icons.SetPaths(unique, [target,pending=iconNotificationPending] {
                if(!pending->exchange(true)&&!PostMessageW(target,IconsUpdated,0,0))pending->store(false);
            }, iconPixels))
            OutputDebugStringW(L"Lume Dock icon cache update rejected\n");
    }
    void ResolveTargets() {
        targets.clear();
        for (const auto& path : prefs.pinned) targets.push_back(dock_sources::ShortcutTarget(path));
        collectionTargets.clear();
        if (!prefs.animation) return;
        for (const auto& id : prefs.dockCollections) {
            const auto* group = dock::FindCollection(prefs, id);
            if (!group) continue;
            auto& programs = collectionTargets[id];
            for (const auto& path : group->paths) {
                auto target = dock_sources::ShortcutTarget(path);
                const auto key = pathKey(target);
                if (dock::ffi::lens_dock_program_target(dock::ffi::Bytes(key),DockShellLocation(OrganizerWide(target))!=nullptr))
                    programs.push_back(std::move(target));
            }
        }
    }
    std::size_t ResolveDockItem(std::size_t index) const {
        const auto displayed = ActiveDock().ItemAt(index);
        if (!displayed) return DockWindow::None;
        const auto key = dock::MotionKey(*displayed);
        for (std::size_t i = 0; i < items.size(); ++i)
            if (dock::MotionKey(items[i]) == key) return i;
        return DockWindow::None;
    }
    void CheckRecycleArtwork(ULONGLONG now,UINT delay) {
        if(!delay)return;
        // Resolving a shortcut may pump Shell messages and replace the pin list.
        const auto pins=prefs.pinned;
        if (std::none_of(pins.begin(), pins.end(),
                [this](const auto& path) { return RecycleBinItem(path); })) return;
        if (recycleArtwork->busy.exchange(true)) return;
        nextRecycleCheck = now + delay; // Piggyback on the existing three-second Dock poll.
        auto* query = new RecycleArtwork::Query{recycleArtwork, helper, iconNotificationPending};
        if (!TrySubmitThreadpoolCallback(RecycleArtwork::Read, query, nullptr)) {
            delete query;
            recycleArtwork->busy = false;
        }
    }
    bool Refresh(bool force = false) {
        if (!ready) return false;
        if (!force && !PollPlan().refresh) return true;
        bool inventoryChanged = false;
        const auto now = GetTickCount64();
        const auto timing=session::lens_dock_timing(force,now,checkedScreens,nextRecycleCheck,helper!=nullptr);
        CheckRecycleArtwork(now,timing.artwork);
        if (timing.checkScreens) {
            checkedScreens = now;
            auto inventory = ReadScreens();
            if (!inventory.empty() && inventory != screens) {
                inventoryChanged = true;
                screens = std::move(inventory);
                BindLegacyScreen();
            }
        }
        auto desired = Targets();
        if (desired.empty()) { diag::Log("dock", "restore: no display available"); return false; }
        const bool moved = desired != projected;
        auto running = dock_sources::RunningApps();
        // The right side represents open apps independently of pinned shortcuts
        // and collections on the left.
        const bool managerOpen = managerVisible && managerVisible();
        if (managerOpen && options.managerWindow && !lumePath.empty())
            running.push_back({lumePath, "Lens", false, reinterpret_cast<std::uint64_t>(options.managerWindow())});
        auto next = dock::DockItemsFor(prefs, targets, running, pathKey, lumePath, managerOpen, collectionTargets);
        for (auto& item : next)
            if (item.kind == dock::Kind::Lume) item.running = managerOpen;
        // Explorer can hide one of the two layered Dock windows while
        // restarting its desktop host. Keep refreshing in that state so the
        // Dock re-shows and restacks instead of waiting for a process restart.
        const bool same=!force&&!moved&&SameItems(next,items);
        const bool visible=same&&std::all_of(docks.begin(),docks.begin()+projected.size(),
            [](const auto& window){return window->LayersVisible();});
        const auto plan=session::lens_dock_refresh(force,moved,same,visible,inventoryChanged,applying,prefs.controlCenter);
        if(plan.skip){
            if(plan.notify&&notify)notify(State(),false);
            return true;
        }
        items=std::move(next);
        if(plan.reset){
            EndSummon();
            controlCenter.Close(); collectionPopup.Hide(); launchpad.Hide();
            activeSlot = 0;
        }
        while (docks.size() < desired.size()) docks.push_back(std::make_unique<DockWindow>(instance, Ports(docks.size())));
        for (std::size_t slot = desired.size(); slot < projected.size(); ++slot) docks[slot]->Stop();
        projected = std::move(desired);
        if (plan.reset) ResetSummonEdge();
        auto look = Look(prefs);
        for (std::size_t slot = 0; slot < projected.size(); ++slot) {
            look.monitor = projected[slot];
            if (!docks[slot]->Show(items, look)) {
                diag::Log("dock", "window show or paint failed, slot=" + std::to_string(slot));
                error = "runtime"; return false;
            }
        }
        UpdateIcons();
        if (plan.prewarm) controlCenter.Prewarm(instance, ActiveDock().Handle(), ControlCenterLook());
        if (plan.notify && notify) notify(State(), false);
        return true;
    }
    session::Triggers Triggers() const {
        return session::lens_dock_triggers(session::Describe(prefs),helper && ready && !stopped,
            summonCapturing,gameIdle,prefs.summonShortcutCode);
    }
    bool WantsEdgeSummon() const {return Triggers().edge;}
    bool EnsureSummonMouseHook() {
        if (!summonMouseHook)
            summonMouseHook = SetWindowsHookExW(WH_MOUSE_LL, SummonMouse, GetModuleHandleW(nullptr), 0);
        return summonMouseHook != nullptr;
    }
    void ReleaseSummonMouseHook() {
        if (summonMouseHook) { UnhookWindowsHookEx(summonMouseHook); summonMouseHook = nullptr; }
    }
    void CancelEdgeSummon() {
        if (edgeSummonAt && helper) KillTimer(helper, EdgeSummonTimer);
        edgeSummonAt = 0;
        pendingEdgeSummon.reset();
    }
    void ResetSummonEdge() {
        CancelEdgeSummon();
        if (!WantsEdgeSummon()) return;
        POINT cursor{};
        summonEdge.Reset(GetCursorPos(&cursor) ? std::optional<POINT>{cursor} : std::nullopt, projected, prefs.edge);
    }
    void UpdateSummonTriggers(bool resetEdge = false) {
        if (summonHotkeyRegistered && helper) UnregisterHotKey(helper, SummonHotkeyId);
        summonHotkeyRegistered = false;
        const auto triggers=Triggers();
        const auto plan=session::lens_dock_watch(triggers.edge,triggers.end,resetEdge,summonMouseHook!=nullptr,summoned);
        if(triggers.end)EndSummon();
        if(plan.reset)ResetSummonEdge();
        if(plan.hook)EnsureSummonMouseHook();
        if(plan.cancel)CancelEdgeSummon();
        if(plan.release)ReleaseSummonMouseHook();
        if (triggers.key)
            summonHotkeyRegistered=RegisterHotKey(helper,SummonHotkeyId,triggers.modifiers,triggers.key)!=FALSE;
    }
    void EndSummon() {
        CancelEdgeSummon();
        const bool wasSummoned = summoned;
        summoned = false;
        if (!WantsEdgeSummon()) ReleaseSummonMouseHook();
        if (wasSummoned) docks[summonedSlot]->RestoreDesktopLayer();
    }
    void RaiseDock(std::size_t slot, bool allowFullscreen) {
        if (slot >= projected.size() || !docks[slot]->SummonTemporarily(allowFullscreen)) return;
        if (!EnsureSummonMouseHook()) { docks[slot]->RestoreDesktopLayer(); return; }
        activeSlot = summonedSlot = slot;
        summoned = true;
    }
    void BeginShortcutSummon() {
        using session::Summon;
        POINT cursor{};
        const session::Shortcut state{activeSlot,stopped,summonCapturing,prefs.enabled,prefs.summonEnabled,
            prefs.summonMode==dock::SummonMode::Shortcut,prefs.summonShortcutCode!=0,
            summonHotkeyRegistered,summoned,gameIdle,GetCursorPos(&cursor)!=FALSE};
        const DockDisplays displays(projected);
        const auto choice=session::lens_dock_shortcut_summon(&state,cursor,&displays);
        if(choice.action==Summon::Ignore)return;
        if(choice.action==Summon::End){EndSummon();return;}
        activeSlot=choice.slot;
        if(choice.action==Summon::Resume)Refresh(true);
        RaiseDock(activeSlot,true);
    }
    static bool ProbeInput(const void* context,session::Probe probe,POINT cursor) noexcept {
        const auto& h=*static_cast<const Impl*>(context);
        using session::Probe;
        switch(probe){
        case Probe::Desktop:return CurrentDesktopAcceptsInput();
        case Probe::Taskbar:return ExplorerTaskbarAt(cursor);
        case Probe::Temporary:return h.docks[h.summonedSlot]->IsTemporarilySummoned();
        case Probe::Buttons:
            for(const auto button:{VK_LBUTTON,VK_RBUTTON,VK_MBUTTON,VK_XBUTTON1,VK_XBUTTON2})
                if(GetAsyncKeyState(button)<0)return true;
            return false;
        case Probe::OwnWindow:return h.HitSummonedDock(cursor);
        }
        return false;
    }
    void BeginEdgeSummon(bool dwellElapsed) {
        const auto slot=pendingEdgeSummon.value_or(SIZE_MAX);
        POINT cursor{};
        const session::Edge edge{edgeSummonAt,GetTickCount64(),prefs.edge,dwellElapsed,pendingEdgeSummon.has_value(),
            WantsEdgeSummon(),GetCursorPos(&cursor)!=FALSE,summoned};
        const session::Input input{this,ProbeInput};
        const DockDisplays displays(projected);
        const auto area=slot<displays.count?displays.get(displays.context,slot):DockArea{};
        const auto plan=session::lens_dock_dwell(&edge,cursor,slot<displays.count?&area:nullptr,&input);
        switch(plan.action){
        case session::Summon::Cancel:CancelEdgeSummon();break;
        case session::Summon::Arm:
            edgeSummonAt=GetTickCount64()+plan.ms;
            if(!SetTimer(helper,EdgeSummonTimer,plan.ms,nullptr))CancelEdgeSummon();
            break;
        case session::Summon::Show:CancelEdgeSummon();summoned=false;RaiseDock(slot,false);break;
        default:break;
        }
    }
    bool HitSummonedDock(POINT point) const {
        // The icon window includes transparent room for enlarged icons. Use
        // the actual hit so a click through this area dismisses the Dock.
        const HWND hit = GetAncestor(WindowFromPoint(point), GA_ROOT);
        return hit && (docks[summonedSlot]->OwnsInputWindow(hit) ||
                       hit == launchpad.Handle() || hit == launchpad.SearchHandle() ||
                       hit == collectionPopup.Handle() || hit == controlCenter.Handle());
    }
    static LRESULT CALLBACK SummonMouse(int code, WPARAM message, LPARAM data) {
        auto* self = current;
        const bool click = message == WM_LBUTTONDOWN || message == WM_RBUTTONDOWN ||
                           message == WM_MBUTTONDOWN || message == WM_XBUTTONDOWN;
        if (code == HC_ACTION && self && self->helper) {
            const auto& mouse = *reinterpret_cast<const MSLLHOOKSTRUCT*>(data);
            if(click||(message==WM_MOUSEMOVE&&self->WantsEdgeSummon())){
                const auto pending=self->pendingEdgeSummon.value_or(SIZE_MAX);
                const bool edge=!click&&pending<self->projected.size()&&
                    DockSummonEdge::AtEdge(mouse.pt,self->projected[pending],self->prefs.edge);
                const auto slot=click?std::nullopt:self->summonEdge.Move(mouse.pt,self->projected,self->prefs.edge);
                const session::Input input{self,ProbeInput};
                const auto plan=session::lens_dock_hook(&input,mouse.pt,click,self->summoned,
                    self->pendingEdgeSummon.has_value(),edge,slot.has_value());
                if(plan.cancel)self->CancelEdgeSummon();
                if(plan.action==session::Summon::Dismiss)PostMessageW(self->helper,SummonedDockDismissed,0,0);
                if(plan.action==session::Summon::Post&&PostMessageW(self->helper,EdgeSummonRequested,0,0))
                    self->pendingEdgeSummon=slot;
            }
        }
        return CallNextHookEx(self ? self->summonMouseHook : nullptr, code, message, data);
    }
    bool CreateHelper() {
        if (helper) return true;
        WNDCLASSEXW wc{};
        wc.cbSize = sizeof(wc);
        wc.hInstance = instance;
        wc.lpfnWndProc = HelperProcedure;
        wc.lpszClassName = L"LumeDockSession";
        if (!RegisterClassExW(&wc) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) return false;
        helper = CreateWindowExW(0, wc.lpszClassName, L"", 0, 0, 0, 0, 0, HWND_MESSAGE, nullptr, instance, this);
        if (!helper) return false;
        current = this;
        if (!gameIdle) WatchApps();
        return true;
    }
    session::Poll PollPlan(bool running=false)const{
        return session::lens_dock_poll(gameIdle,summoned,running,prefs.launchpadEnabled);
    }
    void WatchApps() {
        hook = SetWinEventHook(EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, nullptr, WindowEvent, 0, 0,
                               WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        // Minimized windows join and leave the Dock promptly.
        minimizeHook = SetWinEventHook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, nullptr, WindowEvent, 0, 0,
                                       WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        const auto plan=PollPlan();
        SetTimer(helper,PollTimer,plan.poll,nullptr);
        SetTimer(helper,PrepareTimer,plan.prepare,nullptr);
    }
    void StopWatchingApps() {
        if (hook) { UnhookWinEvent(hook); hook = nullptr; }
        if (minimizeHook) { UnhookWinEvent(minimizeHook); minimizeHook = nullptr; }
        if (!helper) return;
        for (const auto timer : {PollTimer, SettleTimer, PrepareTimer}) KillTimer(helper, timer);
    }
    void DestroyHelper(bool keepIcons = false) {
        ReleaseOverflow(true);
        pendingMenu.reset();
        if(BinEvent(session::BinEvent::Cancel))pendingRecycle={};
        if (summonHotkeyRegistered && helper) UnregisterHotKey(helper, SummonHotkeyId);
        summonHotkeyRegistered = false;
        EndSummon();
        ReleaseSummonMouseHook();
        CancelEdgeSummon();
        StopWatchingApps();
        // A disabled Dock only needs the bar's own icons for its next first
        // paint. Extra launchpad pages are prefetched again by PrepareTimer.
        if (!keepIcons) icons.Stop();
        else if (!items.empty()) icons.SuspendExcept(BarIconPaths());
        else icons.Suspend();
        playing.reset();
        playingCheckedAt = 0;
        launchpadDesktop.clear();
        iconNotificationPending=std::make_shared<std::atomic_bool>(false);
        if (helper) { DestroyWindow(helper); helper = nullptr; }
        if (current == this) current = nullptr;
    }
    static void CALLBACK WindowEvent(HWINEVENTHOOK, DWORD event, HWND window, LONG object, LONG child, DWORD, DWORD) {
        if (!current || !current->helper || object != OBJID_WINDOW || child != CHILDID_SELF || !window) return;
        if (event==EVENT_OBJECT_SHOW && current->trayPanel.Opening())
            current->trayPanel.OnShellShow(window);
        const auto delay=session::lens_dock_event_delay(current->gameIdle,
            event==EVENT_SYSTEM_MINIMIZESTART||event==EVENT_SYSTEM_MINIMIZEEND);
        if(delay&&GetAncestor(window,GA_PARENT)==GetDesktopWindow())SetTimer(current->helper,SettleTimer,delay,nullptr);
    }
    std::shared_ptr<const WidgetBitmap> Cover(const dock::Item& item) {
        if (item.kind != dock::Kind::Window || !options.nowPlaying) return nullptr;
        const auto now = GetTickCount64();
        if (!playingCheckedAt || now - playingCheckedAt >= 1000) { playingCheckedAt = now; playing = options.nowPlaying(); }
        if (!playing || !playing->cover || playing->app.empty()) return nullptr;
        const auto stem = std::filesystem::u8path(item.path).stem().u8string();
        return dock::ffi::lens_dock_cover(dock::ffi::Bytes(stem),dock::ffi::Bytes(playing->app)) ? playing->cover : nullptr;
    }
    static LRESULT CALLBACK HelperProcedure(HWND hwnd, UINT message, WPARAM w, LPARAM l) {
        auto* self = reinterpret_cast<Impl*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
        if (message == WM_NCCREATE) {
            self = static_cast<Impl*>(reinterpret_cast<CREATESTRUCTW*>(l)->lpCreateParams);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
        }
        if (self && message == WM_HOTKEY && w == SummonHotkeyId) { self->BeginShortcutSummon(); return 0; }
        if (self && message == EdgeSummonRequested) { self->BeginEdgeSummon(false); return 0; }
        if(self&&message==WM_TIMER&&w==OverflowTimer){
            const bool masking=self->overflowGuard.Poll(self->trayPanel.Opening());
            const bool active=self->trayPanel.Poll(self->ControlCenterLook());
            if(!active&&!masking)KillTimer(hwnd,OverflowTimer);
            return 0;
        }
        if (self && message == WM_TIMER && w == EdgeSummonTimer) { self->BeginEdgeSummon(true); return 0; }
        if (self && message == SummonedDockDismissed) { self->EndSummon(); return 0; }
        if (self && message == DockShellMenuResultMessage) {
            if (l >= 0 && l <= static_cast<LPARAM>(DockShellMenuAction::Reveal))
                self->FinishDockShellMenu(w, static_cast<DockShellMenuAction>(l));
            return 0;
        }
        if (self && message == RecycleDropped) {
            self->CompleteRecycleRequest();
            return 0;
        }
        if (self && message == IconsUpdated) {
            self->iconNotificationPending->store(false);
            for (std::size_t slot = 0; slot < self->projected.size(); ++slot) self->docks[slot]->RequestPaint();
            self->launchpad.Invalidate(); self->collectionPopup.Invalidate(); return 0;
        }
        if (self && message == WM_TIMER && w == PrepareTimer) {
            KillTimer(hwnd, PrepareTimer);
            if (self->PollPlan(self->Running()).prewarm) {
                self->launchpad.Prepare(self->ActiveDock().ScreenBounds(), self->prefs.frosted, self->prefs.edge, self->prefs.transparent, self->prefs.acrylic);
                self->UpdateIcons();
            }
            return 0;
        }
        if (self && message == WM_TIMER && w == MotionTimer) {
            self->PollMotion();
            return 0;
        }
        if (self && message == WM_TIMER && (w == SettleTimer || w == PollTimer)) {
            if (w == SettleTimer) KillTimer(hwnd, SettleTimer);
            if (!self->PollPlan().refresh) return 0;
            self->Refresh();
            if(self->ready&&!self->icons.RetryMissing())OutputDebugStringW(L"Lume Dock icon recovery rejected\n");
            return 0;
        }
        return DefWindowProcW(hwnd, message, w, l);
    }
    // A transition borrows both snapshots on the UI thread. Swapping them
    // again restores the original if setup or durable persistence fails.
    struct Transition {
        Impl& host;
        dock::Preferences* candidate;
        static bool Run(void* context,session::Effect effect) noexcept {
            using E=session::Effect;
            auto& tx=*static_cast<Transition*>(context);
            auto& h=tx.host;
            const auto& p=h.prefs;
            try {
                switch(effect) {
                case E::Dismiss: h.collectionPopup.Hide(); h.launchpad.Hide(); h.controlCenter.Close(); break;
                case E::Swap:
                    if (!tx.candidate) return false;
                    std::swap(h.prefs,*tx.candidate);
                    break;
                case E::Resolve: h.ResolveTargets(); break;
                case E::JoinMotion: h.FinishMotion(); break;
                case E::Disable:
                    h.ready=false;
                    h.launchpad.Stop();
                    h.collectionPopup.Stop();
                    h.StopDocks();
                    h.DestroyHelper(true);
                    h.items.clear();
                    return h.animation.Stop();
                case E::Enable:
                    if (!h.CreateHelper()) {
                        diag::Log("dock","helper creation failed, win32="+std::to_string(GetLastError()));
                        return false;
                    }
                    h.ready=true;
                    return h.Refresh(true);
                case E::Launchpad:
                    h.launchpad.SetMaterial(p.frosted,p.transparent,p.acrylic);
                    h.collectionPopup.SetMaterial(p.frosted,p.transparent,p.acrylic);
                    if (!h.launchpad.SetAppearance(p.launchpadScale,p.launchpadIconScale)) {
                        diag::Log("dock","launchpad appearance failed");
                        return false;
                    }
                    h.launchpad.SetMaximized(p.launchpadMaximized);
                    break;
                case E::StopLaunchpad: h.launchpad.Stop(); break;
                case E::Visible: return h.ActiveDock().Visible();
                case E::BeginMotion: h.motionAttempts=0; h.BeginMotion(); break;
                case E::Configure:
                    if (h.gameIdle && p.enabled && p.animation) {h.animation.Pause();return true;}
                    return h.animation.Configure(h.MotionSettings(p));
                case E::Save: return h.Save(p);
                case E::CancelRetry: h.CancelRestore(); break;
                case E::Retry: h.ScheduleRestore(); break;
                case E::EndSummon: h.EndSummon(); break;
                case E::ResetTriggers: h.UpdateSummonTriggers(true); break;
                case E::UpdateTriggers: h.UpdateSummonTriggers(false); break;
                }
                return true;
            } catch (...) {return false;}
        }
    };
    bool Configure(dock::Preferences* candidate) {
        Transition tx{*this,candidate};
        const session::Ports ports{&tx,Transition::Run};
        const auto before=session::Describe(prefs);
        applying=true;
        const auto result=session::lens_dock_transition(&ports,before,
            candidate?session::Describe(*candidate):before,!candidate,gameIdle);
        applying=false;
        static constexpr const char* errors[]={"","runtime","save","rollback"};
        error=errors[static_cast<unsigned>(result)];
        return result==session::Outcome::Ok;
    }
    session::Motion MotionPlan(const dock::Preferences& value,bool running=false) const {
        const session::Startup input{value.enabled,running,gameIdle,value.animation,stopped,helper!=nullptr,motionTask.valid(),applying};
        return session::lens_dock_motion_plan(&input);
    }
    minimize_animation::Preferences MotionSettings(const dock::Preferences& value) const {
        minimize_animation::Preferences motion;
        motion.enabled = MotionPlan(value).enabled;
        motion.dockOnly = true;
        motion.durationMs = value.animationDuration;
        motion.restore = value.animateRestore;
        motion.launch = value.animateLaunch;
        motion.close = value.animateClose;
        motion.unhideTaskbar = false;
        return motion;
    }
    // Both starting and stopping animation hosts can take seconds. Serialize
    // changes on one worker, without waiting on the UI thread when switching games.
    void BeginMotion() {
        const auto plan=MotionPlan(prefs,Running());
        if(!plan.delay)return;
        const auto motion = MotionSettings(prefs);
        motionEnabling = motion.enabled;
        ++motionAttempts;
        try {
            const bool pause=gameIdle && prefs.enabled && prefs.animation;
            motionTask = std::async(std::launch::async, [this, motion, pause] {
                if (pause) { animation.Pause(); return true; }
                return animation.Configure(motion);
            });
        } catch (...) {
            diag::Log("dock", "animation worker unavailable");
            return;
        }
        SetTimer(helper, MotionTimer, plan.delay, nullptr);
    }
    bool FinishMotion() {
        if (helper) KillTimer(helper, MotionTimer);
        if (!motionTask.valid()) return true;
        try { return motionTask.get(); }
        catch (...) { diag::Log("dock", "animation startup exception"); return false; }
    }
    void PollMotion() {
        if(!MotionPlan(prefs).poll)return;
        if (!motionTask.valid()) {
            KillTimer(helper, MotionTimer);
            BeginMotion();
            return;
        }
        if (motionTask.wait_for(std::chrono::milliseconds(0)) != std::future_status::ready) return;
        const bool ok = FinishMotion();
        switch(session::lens_dock_motion_complete(motionEnabling,MotionPlan(prefs).enabled,ok)){
        case session::MotionCompletion::Done:return;
        case session::MotionCompletion::Reconcile:BeginMotion();return;
        case session::MotionCompletion::Error:break;
        }
        const auto state = animation.Snapshot();
        diag::Log("dock", std::string("animation unavailable: ") + MinimizeAnimationErrorName(state.error) +
                  " win32=" + std::to_string(state.systemError) + " attempt=" + std::to_string(motionAttempts));
        const auto delay=session::lens_dock_retry(motionAttempts,true,
            state.error==MinimizeAnimationError::UnsupportedArchitecture ||
            state.error==MinimizeAnimationError::MissingHost || state.error==MinimizeAnimationError::InvalidSettings);
        if (delay) SetTimer(helper,MotionTimer,delay,nullptr);
    }
    void SetGameIdle(bool idle) {
        using session::Game;
        const auto action=session::lens_dock_game(gameIdle,idle,ready,prefs.enabled,stopped,helper!=nullptr,restoreAttempts,restoreTimer!=0);
        if(action==Game::NoChange)return;
        gameIdle=idle;
        if(action==Game::Retry){ScheduleRestore();return;}
        if(action==Game::Record)return;
        for (std::size_t i=0;i<projected.size();++i) docks[i]->RefreshDesktopLayer();
        if (action==Game::Pause) {
            if (prefs.summonMode == dock::SummonMode::Edge) EndSummon();
            StopWatchingApps();
            launchpad.Hide();
            collectionPopup.Hide();
            playingCheckedAt=0;  // refresh on return while keeping the current artwork
        } else {
            WatchApps();
            Refresh(true);
        }
        if (prefs.summonMode == dock::SummonMode::Edge) UpdateSummonTriggers(true);
        motionAttempts = 0;
        BeginMotion();
    }
    void CancelRestore() {
        if (!restoreTimer) return;
        KillTimer(nullptr, restoreTimer);
        restoreTimers.erase(restoreTimer);
        restoreTimer = 0;
    }
    static void CALLBACK RetryRestore(HWND, UINT, UINT_PTR timer, DWORD) {
        const auto it = restoreTimers.find(timer);
        if (it == restoreTimers.end()) return;
        auto* self = it->second;
        const auto action=session::lens_dock_restore_tick(self->applying,self->stopped,self->gameIdle,self->prefs.enabled);
        if(action==session::Restore::Wait)return;
        self->CancelRestore();
        if(action==session::Restore::Cancel)return;
        const bool recovered = self->Restore(true);
        if (self->notify && (recovered || !self->restoreTimer))
            self->notify(self->State(), !recovered);
    }
    void ScheduleRestore() {
        const auto delay=session::lens_dock_restore_delay(restoreAttempts,restoreTimer!=0,stopped,prefs.enabled);
        if(!delay)return;
        ++restoreAttempts;
        restoreTimer=SetTimer(nullptr,0,delay,RetryRestore);
        if (restoreTimer) restoreTimers.emplace(restoreTimer, this);
        else diag::Log("dock", "could not schedule recovery");
    }
    bool Restore(bool retry = false) {
        if (stopped || applying) return false;
        if (middleClose && !options.verification && !taskbarMiddle.Running()) taskbarMiddle.Start();
        CancelRestore();
        if (!retry) restoreAttempts = 0;
        const bool ok=Configure(nullptr);
        if (!ok) {
            diag::Log("dock", restoreTimer ? "restore failed, retry pending" : "restore failed, no retries left");
        } else {
            if (retry) diag::Log("dock", "restored after retry " + std::to_string(restoreAttempts));
            restoreAttempts = 0;
        }
        return ok;
    }
    bool Apply(dock::Preferences next) {
        if (stopped || applying || !dock::Valid(next, pathKey)) return false;
        if (!Configure(&next)) return false;
        if (!prefs.showNotificationArea) ReleaseOverflow(true);
        restoreAttempts=0;
        load="loaded";
        SyncPopup();
        return true;
    }
    void Changed(bool saved) { if (notify) notify(State(saved, saved), !saved); }
    void Update(dock::Preferences next) { const bool saved = Apply(std::move(next)); Changed(saved); }
    bool ToggleLaunchpad() {
        const auto action=session::lens_dock_launcher(prefs.launchpadEnabled,ActiveDock().Visible(),launchpad.Visible());
        if(action==session::Launcher::Ignore)return false;
        collectionPopup.Hide();
        if(action==session::Launcher::Hide){ launchpad.Hide(); return true; }
        if (launchpad.Show(ActiveDock().ScreenBounds(), prefs.frosted, prefs.edge, prefs.transparent, prefs.acrylic)) return true;
        error = "launchpad"; Changed(false);
        return false;
    }
    void OpenWindowsStart(bool quickLinks) {
        launchpad.Hide();
        controlCenter.Close();
        EndSummon();
        const auto plan=session::lens_dock_start_keys(quickLinks,GetAsyncKeyState(VK_LWIN)<0,GetAsyncKeyState(VK_RWIN)<0,
            GetAsyncKeyState(VK_CONTROL)<0,GetAsyncKeyState(VK_MENU)<0,GetAsyncKeyState(VK_SHIFT)<0,quickLinks&&GetAsyncKeyState('X')<0);
        if(!plan.count)return;
        INPUT input[4]{};
        for(UINT i=0;i<plan.count;++i){
            input[i].type=INPUT_KEYBOARD;
            input[i].ki.wVk=plan.keys[i].vk;
            input[i].ki.dwFlags=(plan.keys[i].extended?KEYEVENTF_EXTENDEDKEY:0)|(plan.keys[i].up?KEYEVENTF_KEYUP:0);
        }
        const auto send = [&](UINT n, INPUT* keys) {
            return options.sendStartInput ? options.sendStartInput(n, keys, sizeof(INPUT)) : SendInput(n, keys, sizeof(INPUT));
        };
        const auto sent=send(plan.count,input);
        if(const auto releases=session::lens_dock_start_release(plan.count,sent))
            send(releases,input+plan.count-releases);
    }
    void OpenNotificationArea(std::size_t index) {
        launchpad.Hide();
        controlCenter.Close();
        const auto icon = ActiveDock().IconBounds(index);
        if (IsRectEmpty(&icon)) return;
        const auto bounds = ActiveDock().ScreenBounds();
        const int gap = MulDiv(6, GetDpiForWindow(ActiveDock().Handle()), 96);
        const auto popup = lens_tray_anchor(icon,bounds,prefs.edge,gap);
        const auto anchor = popup.point;
        const auto placement = popup.placement;
        if (options.verification) {
            if (options.openNotificationAreaForTest) options.openNotificationAreaForTest(anchor);
            return;
        }
        const auto panelDpi = GetDpiForWindow(ActiveDock().Handle());
        if (trayPanel.Opening() || (UseLensTrayPanel() && trayPanel.ShowingAt(anchor, placement, panelDpi))) return;
        ReleaseOverflow();
        if (helper) overflowGuard.Begin();
        // A custom flyout also needs ticks on a normal (already visible) taskbar.
        const bool timer = helper && SetTimer(helper, OverflowTimer, 32, nullptr);
        if (!timer) overflowGuard.Release();
        if (!trayPanel.Open(instance, anchor, placement, panelDpi,
                            timer && UseLensTrayPanel(), ControlCenterLook())) ReleaseOverflow();
    }
    void Activate(std::size_t index) {
        if (index >= items.size()) return;
        const auto item = items[index];
        using Action=session::Action;
        using Target=session::Target;
        const auto op=session::lens_dock_activation(item.kind,item.kind==dock::Kind::Running && IsLumePath(item.path),
            !item.runningProgram.empty(),item.orderIndex<targets.size());
        if (op.dismissPopup) collectionPopup.Hide();
        if (op.dismissLauncher) launchpad.Hide();
        const auto target=op.target==Target::Program?item.runningProgram:
            op.target==Target::Shortcut && item.orderIndex<targets.size()?targets[item.orderIndex]:
            op.target==Target::Manager?lumePath:item.path;
        if (op.target!=Target::None) ActiveDock().RecordAppClick(index,target);
        switch (op.action) {
        case Action::Collection: ShowCollection(item.path.substr(11)); return;
        case Action::Notification: OpenNotificationArea(index); return;
        case Action::ControlCenter: {
            ReleaseOverflow();
            const auto anchor=session::lens_dock_control_anchor(ActiveDock().IconBounds(index),ActiveDock().ScreenBounds(),prefs.edge);
            controlCenter.Toggle(instance, ActiveDock().Handle(), anchor, ControlCenterLook(), prefs.edge);
            return;
        }
        case Action::Launchpad: ToggleLaunchpad(); return;
        case Action::Start: OpenWindowsStart(false); return;
        case Action::Manager: if (openManager) openManager(); break;
        case Action::Switch:
            if (!dock_sources::ActivateProgram(target,prefs.animation) && op.fallback) {
                if (dock_sources::IsWindowsSettings(target)) OpenOrganizerTarget(L"ms-settings:");
                else OpenDesktopApplication(OrganizerWide(item.path));
            }
            break;
        case Action::Window: dock_sources::ActivateWindow(item.window,prefs.animation); break;
        case Action::None: return;
        }
        if (op.settle) SetTimer(helper,SettleTimer,op.settle,nullptr);
    }
    // A Dock icon dropped on the Recycle Bin leaves the Dock, like Unpin.
    void Discard(const dock::Item& item) {
        if (stopped || !ready) return;
        auto next = prefs;
        switch(session::lens_dock_discard(item.kind,!item.path.empty(),IsLumePath(item.path))) {
        case session::Discard::Start: if(dock::ffi::UpdateSettings(next,38,0))Update(next); break;
        case session::Discard::Manager: if(EditSession(next,pathKey,SessionEdit::SetManager,{})==dock::Change::Changed)Update(next); break;
        case session::Discard::Unpin: if(dock::Unpin(next,item.path,pathKey)==dock::Change::Changed)Update(next); break;
        case session::Discard::Close: dock_sources::CloseProgram(item.path); break;
        case session::Discard::None: break;
        }
    }
    std::unique_ptr<session::Bins,decltype(&session::lens_dock_bins_drop)> bins{
        session::lens_dock_bins_new(),session::lens_dock_bins_drop};
    bool RecycleBinItem(const std::string& path) {
        const auto key=dock::ffi::Bytes(path);
        const auto cached=session::lens_dock_bin_read(bins.get(),key);
        if(cached>=0)return cached!=0;
        const auto copy=path;
        const auto result=dock_sources::IsRecycleBin(copy);
        session::lens_dock_bin_store(bins.get(),dock::ffi::Bytes(copy),result);
        return result;
    }
    bool BinEvent(session::BinEvent event,bool valid=true)const{
        return session::lens_dock_bin_event(bins.get(),event,!stopped&&ready,valid);
    }
    bool IsLumePath(std::string_view path) const {
        return !lumePath.empty() && pathKey(path) == pathKey(lumePath);
    }
    struct PendingRecycle {
        HWND owner;
        std::string bin;
        std::vector<std::string> paths;
    };
    PendingRecycle pendingRecycle{};
    bool QueueRecycle(std::size_t slot, std::vector<std::string> paths, std::string bin) {
        if(!BinEvent(session::BinEvent::Check,helper&&slot<projected.size()&&slot<docks.size()))return false;
        const auto owner = docks[slot]->Handle();
        if (!owner) return false;
        std::vector<std::string> keys;keys.reserve(paths.size());
        std::vector<dock::ffi::Text> inputs;inputs.reserve(paths.size());
        for(const auto& path:paths)inputs.push_back(dock::ffi::Bytes(keys.emplace_back(pathKey(path))));
        const auto manager=lumePath.empty()?std::string{}:pathKey(lumePath);
        const dock::ffi::Rows plan(dock::ffi::lens_dock_recyclable(dock::ffi::Span(inputs),
            dock::ffi::Bytes(manager),!lumePath.empty(),&paths,[](const void* context,std::size_t i)noexcept{
                try{return dock_sources::CanRecycle((*static_cast<const std::vector<std::string>*>(context))[i]);}
                catch(...){return false;}
            }));
        std::vector<std::string> candidates;candidates.reserve(plan.size());
        for(const auto& row:plan)candidates.push_back(paths[row.source]);
        PendingRecycle request{owner,std::move(bin),std::move(candidates)};
        // The Shell can pump messages during validation. Recheck the owner before posting.
        if(!BinEvent(session::BinEvent::Post,helper&&!request.paths.empty()&&slot<projected.size()&&slot<docks.size()&&
            owner==docks[slot]->Handle()))return false;
        pendingRecycle=std::move(request);
        if(PostMessageW(helper,RecycleDropped,0,0))return true;
        if(BinEvent(session::BinEvent::Cancel))pendingRecycle={};
        return false;
    }
    void CompleteRecycleRequest() {
        if(!BinEvent(session::BinEvent::Begin))return;
        const auto request=std::move(pendingRecycle);
        std::vector<std::string> recycled;
        try{recycled=dock_sources::Recycle(request.owner,request.paths);}
        catch(...){ /* No successful paths were reported by the Shell. */ }
        if(!BinEvent(session::BinEvent::Finish))return;
        struct Completion{
            Impl& host;
            const PendingRecycle& drop;
            const std::vector<std::string>& moved;
            dock::Preferences next;
        } completion{*this,request,recycled,{}};
        session::lens_dock_bin_complete(!recycled.empty(),&completion,[](void* context,session::BinEffect effect)noexcept{
            auto& c=*static_cast<Completion*>(context);
            auto& self=c.host;
            using session::BinEffect;
            try{
                switch(effect){
                case BinEffect::Notify:
                    for(const auto& bar:self.docks)if(bar->Handle()==c.drop.owner){
                        bar->CompleteRecycle(c.drop.bin,!c.moved.empty());
                        break;
                    }
                    return self.ready&&!self.stopped;
                case BinEffect::Edit:
                    self.nextRecycleCheck=0;
                    c.next=self.prefs;
                    return EditSession(c.next,self.pathKey,SessionEdit::Recycled,
                        {{},{},c.moved,0,0,dock_sources::DesktopPaths()})==dock::Change::Changed;
                case BinEffect::Update:self.Update(std::move(c.next));break;
                case BinEffect::Refresh:self.Refresh(true);break;
                }
            }catch(...){ /* Never unwind through a Rust callback. */ }
            return false;
        });
    }
    // Running Explorer locations do not have a filesystem path of their own.
    // Store the same shortcut type used for direct drops.
    std::optional<std::string> PinPath(const std::string& path) {
        const auto* location = DockShellLocation(OrganizerWide(path));
        if (!location) return path;
        const auto key = pathKey(path);
        for (std::size_t slot = 0; slot < targets.size(); ++slot)
            if (pathKey(targets[slot]) == key) return prefs.pinned[slot];
        return ShellLocationShortcut(location);
    }
    bool RequestMenuMaterial(UINT command) {
        const auto request = materialSelection;
        const int setting=session::lens_dock_menu_setting(command,prefs.showStartMenu);
        static constexpr std::array commands{ui::PageCommand::DockLiquidGlass,ui::PageCommand::DockFrostedGlass,
            ui::PageCommand::DockAcrylic,ui::PageCommand::DockNoMaterial};
        if(!request||setting<2||setting>5)return false;
        request(commands[static_cast<std::size_t>(setting-2)],ActiveDock().Handle());
        return true;
    }
    using MenuAction = DockShellMenuAction;
    std::wstring ContextPath(const dock::Item& item) const {
        using K = dock::Kind;
        if (item.kind != K::Pinned && item.kind != K::Running && item.kind != K::Window) return {};
        const auto original = OrganizerWide(item.path);
        if (const auto* location = DockShellLocation(original)) return location;
        // System locations have no file. Send the namespace item itself,
        // not the private shortcut Lume stores to keep it on the Dock.
        if (item.kind == K::Pinned && IsManagedShellLocationShortcut(item.path)) {
            const auto target = OrganizerWide(item.target.empty() ? dock_sources::ShortcutTarget(item.path) : item.target);
            if (const auto* location = DockShellLocation(target)) return location;
            PIDLIST_ABSOLUTE pidl = nullptr;
            Microsoft::WRL::ComPtr<IShellLinkW> link;
            Microsoft::WRL::ComPtr<IPersistFile> file;
            if (SUCCEEDED(CoCreateInstance(CLSID_ShellLink, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&link))) &&
                SUCCEEDED(link.As(&file)) && SUCCEEDED(file->Load(original.c_str(), STGM_READ)) &&
                SUCCEEDED(link->GetIDList(&pidl)) && pidl) {
                PWSTR raw = nullptr;
                if (SUCCEEDED(SHGetNameFromIDList(pidl, SIGDN_DESKTOPABSOLUTEPARSING, &raw)) && raw) {
                    std::wstring parsing(raw);
                    CoTaskMemFree(raw);
                    CoTaskMemFree(pidl);
                    return parsing;
                }
                CoTaskMemFree(raw);
            }
            CoTaskMemFree(pidl);
            return {};
        }
        // A real shortcut's Explorer verbs belong to the shortcut itself.
        return organizer::NormalizeLocalPath(item.path) ? original : std::wstring{};
    }
    DockShellMenuOptions IconMenuOptions(const dock::Item& item, bool shellItem) const {
        return session::lens_dock_menu(item.kind,shellItem,item.kind==dock::Kind::Running && IsLumePath(item.path),
            !item.path.empty(),prefs.showStartMenu,prefs.transparent,prefs.acrylic,prefs.frosted);
    }
    bool UseMenuOwner(HWND owner) {
        const auto found = std::find_if(docks.begin(), docks.begin() + projected.size(), [&](const auto& dock) {
            return dock->Handle() == owner && dock->Visible();
        });
        if (found == docks.begin() + projected.size()) return false;
        activeSlot = static_cast<std::size_t>(found - docks.begin());
        return true;
    }
    void ExecuteIconMenu(const PendingMenu& menu, MenuAction action) {
        const auto& item=menu.item;
        const auto plan=session::lens_dock_icon_command(action,menu.options.actions,
            item.kind==dock::Kind::Collection&&dock::IsCollectionKey(item.path),ready,stopped);
        if(plan.action==session::Icon::Ignore||!UseMenuOwner(menu.owner))return;
        if(plan.action==session::Icon::Open){
            const auto key = dock::MotionKey(item);
            const auto found = std::find_if(items.begin(), items.end(), [&](const auto& entry) { return dock::MotionKey(entry) == key; });
            if (found != items.end()) Activate(static_cast<std::size_t>(found - items.begin()));
            return;
        }
        if(plan.action==session::Icon::Rename||plan.action==session::Icon::Delete){
            const auto id = item.path.substr(11);
            if (const auto* group = dock::FindCollection(prefs, id)) {
                if(plan.action==session::Icon::Rename){
                    const auto title = group->title;
                    if (!collectionPopup.Visible() || popupId != id) ShowCollection(id);
                    collectionPopup.BeginRename(id, title);
                } else DeleteCollection(id);
            }
            return;
        }
        if(plan.action==session::Icon::Reveal){RevealPath(item.path);return;}
        if(plan.command)ApplyDockMenuCommand(plan.command,item);
    }
    void LocalIconMenu(PendingMenu menu) {
        if (stopped || !ready || !UseMenuOwner(menu.owner)) return;
        const auto root = CreatePopupMenu();
        if (!root) return;
        constexpr UINT base = 0x8100;
        UINT command = 0;
        if (AppendDockShellMenu(root, menu.options, base)) {
            SetForegroundWindow(menu.owner);
            command = TrackPopupMenuEx(root, TPM_RETURNCMD | TPM_RIGHTBUTTON, menu.point.x, menu.point.y, menu.owner, nullptr);
            if (IsWindow(menu.owner)) PostMessageW(menu.owner, WM_NULL, 0, 0);
        }
        DestroyMenu(root);
        if (command >= base && command <= base + static_cast<UINT>(MenuAction::Reveal))
            ExecuteIconMenu(menu, static_cast<MenuAction>(command - base));
    }
    void FinishDockShellMenu(UINT_PTR token, MenuAction action) {
        if (!pendingMenu || pendingMenu->token != token) return;
        auto menu = std::move(*pendingMenu);
        pendingMenu.reset();
        if (action == MenuAction::Unavailable) {
            menu.options.actions |= DockShellMenuBit(MenuAction::Open);
            LocalIconMenu(std::move(menu));
        } else {
            ExecuteIconMenu(menu, action);
        }
    }
    void DockMenu(std::size_t index, POINT point) {
        if (stopped || !ready) return;
        // The modal menu pumps timers/settings updates, which may replace items.
        // Keep the clicked item's value alive until its command is handled.
        const auto item = index < items.size() ? std::optional<dock::Item>{items[index]} : std::nullopt;
        pendingMenu.reset();
        using session::Route;
        const auto plan=session::lens_dock_menu_route(item?static_cast<int>(item->kind):-1,options.verification,
            !!options.shellContextMenu,item&&IsLumePath(item->path));
        if(plan.closeCenter)controlCenter.Close();
        if(plan.route==Route::Start){
            collectionPopup.Hide();
            OpenWindowsStart(true);
            return;
        }
        if(plan.route==Route::Background){
            const UINT command = Menu([&] {
                return LumeWidgetMenu::ShowDock(ActiveDock().Handle(), point, prefs.frosted, prefs.transparent,
                                                prefs.showStartMenu, true, prefs.acrylic);
            });
            ApplyDockMenuCommand(command, std::nullopt);
            return;
        }
        if(plan.route==Route::Shell){
            const auto owner = ActiveDock().Handle();
            const auto path = ContextPath(*item);
            if (++nextMenuToken == 0) ++nextMenuToken;
            PendingMenu menu{nextMenuToken, owner, point, *item, IconMenuOptions(*item, !path.empty())};
            if (!path.empty() && helper) {
                pendingMenu = menu;
                const auto submit = options.shellContextMenu ? options.shellContextMenu : ShowDockShellContextMenu;
                if (submit(owner, point, path, menu.options, helper, menu.token)) return;
                FinishDockShellMenu(menu.token, MenuAction::Unavailable);
            } else {
                LocalIconMenu(std::move(menu));
            }
            return;
        }
        if(plan.route==Route::Collection){ CollectionMenu(item->path.substr(11), ActiveDock().Handle(), point); return; }
        const UINT command = Menu([&] {
            return LumeWidgetMenu::ShowDockItem(ActiveDock().Handle(), point, plan.onBar, false, false,
                                                true, prefs.frosted, prefs.transparent,
                                                plan.canClose,
                                                prefs.showStartMenu, true, prefs.acrylic);
        });
        ApplyDockMenuCommand(command, item);
    }
    void ApplyDockMenuCommand(UINT command, const std::optional<dock::Item>& item) {
        if (stopped || !ready) return;
        if (RequestMenuMaterial(command)) return;
        auto next = prefs;
        const int setting=session::lens_dock_menu_setting(command,prefs.showStartMenu);
        if (setting>=0) {
            if (dock::ffi::UpdateSettings(next,static_cast<std::size_t>(setting),0)) Update(std::move(next));
            return;
        }
        using session::MenuEffect;
        const auto action=session::lens_dock_menu_effect(command,item?static_cast<int>(item->kind):-1,
            item&&IsLumePath(item->path),item&&!item->path.empty());
        switch(action){
        case MenuEffect::Create:CreateNewCollection(true);break;
        case MenuEffect::ShowManager:case MenuEffect::HideManager:
            if(EditSession(next,pathKey,SessionEdit::SetManager,{{},{},{},0,action==MenuEffect::ShowManager})==dock::Change::Changed)
                Update(next);
            break;
        case MenuEffect::Pin:{
            const auto path=PinPath(item->path);
            if(path&&dock::Pin(next,*path,pathKey)==dock::Change::Changed)Update(next);
            break;
        }
        case MenuEffect::Unpin:if(dock::Unpin(next,item->path,pathKey)==dock::Change::Changed)Update(next);break;
        case MenuEffect::Close:dock_sources::CloseProgram(item->path);[[fallthrough]];
        case MenuEffect::Refresh:SetTimer(helper,SettleTimer,600,nullptr);break;
        case MenuEffect::Settings:if(openSettings)openSettings();break;
        case MenuEffect::Ignore:break;
        }
    }
    void EntryMenu(const dock::Entry& entry, POINT point) {
        if (entry.collection) {
            const UINT command = Menu([&] { return LumeWidgetMenu::ShowLaunchpadCollection(launchpad.Handle(), point, true, OnDock(entry.collectionId)); });
            const auto action=session::lens_dock_group_command(session::MenuSource::Launcher,command,ready,stopped);
            if (action==session::Group::Pin) { auto next = prefs; if (dock::PinCollection(next, entry.collectionId, pathKey) == dock::Change::Changed) Update(next); }
            else if (action==session::Group::Unpin) {
                auto next = prefs;
                if(EditSession(next,pathKey,SessionEdit::UnpinGroup,{entry.collectionId})==dock::Change::Changed)Update(next);
            }
            if (action==session::Group::Rename) {
                launchpad.BeginRename(entry.collectionId, entry.name);
            } else if (action==session::Group::Delete) {
                DeleteCollection(entry.collectionId);
            }
            return;
        }
        const bool pinned = dock::IsPinned(prefs, entry.path, pathKey);
        const bool inCollection = !collectionId.empty();
        const UINT command = Menu([&] {
            // Every launchpad item can be removed: added items leave the list,
            // desktop items are hidden from the launchpad (the file stays).
            return LumeWidgetMenu::ShowDockItem(launchpad.Handle(), point, pinned, true, inCollection,
                false, false, false, false, true, false, false, !IsManagedShellLocationShortcut(entry.path));
        });
        auto next = prefs;
        const auto change=EditSession(next,pathKey,SessionEdit::FlatMenu,{collectionId,entry.path,
            command==RemoveAdded?dock_sources::DesktopPaths():std::vector<std::string>{},command});
        if (command == Reveal) { launchpad.Hide(); RevealPath(entry.path); return; }
        CommitLauncher(session::Edit::FlatMenu,change,std::move(next));
    }
    void OpenEntry(const dock::Entry& entry) {
        if (!entry.collection) {
            OpenOrganizerTarget(OrganizerWide(entry.path));
            return;
        }
        if (const auto* collection = dock::FindCollection(prefs, entry.collectionId)) {
            collectionId = entry.collectionId;
            launchpad.SetCollection(collectionId, collection->title);
        }
    }
    void BackCollection() {
        if (collectionId.empty()) return;
        collectionId.clear();
        launchpad.SetCollection("", "");
    }
    bool CommitLauncher(session::Edit op,dock::Change change,dock::Preferences&& next,const std::string& id={}) {
        const auto plan=session::lens_dock_launch_commit(op,change,collectionId==id);
        if(plan.action==session::Commit::Limit){error="limit";Changed(false);return false;}
        if(plan.action!=session::Commit::Apply)return false;
        const bool saved=Apply(std::move(next));
        Changed(saved);
        if(!saved&&!plan.refreshFailure)return false;
        if(plan.back)BackCollection();
        if(plan.rename){
            if(const auto* collection=dock::FindCollection(prefs,id))launchpad.SetCollection(id,collection->title);
        }
        launchpad.Refresh();
        if(plan.icons)UpdateIcons();
        return saved;
    }
    void CreateNewCollection(bool onDock = false) {
        auto next=prefs;
        const auto change=EditSession(next,pathKey,SessionEdit::CreateFirst,{{},{},{},GetTickCount64(),onDock});
        CommitLauncher(session::Edit::Create,change,std::move(next));
    }
    void DeleteCollection(const std::string& id) {
        auto next=prefs;
        const auto change=EditSession(next,pathKey,SessionEdit::DeleteAndRestore,{id});
        CommitLauncher(session::Edit::Delete,change,std::move(next),id);
    }
    void RenameCollectionEntry(const std::string& id, const std::string& title) {
        if(id.empty()||title.empty())return;
        auto next=prefs;
        const auto change=dock::RenameCollection(next,id,title);
        CommitLauncher(session::Edit::Rename,change,std::move(next),id);
    }
    void ArrangeLaunchpad(std::vector<std::string> order) {
        auto next=prefs;
        const auto change=EditSession(next,pathKey,SessionEdit::ArrangeLaunchpad,{collectionId,{},order});
        CommitLauncher(session::Edit::Arrange,change,std::move(next));
    }
    bool MoveIntoCollection(const dock::Entry& entry, const std::string& id) {
        if (entry.collection || id.empty()) return false;
        return DropIntoCollection({entry.path}, id);
    }
    bool RemoveCollectionMember(const dock::Entry& entry) {
        if (collectionId.empty()) return false;
        auto next = prefs;
        const auto change=dock::RemoveFromCollection(next,collectionId,entry.path,pathKey);
        return CommitLauncher(session::Edit::Member,change,std::move(next));
    }
    bool DropIntoCollection(const std::vector<std::string>& paths, const std::string& id) {
        auto next=prefs;
        const auto change=EditSession(next,pathKey,SessionEdit::DropInto,{id,lumePath,paths});
        return CommitLauncher(session::Edit::Drop,change,std::move(next));
    }
    bool DropPathsToLaunchpad(const std::vector<std::string>& paths) {
        auto next=prefs;
        const auto change=dock::Add(next,paths,pathKey);
        return CommitLauncher(session::Edit::Drop,change,std::move(next));
    }
    // A Lume, pinned, or running Dock icon dropped into the primary sequence.
    // DockWindow has already resolved both persisted slots from that preview.
    void Place(std::size_t index, std::size_t pinnedSlot, std::size_t lumePosition) {
        if (index >= items.size()) return;
        auto next = prefs;
        const auto placement=session::lens_dock_placement(items[index].kind,IsLumePath(items[index].path));
        if(placement==session::Placement::Ignore){Refresh(true);return;}
        if(placement!=session::Placement::Pin) {
            const bool reveal=placement==session::Placement::Reveal;
            const auto change=EditSession(next,pathKey,reveal?SessionEdit::RevealManager:SessionEdit::PlaceManager,
                {{},{},{},0,reveal?pinnedSlot:lumePosition});
            if(change==dock::Change::Changed)Update(next);else Refresh(true);
            return;
        }
        auto path = items[index].path;
        if (items[index].kind == dock::Kind::Running) {
            const auto program=pathKey(path);
            std::vector<std::string> keys;
            std::vector<session::PinInfo> pins;
            std::vector<std::size_t> indices;
            keys.reserve(items.size()*3);
            const auto normalized=[&](const std::string& value) {
                if (value.empty()) return dock::ffi::Text{};
                keys.push_back(pathKey(value));
                return dock::ffi::Bytes(keys.back());
            };
            for (std::size_t i=0;i<items.size();++i) {
                const auto& item=items[i];
                if (item.kind!=dock::Kind::Pinned) continue;
                pins.push_back({normalized(item.path),normalized(item.target),normalized(item.runningProgram),item.orderIndex});
                indices.push_back(i);
            }
            const auto pos=session::lens_dock_repin(dock::ffi::Bytes(program),dock::ffi::Span(pins),
                pinnedSlot,lumePosition,static_cast<std::size_t>(prefs.lumePosition));
            if (pos.existing<indices.size()) path=items[indices[pos.existing]].path;
            pinnedSlot=pos.pinned;
            lumePosition=pos.manager;
        }
        const auto pinnedPath = PinPath(path);
        if (!pinnedPath) { Refresh(true); return; }
        const auto change=EditSession(next,pathKey,SessionEdit::PlacePin,{{},*pinnedPath,{},lumePosition,pinnedSlot});
        if(change==dock::Change::Limit){error="limit";Changed(false);}
        if(change==dock::Change::Changed)Update(next);else Refresh(true);
    }
    // Files or folders dragged in from outside.
    bool DropPaths(const std::vector<std::string>& paths, std::size_t slot) {
        auto next = prefs;
        bool limited=false;
        const auto change=EditSession(next,pathKey,SessionEdit::DropPins,{{},{},paths,0,slot,{},&limited});
        if(limited){error="limit";Changed(false);}
        if(change!=dock::Change::Changed){Refresh(true);return false;}
        const bool saved = Apply(std::move(next));
        Changed(saved);
        return saved;
    }
    void Arrange(std::vector<std::string> order) {
        auto next = prefs;
        // An over-long arrangement keeps its first MaxOrder entries.
        if (dock::Arrange(next, std::move(order), pathKey) == dock::Change::Changed) Update(next);
    }
    void AddMenu(POINT point) {
        using session::Add;
        const auto first=Menu([&]{return LumeWidgetMenu::ShowLaunchpadAdd(launchpad.Handle(),point);});
        auto action=session::lens_dock_add_choice(first,false);
        if(action==Add::Create){CreateNewCollection();return;}
        if(action==Add::Choose){
            const auto choice=Menu([&]{return LumeWidgetMenu::ShowLaunchpadAddKind(launchpad.Handle(),point);});
            action=session::lens_dock_add_choice(choice,true);
        }
        if(action==Add::Cancel)return;
        const auto paths=Choose(launchpad.Handle(),action==Add::Folders);
        if(paths.empty())return;
        auto next=prefs;
        const auto change=dock::Add(next,paths,pathKey);
        CommitLauncher(session::Edit::AddMenu,change,std::move(next));
    }
    std::optional<std::wstring> HandlePage(ui::PageCommand command) {
        if (stopped || applying) return {};
        using ui::PageCommand;
        if (command == PageCommand::Ready) {
            if (!ready) {
                screens = ReadScreens();
                BindLegacyScreen();
            }
            return State();
        }
        if (command == PageCommand::DockSummonCaptureBegin || command == PageCommand::DockSummonCaptureEnd) {
            summonCapturing = command == PageCommand::DockSummonCaptureBegin;
            if (summonCapturing && prefs.summonMode == dock::SummonMode::Edge) EndSummon();
            UpdateSummonTriggers(true);
            return State();
        }
        auto next = prefs;
        const int numeric = static_cast<int>(command);
        if (command >= PageCommand::DockScreenFirst && command <= PageCommand::DockScreenLast) {
            next.screen = numeric - static_cast<int>(PageCommand::DockScreenFirst);
            auto inventory = ReadScreens();
            if (!session::lens_dock_screen_choice(dock::ffi::Span(session::Inventory(screens)),
                    dock::ffi::Span(session::Inventory(inventory)),next.screen)) {
                if (ready) Refresh(true);
                else screens = std::move(inventory);
                error = "screen";
                return State(true, false);
            }
            next.screenIdentity=next.screen?OrganizerUtf8(inventory[next.screen-1].identity):std::string{};
            const bool saved = Apply(next); return State(saved, saved);
        }
        // Table order matches preferences::session::update. Unrelated PageCommand
        // values can move without changing the Rust identifiers.
        static constexpr std::array controls{
            PageCommand::DockEnable, PageCommand::DockDisable, PageCommand::DockLiquidGlass,
            PageCommand::DockFrostedGlass, PageCommand::DockAcrylic, PageCommand::DockNoMaterial,
            PageCommand::DockReflectionOn, PageCommand::DockReflectionOff, PageCommand::DockAnimationOn,
            PageCommand::DockAnimationOff, PageCommand::DockAnimateRestoreOn, PageCommand::DockAnimateRestoreOff,
            PageCommand::DockAnimateLaunchOn, PageCommand::DockAnimateLaunchOff, PageCommand::DockAnimateCloseOn,
            PageCommand::DockAnimateCloseOff, PageCommand::DockRunningIcons, PageCommand::DockRunningPreviews,
            PageCommand::DockShowRunningOn, PageCommand::DockShowRunningOff, PageCommand::DockSystemTrayOn,
            PageCommand::DockSystemTrayOff, PageCommand::DockNotificationAreaOn, PageCommand::DockNotificationAreaOff,
            PageCommand::DockSummonEnable, PageCommand::DockSummonDisable, PageCommand::DockSummonShortcutMode,
            PageCommand::DockSummonEdgeMode, PageCommand::DockPositionModeCenter, PageCommand::DockPositionModeLeft,
            PageCommand::DockPositionModeRight, PageCommand::DockEdgeBottom, PageCommand::DockEdgeTop,
            PageCommand::DockEdgeLeft, PageCommand::DockEdgeRight, PageCommand::DockLaunchpadEnable,
            PageCommand::DockLaunchpadDisable, PageCommand::DockStartMenuOn, PageCommand::DockStartMenuOff,
            PageCommand::DockReset};
        static constexpr std::array ranges{
            std::pair{PageCommand::DockAnimationDurationFirst,PageCommand::DockAnimationDurationLast},
            std::pair{PageCommand::DockSummonShortcutFirst,PageCommand::DockSummonShortcutLast},
            std::pair{PageCommand::DockLaunchpadScaleFirst,PageCommand::DockLaunchpadScaleLast},
            std::pair{PageCommand::DockLaunchpadIconScaleFirst,PageCommand::DockLaunchpadIconScaleLast},
            std::pair{PageCommand::DockPositionOffsetFirst,PageCommand::DockPositionOffsetLast},
            std::pair{PageCommand::DockReflectionRatioFirst,PageCommand::DockReflectionRatioLast},
            std::pair{PageCommand::DockReflectionTransparencyFirst,PageCommand::DockReflectionTransparencyLast},
            std::pair{PageCommand::DockIconScaleFirst,PageCommand::DockIconScaleLast},
            std::pair{PageCommand::DockPositionFirst,PageCommand::DockPositionLast},
            std::pair{PageCommand::DockBottomOffsetFirst,PageCommand::DockBottomOffsetLast},
            std::pair{PageCommand::DockIconSpacingFirst,PageCommand::DockIconSpacingLast}};
        static_assert(controls.size()==40 && ranges.size()==11);
        const auto found=std::find(controls.begin(),controls.end(),command);
        std::size_t code=static_cast<std::size_t>(found-controls.begin()),argument=0;
        if (found==controls.end()) {
            const auto range=std::find_if(ranges.begin(),ranges.end(),[&](auto r){return command>=r.first&&command<=r.second;});
            if (range==ranges.end()) return {};
            code+=static_cast<std::size_t>(range-ranges.begin());
            argument=static_cast<std::size_t>(numeric-static_cast<int>(range->first));
        }
        if (!dock::ffi::UpdateSettings(next,code,argument)) return {};
        const bool saved = Apply(next);
        return State(saved, saved);
    }
    void Shutdown() {
        if (stopped) return;
        stopped = true;
        taskbarMiddle.Stop();
        CancelRestore();
        FinishMotion();
        animation.Stop();
        ready = false;
        launchpad.Stop();
        collectionPopup.Stop();
        StopDocks();
        DestroyHelper();
    }
};

DockSession::DockSession(HINSTANCE instance, DockSessionOptions options, Notify notify, std::function<void()> openManager,
                         std::function<void()> openSettings, std::function<bool()> managerVisible, settings::IFileStore* files)
    : impl_(std::make_unique<Impl>(instance, std::move(options), std::move(notify), std::move(openManager),
                                   std::move(openSettings), std::move(managerVisible), files)) {}
DockSession::~DockSession() = default;
bool DockSession::Restore() { return impl_->Restore(); }
bool DockSession::MiddleEnabled() const { return !impl_->stopped && impl_->middleClose && impl_->taskbarMiddle.Running(); }
std::wstring DockSession::MiddleState(bool saved) const {
    return impl_->MiddleState(saved?0u:2u);
}
std::optional<std::wstring> DockSession::HandleMiddleCommand(std::wstring_view message) {
    if (impl_->stopped || message.size()>320 || message.find(L"\"middleClose\"")==std::wstring_view::npos) return {};
    const auto raw=OrganizerUtf8(std::wstring(message));
    const auto action=dock::ffi::lens_dock_middle_message(dock::ffi::Bytes(raw));
    if (action<0) return {};
    Impl::Storage storage{*impl_};
    const dock::ffi::Files ops{&storage,Impl::Storage::Access};
    const auto failure=session::lens_dock_middle_apply(&ops,impl_->middleClose,action==1,
        impl_->options.verification,!impl_->options.preferencesPath.empty());
    if (!failure) impl_->middleClose=action==1;
    return impl_->MiddleState(failure);
}
void DockSession::SetMaterialSelectionHandler(MaterialSelectionHandler handler) { impl_->materialSelection=std::move(handler); }
std::optional<std::wstring> DockSession::HandlePage(ui::PageCommand command) { return impl_->HandlePage(command); }
std::wstring DockSession::State() const { return impl_->State(); }
bool DockSession::Running() const { return impl_->Running(); }
HWND DockSession::Handle() const { return impl_->ActiveDock().Handle(); }
void DockSession::SetGameIdle(bool idle) { impl_->SetGameIdle(idle); }
void DockSession::Refresh() { impl_->Refresh(); }
void DockSession::InvalidateTrayCache() noexcept { impl_->ReleaseOverflow(true); }
void DockSession::DisableTrayCache() noexcept {
    impl_->ReleaseOverflow(true);
    impl_->trayPanel.DisableCache();
}
bool DockSession::ToggleLaunchpad() { return impl_->ToggleLaunchpad(); }
const dock::Preferences& DockSession::Snapshot() const { return impl_->prefs; }
void DockSession::Shutdown() { impl_->Shutdown(); }
}  // namespace lume::shell
