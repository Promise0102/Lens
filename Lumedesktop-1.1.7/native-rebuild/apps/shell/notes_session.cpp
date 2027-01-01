#include "apps/shell/notes_session.h"
#include "core/todo/file_port.h"
#include "core/widget/widget_bridge.h"
#include "platform/windows/local_settings_file_store.h"
#include "platform/windows/widget_ui/widget_paint.h"
#ifdef LENS_NOTES_WINDOW_HOST
#include "platform/windows/notes/notes_page_window.h"
#include "platform/windows/widget_ui/LumeWidgetMenu.h"
#include <map>
#endif
#include <utility>

namespace lume::shell {
using namespace platform::windows;
namespace {
using storage::Text;
using storage::Slice;
using Replies = std::vector<std::wstring>;
using Output = bool (*)(void*, Text);
using Preferences = widget::Preferences;

struct Session;
enum class Operation { Open, RequestClose, Close };
struct Status { bool running, page; };
struct Row {
    Text id, title, body;
    notes::Millis created, updated;
};
struct Position { Text id; Preferences window; };
struct Views {
    void (*cursor)(int*, int*);
    Status (*status)(void*);
    bool (*window)(void*, Text, Operation, const Preferences*, bool);
    void (*post)(void*, Text, Text);
    bool (*material)(void*, Text, bool, bool);
};
struct Host {
    void* ctx;
    storage::Files files;
    notes::Millis (*now)(void*);
    void (*loadWidget)(void*, Preferences*);
    bool (*saveWidget)(void*, const Preferences*);
    void (*notify)(void*, Text);
    void (*mirror)(void*);
    const Views* views;
};
static_assert(sizeof(Row) == 64 && sizeof(Position) == 48 && sizeof(Status) == 2);
static_assert(sizeof(Views) == 40 && sizeof(Host) == 104);
#ifdef LENS_NOTES_WINDOW_HOST
static_assert(LumeWidgetMenu::AcrylicCommand == 1461);
#endif
using CopySnapshot = void (*)(notes::NotesState*, Slice<Row>, Text, Slice<Position>, bool);
extern "C" {
Session* lens_notes_session_new(Host, Text, widget::Limits, bool);
void lens_notes_session_drop(Session*);
bool lens_notes_restore(Session*, storage::Files*);
void lens_notes_snapshot(Session*, notes::NotesState*, CopySnapshot);
void lens_notes_state(Session*, void*, Output);
bool lens_notes_open(Session*);
bool lens_notes_dispatch(Session*, Text, widget_paint::Wide, void*, Output);
void lens_notes_closed(Session*, Text);
void lens_notes_bounds(Session*, Text, const Preferences*);
void lens_notes_menu(Session*, Text, UINT, const Preferences*);
bool lens_notes_material(Session*, Text, bool, bool);
void lens_notes_shutdown(Session*);
}
std::wstring Wide(Text json) {
    return json.size ? std::wstring(json.data, json.data + json.size) : std::wstring{};
}
notes::Millis SystemNow() {
    FILETIME file{};
    GetSystemTimeAsFileTime(&file);
    const auto ticks = (static_cast<std::uint64_t>(file.dwHighDateTime) << 32) | file.dwLowDateTime;
    return static_cast<notes::Millis>(ticks / 10000ULL - 11644473600000ULL);
}
} // namespace

struct NotesSession::Impl {
    HINSTANCE instance;
    NotesSessionOptions options;
    NativeMaterialSelectionHandler materialSelection;
    LocalSettingsFileStore localFiles;
    storage::FileBuffer buffer;
    widget::PreferencesStore widgetStore;
#ifdef LENS_NOTES_WINDOW_HOST
    NotesPageWindow page;
    // Stable addresses keep callbacks valid through close and subsequent reopen.
    std::map<std::string, NotesPageWindow> desktops;
#endif
    std::optional<notes::NotesState> snapshot;
    Session* session;

    Impl(HINSTANCE h, NotesSessionOptions value)
        : instance(h), options(std::move(value)), buffer{options.files ? *options.files : localFiles, {}},
          widgetStore(buffer.files, notes::DesktopLimits),
          session(lens_notes_session_new(Port(), Text(options.notesPath), notes::DesktopLimits, options.verification)) {}
    ~Impl() {
        lens_notes_shutdown(session);
        lens_notes_session_drop(session);
    }
    HWND Handle(const std::string* key = nullptr) const {
#ifdef LENS_NOTES_WINDOW_HOST
        if (key) {
            const auto entry = desktops.find(*key);
            if (entry != desktops.end() && entry->second.IsOpen()) return entry->second.Handle();
        } else {
            for (const auto& entry : desktops)
                if (entry.second.IsOpen()) return entry.second.Handle();
        }
#else
        (void)key;
#endif
        return nullptr;
    }
    // Only materialize the C++ compatibility snapshot if a caller requested it.
    void Copy() {
        lens_notes_snapshot(session, &*snapshot, [](notes::NotesState* out, Slice<Row> rows, Text pinned,
                                                   Slice<Position> layout, bool known) noexcept {
            try {
                notes::NotesState next;
                next.desktopLayoutKnown = known;
                next.pinnedId = pinned.Copy();
                next.notes.reserve(rows.count);
                for (std::size_t i = 0; i < rows.count; ++i) {
                    const auto& row = rows.data[i];
                    next.notes.push_back({row.id.Copy(), row.title.Copy(), row.body.Copy(), row.created, row.updated});
                }
                for (std::size_t i = 0; i < layout.count; ++i)
                    next.desktopNotes.push_back({layout.data[i].id.Copy(), layout.data[i].window});
                *out = std::move(next);
            } catch (...) {}
        });
    }
#ifdef LENS_NOTES_WINDOW_HOST
    void Dispatch(NotesPageWindow& target, const std::string& source, const std::wstring& input) {
        lens_notes_dispatch(session, Text(source), widget_paint::Borrow(input), &target, [](void* ctx, Text text) noexcept {
            try { static_cast<NotesPageWindow*>(ctx)->Post(Wide(text)); return true; }
            catch (...) { return false; }
        });
    }
    bool Window(const std::string& id, Operation operation, const Preferences* prefs, bool edit) {
        auto& host = id.empty() ? page : desktops[id];
        if (operation == Operation::RequestClose) { host.RequestClose(); return true; }
        if (operation == Operation::Close) { host.Close(); return true; }
        if (id.empty())
            return page.Open(instance, [this](const auto& text) { Dispatch(page, "manager", text); },
                             [this] { lens_notes_closed(session, {}); }, options.webviewProfile);
        if (host.IsOpen()) {
            host.CancelClose();
            host.Configure(*prefs);
            return true;
        }
        NotesPageOptions config;
        config.noteId = id;
        config.preferences = *prefs;
        config.edit = edit;
        config.menu = [this, id, &host](UINT command) {
            const auto bounds = host.Bounds();
            lens_notes_menu(session, Text(id), command, &bounds);
        };
        config.boundsChanged = [this, id](Preferences bounds) { lens_notes_bounds(session, Text(id), &bounds); };
        return host.Open(instance, [this, id, &host](const auto& text) { Dispatch(host, id, text); },
                         [this, id] { lens_notes_closed(session, Text(id)); }, options.webviewProfile, std::move(config));
    }
#endif
    static const Views* ViewPort() {
#ifdef LENS_NOTES_WINDOW_HOST
        // Rust borrows only this immutable table. All mutable state belongs
        // to the individual session passed as the callback context.
        static const Views callbacks{
            [](int* x, int* y) noexcept {
                POINT point{};
                GetCursorPos(&point);
                *x = point.x;
                *y = point.y;
            },
            [](void* ctx) noexcept {
                auto& self = *static_cast<Impl*>(ctx);
                return Status{self.Handle() != nullptr, self.page.IsOpen()};
            },
            [](void* ctx, Text key, Operation op, const Preferences* prefs, bool edit) noexcept {
                try { return static_cast<Impl*>(ctx)->Window(key.Copy(), op, prefs, edit); } catch (...) { return false; }
            },
            [](void* ctx, Text key, Text json) noexcept {
                auto& self = *static_cast<Impl*>(ctx);
                try { (key.size ? self.desktops.at(key.Copy()) : self.page).Post(Wide(json)); } catch (...) {}
            },
            [](void* ctx, Text key, bool frosted, bool acrylic) noexcept {
                auto& self = *static_cast<Impl*>(ctx);
                if (!self.materialSelection) return false;
                try {
                    const auto request = self.materialSelection;
                    auto id = key.Copy();
                    request({NativeMaterialTarget::Note, frosted, id, self.desktops.at(id).Handle(), acrylic});
                } catch (...) {}
                return true;
            }};
        return &callbacks;
#else
        return nullptr;
#endif
    }
    Host Port() {
        return {this, storage::Files{&buffer},
            [](void* ctx) noexcept {
                const auto& now = static_cast<Impl*>(ctx)->options.now;
                try { if (now) return now(); } catch (...) {}
                return SystemNow();
            },
            [](void* ctx, Preferences* out) noexcept {
                auto& self = *static_cast<Impl*>(ctx);
                try { *out = self.widgetStore.Load(self.options.widgetPath).value; } catch (...) {}
            },
            [](void* ctx, const Preferences* value) noexcept {
                auto& self = *static_cast<Impl*>(ctx);
                try { return self.widgetStore.Save(self.options.widgetPath, *value); } catch (...) { return false; }
            },
            [](void* ctx, Text json) noexcept {
                try {
                    const auto callback = static_cast<Impl*>(ctx)->options.notify;
                    if (callback) callback(Wide(json));
                } catch (...) {}
            },
            [](void* ctx) noexcept {
                auto& self = *static_cast<Impl*>(ctx);
                if (self.snapshot) self.Copy();
            },
            ViewPort()};
    }
};

NotesSession::NotesSession(HINSTANCE instance, NotesSessionOptions options)
    : impl_(std::make_unique<Impl>(instance, std::move(options))) {}
NotesSession::~NotesSession() = default;
bool NotesSession::Restore() {
    storage::FileBuffer buffer{impl_->buffer.files, {}};
    storage::Files files{&buffer};
    return lens_notes_restore(impl_->session, &files);
}
void NotesSession::SetMaterialSelectionHandler(NativeMaterialSelectionHandler handler) {
    impl_->materialSelection = std::move(handler);
}
std::optional<std::wstring> NotesSession::HandleMaterialSelection(const NativeMaterialRequest& request) {
    if (request.target != NativeMaterialTarget::Note || !request.source || !IsWindow(request.source)) return {};
    if (impl_->Handle(&request.id) != request.source) return {};
    if (!lens_notes_material(impl_->session, Text(request.id), request.frosted, request.acrylic)) return {};
    return State();
}
std::optional<Replies> NotesSession::HandleMessage(const std::wstring& message) {
    Replies replies;
    if (!lens_notes_dispatch(impl_->session, Text("external"), widget_paint::Borrow(message), &replies,
                             [](void* ctx, Text text) noexcept {
                                 try { static_cast<Replies*>(ctx)->push_back(Wide(text)); return true; }
                                 catch (...) { return false; }
                             })) return {};
    return replies;
}
bool NotesSession::Active() const {
    const auto views = Impl::ViewPort();
    if (!views) return false;
    const auto status = views->status(impl_.get());
    return status.running || status.page;
}
bool NotesSession::OpenWindow() { return lens_notes_open(impl_->session); }
std::wstring NotesSession::State() const {
    std::wstring result;
    lens_notes_state(impl_->session, &result, [](void* ctx, Text text) noexcept {
        try { *static_cast<std::wstring*>(ctx) = Wide(text); return true; }
        catch (...) { return false; }
    });
    return result;
}
bool NotesSession::Running() const { return Handle() != nullptr; }
HWND NotesSession::Handle() const { return impl_->Handle(); }
const notes::NotesState& NotesSession::Snapshot() const {
    if (!impl_->snapshot) {
        impl_->snapshot.emplace();
        impl_->Copy();
    }
    return *impl_->snapshot;
}
void NotesSession::Shutdown() { lens_notes_shutdown(impl_->session); }
} // namespace lume::shell
