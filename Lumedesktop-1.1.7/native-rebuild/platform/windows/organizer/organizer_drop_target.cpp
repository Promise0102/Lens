#include "platform/windows/organizer/organizer_drop_target.h"
#include "core/organizer/organizer_ffi.h"
#include "platform/windows/lume_window_ids.h"
#include <ole2.h>
#include <shellapi.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <atomic>
#include <cstring>
#include <limits>
#include <utility>

namespace lume::platform::windows {
namespace {
constexpr std::size_t kMaxPath = 32767;
// Bound external drag memory, not the number of ordinary file references.
constexpr std::size_t kMaxPayload = 64 * 1024 * 1024;

struct Medium final {
    STGMEDIUM value{};
    ~Medium() { if (value.tymed != TYMED_NULL || value.pUnkForRelease) ReleaseStgMedium(&value); }
};

struct GlobalLockGuard final {
    explicit GlobalLockGuard(HGLOBAL handle) : memory(handle), data(GlobalLock(handle)) {}
    ~GlobalLockGuard() { if (data) GlobalUnlock(memory); }
    HGLOBAL memory;
    void* data;
};

using FileBytes=organizer::ffi::View<unsigned char>;
constexpr std::size_t EntryOverhead=1+3*sizeof(std::string)+2*sizeof(void*);
static_assert(sizeof(DROPFILES)==20&&offsetof(DROPFILES,fWide)==16&&sizeof(wchar_t)==2);
static_assert(DROPEFFECT_LINK==4&&DROPEFFECT_COPY==1);
extern "C" {
bool lens_organizer_cida(FileBytes,std::size_t) noexcept;
std::size_t lens_organizer_hdrop(FileBytes,void*,bool(*)(void*,FileBytes,bool) noexcept) noexcept;
DWORD lens_organizer_effect(DWORD) noexcept;
}

struct PathMemoryBudget final {
    bool Add(std::size_t bytes) {
        // Include the terminator, allocator bookkeeping, and vector storage
        // while growing (old, new, and spare string slots).
        constexpr std::size_t overhead=EntryOverhead;
        if (bytes > kMaxPayload - used || overhead > kMaxPayload - used - bytes) return false;
        used += bytes + overhead;
        return true;
    }
    std::size_t used = 0;
};

class ShellIdListData final : public IDataObject {
public:
    ShellIdListData(CLIPFORMAT format, std::vector<unsigned char> bytes)
        : format_(format), bytes_(std::move(bytes)) {}
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void** out) override {
        if (!out) return E_POINTER;
        *out = nullptr;
        if (iid != IID_IUnknown && iid != IID_IDataObject) return E_NOINTERFACE;
        *out = static_cast<IDataObject*>(this); AddRef(); return S_OK;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return ++references_; }
    ULONG STDMETHODCALLTYPE Release() override {
        const auto remaining = --references_;
        if (!remaining) delete this;
        return remaining;
    }
    HRESULT STDMETHODCALLTYPE QueryGetData(FORMATETC* format) override {
        return format && format->cfFormat == format_ && !format->ptd &&
            format->dwAspect == DVASPECT_CONTENT && format->lindex == -1 &&
            (format->tymed & TYMED_HGLOBAL) ? S_OK : DV_E_FORMATETC;
    }
    HRESULT STDMETHODCALLTYPE GetData(FORMATETC* format, STGMEDIUM* medium) override {
        if (!medium) return E_POINTER;
        *medium = {};
        if (QueryGetData(format) != S_OK) return DV_E_FORMATETC;
        const auto memory = GlobalAlloc(GMEM_MOVEABLE, bytes_.size());
        if (!memory) return E_OUTOFMEMORY;
        {
            GlobalLockGuard locked(memory);
            if (!locked.data) { GlobalFree(memory); return E_OUTOFMEMORY; }
            std::memcpy(locked.data, bytes_.data(), bytes_.size());
        }
        medium->tymed = TYMED_HGLOBAL;
        medium->hGlobal = memory;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetDataHere(FORMATETC*, STGMEDIUM*) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE GetCanonicalFormatEtc(FORMATETC*, FORMATETC*) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE SetData(FORMATETC*, STGMEDIUM*, BOOL) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE EnumFormatEtc(DWORD, IEnumFORMATETC**) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE DAdvise(FORMATETC*, DWORD, IAdviseSink*, DWORD*) override { return OLE_E_ADVISENOTSUPPORTED; }
    HRESULT STDMETHODCALLTYPE DUnadvise(DWORD) override { return OLE_E_ADVISENOTSUPPORTED; }
    HRESULT STDMETHODCALLTYPE EnumDAdvise(IEnumSTATDATA**) override { return OLE_E_ADVISENOTSUPPORTED; }
private:
    ~ShellIdListData() = default;
    std::atomic<ULONG> references_{1};
    CLIPFORMAT format_;
    const std::vector<unsigned char> bytes_;
};

struct ShellShortcut final {
    ~ShellShortcut() { CoTaskMemFree(id); }
    bool Resolve(const std::wstring& parsingName);
    bool Resolve(IShellItem* item);
    bool PrepareFile();
    bool Save() const;
    PIDLIST_ABSOLUTE id = nullptr;
    std::wstring folder, file;
};

bool ClientPixels(HWND window, POINTL screen, POINT& result) noexcept {
    // 取客户区原点的物理屏幕位置后相减，避免不感知 DPI 的窗口坐标往返舍入。
    const auto previous = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    if (!previous) return false;
    POINT origin{};
    const bool converted = ClientToScreen(window, &origin) != FALSE;
    SetThreadDpiAwarenessContext(previous);
    const auto x = static_cast<long long>(screen.x) - origin.x;
    const auto y = static_cast<long long>(screen.y) - origin.y;
    if (!converted || x < (std::numeric_limits<LONG>::min)() || x > (std::numeric_limits<LONG>::max)() ||
        y < (std::numeric_limits<LONG>::min)() || y > (std::numeric_limits<LONG>::max)()) return false;
    result = {static_cast<LONG>(x), static_cast<LONG>(y)};
    return true;
}

bool Utf8Path(const wchar_t* path, std::size_t length, std::vector<std::string>* paths,
              PathMemoryBudget* budget = nullptr) {
    if (!length || length > kMaxPath) return false;
    const int units = static_cast<int>(length);
    const int bytes = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, path, units,
        nullptr, 0, nullptr, nullptr);
    if (!bytes || (budget && !budget->Add(static_cast<std::size_t>(bytes)))) return false;
    if (paths) {
        std::string text(static_cast<std::size_t>(bytes), '\0');
        if (WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, path, units,
            text.data(), bytes, nullptr, nullptr) != bytes) return false;
        paths->push_back(std::move(text));
    }
    return true;
}

bool Utf8Path(const char* path, std::size_t length, std::vector<std::string>* paths,
              PathMemoryBudget* budget = nullptr) {
    if (!length || length > kMaxPath * sizeof(wchar_t)) return false;
    const int bytes = static_cast<int>(length);
    const int units = MultiByteToWideChar(CP_ACP, MB_ERR_INVALID_CHARS, path, bytes, nullptr, 0);
    if (units <= 0 || static_cast<std::size_t>(units) > kMaxPath) return false;
    std::wstring wide(static_cast<std::size_t>(units), L'\0');
    if (MultiByteToWideChar(CP_ACP, MB_ERR_INVALID_CHARS, path, bytes, wide.data(), units) != units)
        return false;
    return Utf8Path(wide.data(), wide.size(), paths, budget);
}

struct PathReceiver {
    std::vector<std::string>* paths;
    PathMemoryBudget budget;
    static bool Receive(void* context,FileBytes data,bool wide) noexcept {
        auto& self=*static_cast<PathReceiver*>(context);
        try {
            if(wide)return Utf8Path(reinterpret_cast<const wchar_t*>(data.data),data.len/sizeof(wchar_t),
                self.paths,&self.budget);
            return Utf8Path(reinterpret_cast<const char*>(data.data),data.len,self.paths,&self.budget);
        }catch(...){return false;}
    }
};

bool ReadShellPayload(IDataObject* data, std::size_t& count, std::vector<std::string>* paths,
                      bool locations, bool* hasShellLocations) {
    FORMATETC format{static_cast<CLIPFORMAT>(RegisterClipboardFormatW(CFSTR_SHELLIDLIST)), nullptr,
                      DVASPECT_CONTENT, -1, TYMED_HGLOBAL};
    if (!format.cfFormat || data->QueryGetData(&format) != S_OK) return false;
    std::vector<unsigned char> bytes;
    {
        Medium medium;
        if (FAILED(data->GetData(&format, &medium.value)) || medium.value.tymed != TYMED_HGLOBAL ||
            !medium.value.hGlobal) return false;
        const auto payloadBytes = GlobalSize(medium.value.hGlobal);
        if (payloadBytes < sizeof(CIDA) || payloadBytes > kMaxPayload) return false;
        GlobalLockGuard locked(medium.value.hGlobal);
        if (!locked.data) return false;
        const auto* begin = static_cast<const unsigned char*>(locked.data);
        bytes.assign(begin, begin + payloadBytes);
    }
    if (!lens_organizer_cida(organizer::ffi::Span(bytes),EntryOverhead)) return false;
    const auto payloadBytes = bytes.size();
    // Shell may call GetData again. Give it only the validated, owned snapshot,
    // never the external provider that could return a different second block.
    const std::shared_ptr<IDataObject> snapshot(new ShellIdListData(format.cfFormat, std::move(bytes)),
        [](IDataObject* value) { value->Release(); });
    IShellItemArray* array = nullptr;
    if (FAILED(SHCreateShellItemArrayFromDataObject(snapshot.get(), IID_PPV_ARGS(&array))) || !array) return false;
    struct ReleaseArray { IShellItemArray* value; ~ReleaseArray() { value->Release(); } } release{array};
    DWORD total = 0;
    // Every CIDA entry requires at least an offset. Do not trust a count that
    // cannot fit the bounded source block, even if the Shell exposes it.
    if (FAILED(array->GetCount(&total)) || !total || total > payloadBytes / sizeof(UINT)) return false;
    std::size_t decodedBytes = 0, found = 0;
    bool foundLocation = false;
    PathMemoryBudget budget;
    const auto consumePath = [&](const wchar_t* path, std::size_t& length) {
        length = 0;
        while (length <= kMaxPath && path[length]) ++length;
        const auto bytes = (length + 1) * sizeof(wchar_t);
        if (length > kMaxPath || bytes > kMaxPayload - decodedBytes) return false;
        decodedBytes += bytes;
        return true;
    };
    for (DWORD i = 0; i < total; ++i) {
        IShellItem* item = nullptr;
        if (FAILED(array->GetItemAt(i, &item)) || !item) return false;
        struct ReleaseItem { IShellItem* value; ~ReleaseItem() { value->Release(); } } releaseItem{item};
        PWSTR path = nullptr;
        const auto result = item->GetDisplayName(SIGDN_FILESYSPATH, &path);
        struct FreePath { PWSTR value; ~FreePath() { CoTaskMemFree(value); } } freePath{path};
        if (FAILED(result) || !path) {
            // Virtual shell items have no local file; some targets accept them as shortcuts.
            if (!locations) continue;
            ShellShortcut shortcut;
            if (!shortcut.Resolve(item)) continue;
            // Preview the same output path on Enter and Drop. Only Drop writes
            // the shortcut, after its UTF-8 storage has passed the shared budget.
            if (!Utf8Path(shortcut.file.c_str(), shortcut.file.size(), nullptr, &budget)) return false;
            if (paths) {
                if (!shortcut.Save()) continue;
                if (!Utf8Path(shortcut.file.c_str(), shortcut.file.size(), paths)) return false;
            }
            foundLocation = true;
            ++found;
            continue;
        }
        std::size_t length = 0;
        if (!consumePath(path, length) || !Utf8Path(path, length, paths, &budget)) return false;
        ++found;
    }
    if (!found) return false;
    count = found;
    if (hasShellLocations) *hasShellLocations = foundLocation;
    return true;
}

bool ReadFilePayload(IDataObject* data, std::size_t& count, std::vector<std::string>* paths) {
    FORMATETC format{CF_HDROP, nullptr, DVASPECT_CONTENT, -1, TYMED_HGLOBAL};
    if (data->QueryGetData(&format) != S_OK) return false;
    Medium medium;
    if (FAILED(data->GetData(&format, &medium.value)) || medium.value.tymed != TYMED_HGLOBAL ||
        !medium.value.hGlobal) return false;
    const auto bytes = GlobalSize(medium.value.hGlobal);
    if (bytes < sizeof(DROPFILES) || bytes > kMaxPayload) return false;
    GlobalLockGuard locked(medium.value.hGlobal);
    if (!locked.data) return false;
    PathReceiver receiver{paths,{}};
    count=lens_organizer_hdrop({static_cast<const unsigned char*>(locked.data),bytes},&receiver,PathReceiver::Receive);
    return count!=0;
}

bool ReadPayload(IDataObject* data, std::size_t& count, std::vector<std::string>* paths = nullptr,
                 bool locations = false, bool* hasShellLocations = nullptr) {
    count = 0;
    if (hasShellLocations) *hasShellLocations = false;
    if (!data) return false;
    const auto before = paths ? paths->size() : 0;
    // A Shell selection can publish both formats. HDROP contains only files,
    // so a target that accepts virtual items must read the full selection first.
    const auto shell = [&] { return ReadShellPayload(data, count, paths, locations, hasShellLocations); };
    const auto files = [&] { return ReadFilePayload(data, count, paths); };
    if (locations ? shell() : files()) return true;
    if (paths) paths->resize(before);
    if (locations ? files() : shell()) return true;
    if (paths) paths->resize(before);
    return false;
}

// All COM registration and drag state lives in the Rust IDropTarget. Keep the
// platform calls here for the native Shell decoder, C++ callback exceptions,
// and the existing OLE test adapters that substitute these API functions.
using Paths = std::vector<std::string>;
struct Callbacks final {
    OrganizerDropTarget::Feedback feedback;
    OrganizerDropTarget::Drop drop;
    bool locations;
    IDropTargetHelper* helper = nullptr;
    ~Callbacks() { if (helper) helper->Release(); }
};
struct Payload { Paths* paths; std::size_t count; bool valid,shell; };
enum class ImagePhase { Enter,Over,Leave,Drop };
struct TargetApi {
    bool (*initialize)() noexcept;
    void (*uninitialize)() noexcept;
    bool (*attach)(HWND,IDropTarget*) noexcept;
    void (*revoke)(HWND) noexcept;
    bool (*valid)(HWND) noexcept;
    void (*destroy)(Callbacks*) noexcept;
    bool (*client)(HWND,POINTL,POINT*) noexcept;
    Payload (*read)(Callbacks*,IDataObject*,bool) noexcept;
    void (*freePaths)(Paths*) noexcept;
    DWORD (*effect)(DWORD) noexcept;
    bool (*notify)(Callbacks*,OrganizerDropFeedback::Phase,POINT,std::size_t,bool,bool) noexcept;
    bool (*accept)(Callbacks*,const Paths*,POINT) noexcept;
    bool (*createHelper)(Callbacks*) noexcept;
    void (*image)(Callbacks*,ImagePhase,HWND,IDataObject*,POINTL,DWORD) noexcept;
};
static_assert(sizeof(TargetApi)==14*sizeof(void*) && sizeof(Payload)==24);
extern "C" {
UINT_PTR lens_organizer_target_attach(const TargetApi*,HWND,Callbacks*) noexcept;
void lens_organizer_target_detach(UINT_PTR) noexcept;
bool lens_organizer_target_registered(HWND) noexcept;
bool lens_organizer_target_shelf(HWND,const Paths*,POINT) noexcept;
}
const TargetApi targetApi{
    []() noexcept {return SUCCEEDED(OleInitialize(nullptr));},
    []() noexcept {OleUninitialize();},
    [](HWND h,IDropTarget* target) noexcept {return SUCCEEDED(RegisterDragDrop(h,target));},
    [](HWND h) noexcept {RevokeDragDrop(h);},
    [](HWND h) noexcept {return h && GetWindowThreadProcessId(h,nullptr)==GetCurrentThreadId();},
    [](Callbacks* c) noexcept {delete c;},
    [](HWND h,POINTL pt,POINT* point) noexcept {return ClientPixels(h,pt,*point);},
    [](Callbacks* c,IDataObject* data,bool materialize) noexcept -> Payload {
        try {
            auto paths=materialize ? std::make_unique<Paths>() : nullptr;
            Payload payload{};
            payload.valid=ReadPayload(data,payload.count,paths.get(),c->locations,&payload.shell);
            if (payload.valid) payload.paths=paths.release();
            return payload;
        } catch (...) {return {};}
    },
    [](Paths* paths) noexcept {delete paths;},
    lens_organizer_effect,
    [](Callbacks* c,OrganizerDropFeedback::Phase phase,POINT pt,std::size_t count,bool valid,bool shell) noexcept {
        try {if (c->feedback) c->feedback({phase,pt,count,valid,shell}); return true;}
        catch (...) {return false;}
    },
    [](Callbacks* c,const Paths* files,POINT pt) noexcept {
        try {return c->drop(*files,pt);} catch (...) {return false;}
    },
    [](Callbacks* c) noexcept {
        try {return SUCCEEDED(CoCreateInstance(CLSID_DragDropHelper,nullptr,CLSCTX_INPROC_SERVER,
            IID_IDropTargetHelper,reinterpret_cast<void**>(&c->helper))) && c->helper!=nullptr;}
        catch (...) {return false;}
    },
    [](Callbacks* c,ImagePhase phase,HWND h,IDataObject* data,POINTL screen,DWORD effect) noexcept {
        POINT pt{screen.x,screen.y};
        try {
            switch(phase) {
            case ImagePhase::Enter: c->helper->DragEnter(h,data,&pt,effect); break;
            case ImagePhase::Over: c->helper->DragOver(&pt,effect); break;
            case ImagePhase::Leave: c->helper->DragLeave(); break;
            case ImagePhase::Drop: c->helper->Drop(data,&pt,effect); break;
            }
        } catch (...) {}
    },
};
}

struct OrganizerDropTarget::Impl final {
    UINT_PTR token=0;
    ~Impl() { if (token) lens_organizer_target_detach(token); }
};
OrganizerDropTarget::OrganizerDropTarget() = default;
OrganizerDropTarget::~OrganizerDropTarget() { Detach(); }

bool OrganizerDropTarget::Attach(HWND window, Feedback feedback, Drop drop, bool shellLocations) {
    if (!targetApi.valid(window) || !drop) return false;
    try {
        auto callbacks=std::unique_ptr<Callbacks>(new Callbacks{std::move(feedback),std::move(drop),shellLocations});
        // Detaching the previous binding or registering the next can dispatch
        // messages. Keep the pending token alive even if the owner is destroyed.
        auto next=std::make_shared<Impl>();
        std::exchange(impl_,next).reset();
        if (next.use_count()==1) return false;
        next->token=lens_organizer_target_attach(&targetApi,window,callbacks.release());
        return next->token!=0 && next.use_count()>1;
    } catch (...) {return false;}
}
void OrganizerDropTarget::Detach() {
    std::exchange(impl_,{}).reset();
}
HWND OrganizerDropTarget::ShelfAt(POINT screen) {
    const auto root=GetAncestor(WindowFromPoint(screen),GA_ROOT);
    return root && GetPropW(root,lume::window_ids::DesktopShelfProp) &&
        lens_organizer_target_registered(root) ? root : nullptr;
}
bool OrganizerDropTarget::DropOnShelf(HWND shelf,POINT screen,const std::vector<std::string>& paths) {
    if (!shelf || paths.empty() || ShelfAt(screen)!=shelf || !ScreenToClient(shelf,&screen)) return false;
    return lens_organizer_target_shelf(shelf,&paths,screen);
}

namespace {
std::wstring ShellShortcutFolder() {
    PWSTR local = nullptr;
    const auto result = SHGetKnownFolderPath(FOLDERID_LocalAppData, 0, nullptr, &local);
    struct FreeFolder { PWSTR value; ~FreeFolder() { CoTaskMemFree(value); } } freeFolder{local};
    return SUCCEEDED(result) && local ? std::wstring(local) + L"\\Lume\\shell-items" : std::wstring{};
}

bool ShellShortcut::Resolve(const std::wstring& parsingName) {
    if (parsingName.empty() || parsingName.size() > 1024) return false;
    return SUCCEEDED(SHParseDisplayName(parsingName.c_str(), nullptr, &id, 0, nullptr)) && id && PrepareFile();
}

bool ShellShortcut::Resolve(IShellItem* item) {
    return SUCCEEDED(SHGetIDListFromObject(item, &id)) && id && PrepareFile();
}

bool ShellShortcut::PrepareFile() {
    PWSTR display = nullptr;
    std::wstring name;
    const auto result = SHGetNameFromIDList(id, SIGDN_NORMALDISPLAY, &display);
    struct FreeName { PWSTR value; ~FreeName() { CoTaskMemFree(value); } } freeName{display};
    if (SUCCEEDED(result) && display) name = display;
    for (auto& ch : name) if (ch < 32 || wcschr(L"<>:\"/\\|?*", ch)) ch = L'_';
    while (!name.empty() && (name.back() == L' ' || name.back() == L'.')) name.pop_back();
    if (name.empty() || name.size() > 80) return false;
    folder = ShellShortcutFolder();
    if (folder.empty()) return false;
    file = folder + L"\\" + name + L".lnk";
    return true;
}

bool ShellShortcut::Save() const {
    const int created = SHCreateDirectoryExW(nullptr, folder.c_str(), nullptr);
    if (created != ERROR_SUCCESS && created != ERROR_ALREADY_EXISTS && created != ERROR_FILE_EXISTS) return false;
    IShellLinkW* link = nullptr;
    if (FAILED(CoCreateInstance(CLSID_ShellLink, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&link))) || !link) return false;
    struct ReleaseLink { IShellLinkW* value; ~ReleaseLink() { value->Release(); } } releaseLink{link};
    IPersistFile* persist = nullptr;
    if (FAILED(link->QueryInterface(IID_PPV_ARGS(&persist))) || !persist) return false;
    struct ReleasePersist { IPersistFile* value; ~ReleasePersist() { value->Release(); } } releasePersist{persist};
    if (SUCCEEDED(persist->Load(file.c_str(), STGM_READ))) {
        PIDLIST_ABSOLUTE existing = nullptr;
        const bool matches = SUCCEEDED(link->GetIDList(&existing)) && existing && ILIsEqual(existing, id);
        CoTaskMemFree(existing);
        if (matches) return true;
        // A localized display name is not unique. Never retarget a link
        // that may already be referenced by another collection or Dock.
        return false;
    }
    return SUCCEEDED(link->SetIDList(id)) && SUCCEEDED(persist->Save(file.c_str(), TRUE));
}
}

std::optional<std::string> ShellLocationShortcut(const std::wstring& parsingName) {
    ShellShortcut shortcut;
    if (!shortcut.Resolve(parsingName) || !shortcut.Save()) return std::nullopt;
    std::vector<std::string> out;
    if (!Utf8Path(shortcut.file.c_str(), shortcut.file.size(), &out) || out.empty()) return std::nullopt;
    return out.front();
}

bool IsManagedShellLocationShortcut(const std::string& path) {
    if (path.size() < 5 || path.size() > kMaxPath * 4 || _stricmp(path.c_str() + path.size() - 4, ".lnk") != 0)
        return false;
    const int bytes = static_cast<int>(path.size());
    const int units = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, path.data(), bytes, nullptr, 0);
    if (units <= 0) return false;
    std::wstring wide(static_cast<std::size_t>(units), L'\0');
    if (MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, path.data(), bytes, wide.data(), units) != units) return false;
    const auto folder = ShellShortcutFolder();
    const auto separator = wide.find_last_of(L"\\/");
    return !folder.empty() && separator == folder.size() &&
        CompareStringOrdinal(wide.data(), static_cast<int>(separator), folder.data(),
            static_cast<int>(folder.size()), TRUE) == CSTR_EQUAL;
}
}
