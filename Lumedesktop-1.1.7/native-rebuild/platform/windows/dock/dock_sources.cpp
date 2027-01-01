#include "core/dock/dock_ffi.h"
#include "platform/windows/dock/dock_sources.h"
#include "platform/windows/dock/dock_animation_targets.h"
#include "platform/windows/lume_window_ids.h"
#include "platform/windows/organizer/organizer_drop_target.h"
#include "platform/windows/organizer/organizer_text.h"
#include "platform/windows/shell_location.h"
#include "platform/windows/windows_settings.h"
#include <shellapi.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <propkey.h>
#include <exdisp.h>
#include <shldisp.h>
#include <wrl/client.h>
#include <algorithm>
#include <cstdint>
#include <filesystem>
#include <map>

namespace lume::platform::windows::dock_sources {
namespace {
std::wstring KnownFolder(REFKNOWNFOLDERID id) {
    PWSTR raw = nullptr;
    std::wstring result;
    if (SUCCEEDED(SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, nullptr, &raw)) && raw) result = raw;
    CoTaskMemFree(raw);
    return result;
}
bool EndsWithLnk(const std::wstring& path) {
    return path.size() > 4 && _wcsicmp(path.c_str() + path.size() - 4, L".lnk") == 0;
}
std::wstring ImagePath(DWORD pid) {
    HANDLE process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
    if (!process) return {};
    std::wstring path(32768, L'\0');
    DWORD size = static_cast<DWORD>(path.size());
    const bool ok = QueryFullProcessImageNameW(process, 0, path.data(), &size) != FALSE;
    CloseHandle(process);
    if (!ok) return {};
    path.resize(size);
    return path;
}
std::wstring HostedSettings(HWND frame, DWORD hostPid) {
    if (WindowsSettingsImage().empty()) return {};
    // A minimized Settings frame retains its AppUserModelID even when Windows
    // detaches the CoreWindow and suspends the app.
    Microsoft::WRL::ComPtr<IPropertyStore> properties;
    if (SUCCEEDED(SHGetPropertyStoreForWindow(frame, IID_PPV_ARGS(&properties)))) {
        PROPVARIANT id{};
        const bool settings = SUCCEEDED(properties->GetValue(PKEY_AppUserModel_ID, &id)) &&
            id.vt == VT_LPWSTR && id.pwszVal && _wcsicmp(id.pwszVal, WindowsSettingsAppId) == 0;
        PropVariantClear(&id);
        if (settings) return WindowsSettingsImage();
    }
    struct Search { DWORD host; bool found = false; } search{hostPid};
    EnumChildWindows(frame, [](HWND child, LPARAM data) -> BOOL {
        auto& result = *reinterpret_cast<Search*>(data);
        DWORD pid = 0;
        GetWindowThreadProcessId(child, &pid);
        if (!pid || pid == result.host || _wcsicmp(ImagePath(pid).c_str(), WindowsSettingsImage().c_str()) != 0) return TRUE;
        result.found = true;
        return FALSE;
    }, reinterpret_cast<LPARAM>(&search));
    return search.found ? WindowsSettingsImage() : std::wstring{};
}
std::wstring Description(const std::wstring& path) {
    DWORD ignored = 0;
    const DWORD size = GetFileVersionInfoSizeW(path.c_str(), &ignored);
    if (!size) return {};
    std::vector<unsigned char> data(size);
    if (!GetFileVersionInfoW(path.c_str(), 0, size, data.data())) return {};
    struct Translation { WORD language, codePage; }* translations = nullptr;
    UINT bytes = 0;
    if (!VerQueryValueW(data.data(), L"\\VarFileInfo\\Translation", reinterpret_cast<void**>(&translations), &bytes) ||
        bytes < sizeof(Translation)) return {};
    for (const auto* field : {L"FileDescription", L"ProductName"}) {
        wchar_t query[96]{};
        swprintf_s(query, L"\\StringFileInfo\\%04x%04x\\%s", translations[0].language, translations[0].codePage, field);
        wchar_t* value = nullptr;
        UINT length = 0;
        if (VerQueryValueW(data.data(), query, reinterpret_cast<void**>(&value), &length) && value && length > 1)
            return std::wstring(value, wcsnlen(value, length));
    }
    return {};
}
struct Identity {std::uint64_t handle;DWORD pid,thread;};
struct Candidate {dock::ffi::Text key;Identity window;};
enum class Command : unsigned {Focus,Toggle,Cycle,CloseOne,CloseAll};
static_assert(sizeof(Identity)==16 && sizeof(Candidate)==32);
enum class RecycleOp : unsigned {OpenBin,Check,CheckShortcut,Recycle};
using WideView=dock::ffi::View<wchar_t>;
using Text=dock::ffi::Text;
extern "C" {
    void lens_dock_desktop_paths(dock::ffi::View<WideView>,void*,bool(*)(void*,Text)) noexcept;
    bool lens_dock_recycle_sources(dock::ffi::View<Text>,bool,void*,bool(*)(void*,RecycleOp,Text)) noexcept;
    Identity lens_dock_task_window(std::uint64_t,const wchar_t*) noexcept;
    bool lens_dock_control(Command,std::uint64_t,dock::ffi::View<Candidate>,dock::ffi::Text,UINT) noexcept;
}
using Microsoft::WRL::ComPtr;
struct Window { HWND handle; std::string key, target, name; bool explorer; Identity identity; };

void ResolveExplorerLocations(std::vector<Window>& windows) {
    std::map<HWND, Window*> explorer;
    for (auto& window : windows)
        if (window.explorer) explorer.emplace(window.handle, &window);
    if (explorer.empty()) return;
    ComPtr<IShellWindows> shell;
    if (FAILED(CoCreateInstance(CLSID_ShellWindows, nullptr, CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER,
                               IID_PPV_ARGS(&shell)))) return;
    long count = 0;
    if (FAILED(shell->get_Count(&count))) return;
    std::map<HWND, std::pair<const wchar_t*, std::string>> locations;
    for (long index = 0; index < count; ++index) {
        VARIANT item{};
        item.vt = VT_I4;
        item.lVal = index;
        ComPtr<IDispatch> entry;
        ComPtr<IWebBrowserApp> browser;
        SHANDLE_PTR handle = 0;
        if (shell->Item(item, &entry) != S_OK || !entry || FAILED(entry.As(&browser)) ||
            FAILED(browser->get_HWND(&handle))) continue;
        const HWND frame = GetAncestor(reinterpret_cast<HWND>(handle), GA_ROOT);
        const auto found = explorer.find(frame);
        if (found == explorer.end()) continue;
        ComPtr<IServiceProvider> services;
        ComPtr<IShellBrowser> shellBrowser;
        HWND tab = nullptr;
        if (SUCCEEDED(entry.As(&services)) &&
            SUCCEEDED(services->QueryService(SID_STopLevelBrowser, IID_PPV_ARGS(&shellBrowser))) &&
            SUCCEEDED(shellBrowser->GetWindow(&tab)) && tab && !IsWindowVisible(tab)) continue;
        auto [candidate, unique] = locations.try_emplace(frame);
        if (!unique) {
            candidate->second = {};
            continue;
        }
        ComPtr<IDispatch> document;
        ComPtr<IShellFolderViewDual> view;
        ComPtr<Folder> folder;
        ComPtr<Folder2> folderDetails;
        ComPtr<FolderItem> location;
        if (FAILED(browser->get_Document(&document)) || !document || FAILED(document.As(&view)) ||
            FAILED(view->get_Folder(&folder)) || !folder || FAILED(folder.As(&folderDetails)) ||
            FAILED(folderDetails->get_Self(&location)) || !location) continue;
        BSTR path = nullptr;
        location->get_Path(&path);
        const auto* system = path ? DockShellLocation(path) : nullptr;
        SysFreeString(path);
        if (!system) continue;
        BSTR name = nullptr;
        location->get_Name(&name);
        candidate->second = {system, name ? OrganizerUtf8(name) : std::string{}};
        SysFreeString(name);
    }
    for (auto& [frame, location] : locations) {
        if (!location.first || location.second.empty()) continue;
        auto& window = *explorer.at(frame);
        window.target = OrganizerUtf8(location.first);
        window.key = PathKey(window.target);
        window.name = std::move(location.second);
    }
}

std::vector<Window> Windows() {
    std::vector<Window> windows;
    std::map<DWORD, std::wstring> images;
    std::pair<std::vector<Window>*, std::map<DWORD, std::wstring>*> context{&windows, &images};
    EnumWindows([](HWND window, LPARAM data) -> BOOL {
        auto& state = *reinterpret_cast<std::pair<std::vector<Window>*, std::map<DWORD, std::wstring>*>*>(data);
        const auto identity = lens_dock_task_window(reinterpret_cast<std::uint64_t>(window),window_ids::AnimationOwnerProperty);
        if (!identity.pid) return TRUE;
        const auto pid=identity.pid;
        auto found = state.second->find(pid);
        if (found == state.second->end()) found = state.second->emplace(pid, ImagePath(pid)).first;
        const auto& process = found->second;
        const bool hosted = _wcsicmp(std::filesystem::path(process).filename().c_str(), L"ApplicationFrameHost.exe") == 0;
        const auto image = hosted ? HostedSettings(window, pid) : process;
        if (image.empty()) return TRUE;
        const auto normalized = organizer::NormalizeLocalPath(OrganizerUtf8(image));
        if (!normalized) return TRUE;
        const bool explorer = _wcsicmp(std::filesystem::path(image).filename().c_str(), L"explorer.exe") == 0;
        wchar_t name[64]{};
        if (explorer) GetClassNameW(window, name, ARRAYSIZE(name));
        state.first->push_back({window, PathKey(*normalized), *normalized, {},
                                explorer && (wcscmp(name, L"CabinetWClass") == 0 || wcscmp(name, L"ExploreWClass") == 0),identity});
        return TRUE;
    }, reinterpret_cast<LPARAM>(&context));
    ResolveExplorerLocations(windows);
    return windows;
}
}  // namespace

std::string PathKey(std::string_view path) { return OrganizerPathKey(path); }
std::string SearchKey(std::string_view text) { return OrganizerSearchKey(text); }
bool IsWindowsSettings(const std::string& path) {
    return !WindowsSettingsImage().empty() && _wcsicmp(OrganizerWide(path).c_str(), WindowsSettingsImage().c_str()) == 0;
}

std::vector<std::string> DesktopPaths() {
    std::vector<std::string> paths;
    const auto user=KnownFolder(FOLDERID_Desktop),shared=KnownFolder(FOLDERID_PublicDesktop);
    const WideView roots[]={{user.data(),user.size()},{shared.data(),shared.size()}};
    lens_dock_desktop_paths({roots,2},&paths,[](void* raw,Text path) noexcept {
        try {
            static_cast<std::vector<std::string>*>(raw)->emplace_back(path.data,path.len);
            return true;
        } catch(...) {return false;}
    });
    return paths;
}

std::string ShortcutTarget(const std::string& path) {
    const auto wide = OrganizerWide(path);
    if (!EndsWithLnk(wide)) return path;
    IShellLinkW* link = nullptr;
    std::string result = path;
    if (SUCCEEDED(CoCreateInstance(CLSID_ShellLink, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&link)))) {
        IPersistFile* file = nullptr;
        if (SUCCEEDED(link->QueryInterface(IID_PPV_ARGS(&file)))) {
            wchar_t target[MAX_PATH * 4]{};
            const bool loaded = SUCCEEDED(file->Load(wide.c_str(), STGM_READ));
            if (loaded && SUCCEEDED(link->GetPath(target, ARRAYSIZE(target), nullptr, 0)) && target[0]) {
                if (const auto normalized = organizer::NormalizeLocalPath(OrganizerUtf8(target))) result = *normalized;
            } else if (loaded) {
                PIDLIST_ABSOLUTE id = nullptr;
                if (SUCCEEDED(link->GetIDList(&id)) && id) {
                    PWSTR parsing = nullptr;
                    if (SUCCEEDED(SHGetNameFromIDList(id, SIGDN_DESKTOPABSOLUTEPARSING, &parsing)) && parsing)
                        if (const auto* location = DockShellLocation(parsing)) result = OrganizerUtf8(location);
                    CoTaskMemFree(parsing);
                }
                CoTaskMemFree(id);
            }
            file->Release();
        }
        link->Release();
    }
    return result;
}

namespace {
dock::ffi::Plan WindowPlan(const std::vector<Window>& windows, bool grouped, const std::string& executable = {}) {
    std::vector<dock::ffi::Window> input;
    input.reserve(windows.size());
    for (const auto& window : windows)
        input.push_back({dock::ffi::Bytes(window.key),reinterpret_cast<std::uint64_t>(window.handle)});
    return dock::ffi::lens_dock_windows(dock::ffi::Span(input), dock::ffi::Bytes(PathKey(executable)), grouped, executable.empty());
}
std::string DisplayName(const Window& window) {
    if (!window.name.empty()) return window.name;
    // Keep the expensive file version lookups cached between refreshes.
    static std::map<std::string,std::wstring> descriptions;
    auto cached = descriptions.find(window.target);
    if (cached == descriptions.end()) {
        if (descriptions.size() > 512) descriptions.clear();
        cached = descriptions.emplace(window.target, Description(OrganizerWide(window.target))).first;
    }
    return cached->second.empty() ? dock::EntryName(window.target) : OrganizerUtf8(cached->second);
}
}
std::vector<dock::RunningApp> RunningApps() {
    const auto windows = Windows();
    const dock::ffi::Rows plan(WindowPlan(windows,true));
    std::vector<dock::RunningApp> apps;
    apps.reserve(plan.size());
    for (const auto& row : plan) {
        const auto& window = windows[row.source];
        const auto handle = reinterpret_cast<std::uint64_t>(window.handle);
        if (row.active) apps.push_back({window.target, DisplayName(window), false, handle, {handle}});
        else apps.back().windows.push_back(handle);
    }
    return apps;
}

std::vector<dock::ProgramWindow> ProgramWindowsFor(const std::string& executable) {
    const auto windows = Windows();
    const dock::ffi::Rows plan(WindowPlan(windows,false,executable));
    std::vector<dock::ProgramWindow> result;
    result.reserve(plan.size());
    for (const auto& row : plan) {
        const auto& window = windows[row.source];
        wchar_t title[256]{};
        GetWindowTextW(window.handle, title, 256);
        result.push_back({window.target,OrganizerUtf8(title),reinterpret_cast<std::uint64_t>(window.handle),
                          IsIconic(window.handle) != FALSE});
    }
    return result;
}
std::vector<dock::ProgramWindow> ProgramWindows() { return ProgramWindowsFor({}); }

namespace {
bool ControlProgram(Command action,const std::string& executable,std::uint64_t handle,bool animate) {
    const auto key=PathKey(executable);
    if(key.empty())return false;
    // Resolve the same app and its Shell locations again at release. Rust
    // copies identities before dispatching any calls that can reenter the UI.
    const auto windows=Windows();
    std::vector<Candidate> rows;
    rows.reserve(windows.size());
    for(const auto& w:windows)rows.push_back({dock::ffi::Bytes(w.key),w.identity});
    return lens_dock_control(action,handle,dock::ffi::Span(rows),dock::ffi::Bytes(key),
        animate?dock_animation::ActivatedMessage():0);
}
}
bool FocusWindow(std::uint64_t handle) {
    return lens_dock_control(Command::Focus,handle,{},{},0);
}
bool ActivateWindow(std::uint64_t handle, bool animateActivation) {
    return lens_dock_control(Command::Toggle,handle,{},{},animateActivation?dock_animation::ActivatedMessage():0);
}
bool ActivateProgram(const std::string& executable, bool animateActivation) {
    return ControlProgram(Command::Cycle,executable,0,animateActivation);
}
bool CloseProgram(const std::string& executable) {
    return ControlProgram(Command::CloseAll,executable,0,false);
}
bool CloseOneWindow(const std::string& executable, std::uint64_t exactHandle) {
    return ControlProgram(Command::CloseOne,executable,exactHandle,false);
}

bool IsRecycleBin(const std::string& path) {
    const auto wide = OrganizerWide(path);
    if (wide == RecycleBinLocation) return true;
    PIDLIST_ABSOLUTE recycle = nullptr;
    if (FAILED(SHGetKnownFolderIDList(FOLDERID_RecycleBinFolder, 0, nullptr, &recycle)) || !recycle) return false;
    PIDLIST_ABSOLUTE target = nullptr;
    if (EndsWithLnk(wide)) {
        IShellLinkW* link = nullptr;
        if (SUCCEEDED(CoCreateInstance(CLSID_ShellLink, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&link)))) {
            IPersistFile* file = nullptr;
            if (SUCCEEDED(link->QueryInterface(IID_PPV_ARGS(&file)))) {
                if (SUCCEEDED(file->Load(wide.c_str(), STGM_READ))) link->GetIDList(&target);
                file->Release();
            }
            link->Release();
        }
    }
    const bool same = target && ILIsEqual(target, recycle);
    CoTaskMemFree(target);
    CoTaskMemFree(recycle);
    return same;
}

namespace {
struct RecycleRequest {
    ComPtr<IShellItem> bin;
    std::vector<std::string> moved;
    static bool Handle(void* raw,RecycleOp action,Text sourcePath) noexcept {
        auto& req=*static_cast<RecycleRequest*>(raw);
        if(action==RecycleOp::OpenBin)
            return SUCCEEDED(SHGetKnownFolderItem(FOLDERID_RecycleBinFolder,KF_FLAG_DEFAULT,nullptr,IID_PPV_ARGS(&req.bin))) && req.bin;
        try {
            std::string path(sourcePath.data,sourcePath.len);
            if(action==RecycleOp::Check)return !IsWindowsSettings(path);
            if(action==RecycleOp::CheckShortcut)
                return !IsWindowsSettings(path) && !IsManagedShellLocationShortcut(path) &&
                    !IsRecycleBin(path) && !DockShellLocation(OrganizerWide(ShortcutTarget(path)));
            if(action!=RecycleOp::Recycle || !req.bin)return false;
            ComPtr<IShellItem> source,parent,destination;
            ComPtr<ITransferSource> transfer;
            SFGAOF attributes=0;
            if(FAILED(SHCreateItemFromParsingName(OrganizerWide(path).c_str(),nullptr,IID_PPV_ARGS(&source))) ||
               FAILED(source->GetAttributes(SFGAO_FILESYSTEM,&attributes)) || !(attributes&SFGAO_FILESYSTEM) ||
               FAILED(source->GetParent(&parent)) ||
               FAILED(parent->BindToHandler(nullptr,BHID_Transfer,IID_PPV_ARGS(&transfer))))return false;
            // No deletion fallback on providers that cannot recycle.
            if(FAILED(transfer->RecycleItem(source.Get(),req.bin.Get(),TSF_NORMAL,&destination))||!destination)return false;
            req.moved.push_back(std::move(path));
            return true;
        } catch(...) {return false;}
    }
};
}
bool CanRecycle(const std::string& path) {
    const auto item=dock::ffi::Bytes(path);
    RecycleRequest request;
    return lens_dock_recycle_sources({&item,1},true,&request,RecycleRequest::Handle);
}

std::vector<std::string> Recycle(HWND /*owner*/, const std::vector<std::string>& paths) {
    std::vector<Text> rows;
    rows.reserve(paths.size());
    for(const auto& path:paths)rows.push_back(dock::ffi::Bytes(path));
    RecycleRequest request;
    request.moved.reserve(paths.size());
    lens_dock_recycle_sources(dock::ffi::Span(rows),false,&request,RecycleRequest::Handle);
    return std::move(request.moved);
}

ULONG WatchDesktop(HWND window, UINT message) {
    PIDLIST_ABSOLUTE user = nullptr, common = nullptr;
    SHGetKnownFolderIDList(FOLDERID_Desktop, 0, nullptr, &user);
    SHGetKnownFolderIDList(FOLDERID_PublicDesktop, 0, nullptr, &common);
    SHChangeNotifyEntry entries[2]{{user, FALSE}, {common, FALSE}};
    const int count = user && common ? 2 : 1;
    if (!user) entries[0] = entries[1];
    ULONG registration = 0;
    if (user || common)
        registration = SHChangeNotifyRegister(window, SHCNRF_ShellLevel | SHCNRF_InterruptLevel,
            SHCNE_CREATE | SHCNE_DELETE | SHCNE_MKDIR | SHCNE_RMDIR | SHCNE_RENAMEITEM | SHCNE_RENAMEFOLDER |
                SHCNE_UPDATEDIR | SHCNE_ATTRIBUTES, message, count, entries);
    CoTaskMemFree(user);
    CoTaskMemFree(common);
    return registration;
}

void StopWatching(ULONG registration) {
    if (registration) SHChangeNotifyDeregister(registration);
}
}  // namespace lume::platform::windows::dock_sources
