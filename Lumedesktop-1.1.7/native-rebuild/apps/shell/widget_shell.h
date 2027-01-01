#pragma once
#include "apps/shell/material_selection_request.h"
#include "apps/shell/widget_session_common.h"
#include "core/ui/page_bridge.h"
#include "core/widget/widget_preferences_store.h"
#include "platform/windows/local_settings_file_store.h"
#include "platform/windows/widget_ui/native_widget_window.h"
#include <functional>
#include <optional>
#include <string>
#include <utility>

namespace lume::shell {
// What a one-window desktop widget (the tomato timer, the countdown) has in
// common: its window, where it is and which material it has, saved in the
// shared widget format; enabling, closing, locking and the rollback when a
// change cannot be shown or saved. The widget itself supplies the drawing,
// its menu and its own settings, kept in a file of their own beside this one.
//
// The window is a 400x190 strip or, for a square style, 190x190 by default;
// the original minimums remain available for manual shrinking. Square()
// says which, and Refit() is called when the style changes shape.
struct WidgetShellPorts {
    const char* type = "";            // The page's "<type>-state".
    std::wstring windowTitle;
    std::function<void(platform::windows::WidgetCanvas&, float, float)> draw;
    std::function<UINT(HWND, POINT, const widget::Preferences&, bool canCreate)> menu;
    std::function<void(UINT)> command;
    std::function<std::optional<LRESULT>(HWND, UINT, WPARAM, LPARAM)> event;
    std::function<bool(float, float)> interactiveAt;
    std::function<bool()> square;
    // The window was started or stopped (timers belong to the widget).
    std::function<void(bool)> running;
    // JSON members of the widget's own, each starting with a comma.
    std::function<std::wstring()> extra;
    // Restore defaults on the page: the widget's own settings.
    std::function<bool()> resetOwn;
    // NativeWidgetWindow::UpdateMessage arrived (posted by a worker thread).
    std::function<void()> update;
    // The widget came into view or went out of it (covered, another desktop).
    std::function<void(bool)> visible;
    // Files may be dropped on the widget; they arrive as WM_DROPFILES in event.
    bool dropFiles = false;
};
class WidgetShell final {
public:
    using Notify = std::function<void(const std::wstring&, bool)>;
    static constexpr int Square = 190;
    static constexpr widget::Limits Limits{400, 190, 152, 152, 720, 720};

    WidgetShell(HINSTANCE instance, std::string path, Notify notify, std::function<void()> settings,
                settings::IFileStore* files, WidgetShellPorts ports)
        : path_(std::move(path)), notify_(std::move(notify)), openSettings_(std::move(settings)), ports_(std::move(ports)),
          files_(files ? *files : localFiles_), store_(files_, Limits), loaded_(store_.Load(path_)), prefs_(loaded_.value),
          window_(instance, ports_.windowTitle, Limits, WindowPorts()) {}
    ~WidgetShell() { Shutdown(); }
    WidgetShell(const WidgetShell&) = delete;
    WidgetShell& operator=(const WidgetShell&) = delete;

    settings::IFileStore& Files() { return files_; }
    const std::string& Path() const { return path_; }
    const widget::Preferences& Preferences() const { return prefs_; }
    HWND Handle() const { return window_.Handle(); }
    bool Running() const { return window_.Handle() != nullptr; }
    bool Busy() const { return stopped_ || applying_; }
    void Paint() { if (window_.Handle()) window_.Paint(); }
    void SetGlassScope(uint32_t scope) { glassScope_ = scope; window_.SetGlassScope(scope); }
    uint32_t GlassScope() const { return glassScope_; }
    bool ContentVisible() const { return window_.ContentVisible(); }
    void SetMaterialSelectionHandler(MaterialSelectionHandler handler) { materialSelection_ = std::move(handler); }
    void SetCreateHandler(std::function<void()> handler) { create_ = std::move(handler); }
    void SetError(std::wstring error) { error_ = std::move(error); }
    void Notify_(bool attention = false) { if (notify_ && !stopped_) notify_(State(), attention); }
    void OpenSettings() { if (openSettings_) openSettings_(); }

    bool Restore() {
        if (stopped_) return false;
        applying_ = true; const bool ok = Runtime(prefs_); applying_ = false;
        if (!ok) { const bool layer = window_.PlacementFailed(); Stop(); error_ = layer ? L"layer" : L"runtime"; }
        return ok;
    }
    void Shutdown() { if (stopped_) return; stopped_ = true; Stop(); }
    // The style now has another shape: the window takes that shape's size.
    bool Refit() { return Apply(Fitted(prefs_)); }
    std::wstring State(bool applied = false, bool saved = false) const {
        return widget_session::StateJson({ports_.type,prefs_.enabled,Running(),prefs_.locked,widget_session::Material(prefs_),
            window_.MaterialState(),loaded_.state,error_,prefs_.width,prefs_.height,applied,saved},
            ports_.extra?ports_.extra():std::wstring{});
    }
    // The commands every widget has. Nothing for one that is not the shell's.
    std::optional<std::wstring> HandlePage(ui::PageCommand command) {
        if (Busy()) return {};
        if (command == ui::PageCommand::Ready) return State();
        auto next = prefs_;
        const int effect=widget_session::Page(ports_.type,command,next,Limits,ports_.square&&ports_.square());
        if(!effect)return {};
        bool saved=Apply(next);
        if(effect==2&&ports_.resetOwn)saved=ports_.resetOwn()&&saved;
        return State(true, saved);
    }

private:
    platform::windows::WidgetWindowPorts WindowPorts() {
        using namespace platform::windows;
        WidgetWindowPorts ports{
            [this](WidgetCanvas& canvas, float w, float h) { if (ports_.draw) ports_.draw(canvas, w, h); },
            [this](WidgetAction action, const widget::Preferences& bounds) { Native(action, bounds); },
            [this] { if (ports_.update) ports_.update(); },
            [this] { if (!stopped_ && !applying_) Notify_(); }
        };
        ports.canDropFiles = ports_.dropFiles;
        ports.contentVisibilityChanged = [this](bool shown) { if (ports_.visible) ports_.visible(shown); };
        ports.event = [this](HWND hwnd, UINT message, WPARAM w, LPARAM l) -> std::optional<LRESULT> {
            return ports_.event ? ports_.event(hwnd, message, w, l) : std::nullopt;
        };
        ports.interactiveAt = [this](float x, float y) { return ports_.interactiveAt && ports_.interactiveAt(x, y); };
        ports.menu = [this](HWND owner, POINT point, const widget::Preferences& prefs) {
            return ports_.menu ? ports_.menu(owner, point, prefs, static_cast<bool>(create_)) : 0u;
        };
        ports.command = [this](UINT command, const widget::Preferences&) {
            if (stopped_ || applying_) return;
            if (ports_.command) ports_.command(command);
        };
        return ports;
    }
    widget::Preferences Fitted(widget::Preferences value) const {
        return widget_session::Fit(value,Limits,ports_.square&&ports_.square());
    }
    void Stop() { if (ports_.running) ports_.running(false); window_.Stop(); }
    bool Runtime(const widget::Preferences& value) {
        if (!value.enabled) { Stop(); return window_.Configure(value); }
        if (!window_.Configure(value) || !window_.Start()) return false;
        if (ports_.running) ports_.running(true);
        return true;
    }
    bool Apply(widget::Preferences next) {
        if (stopped_ || applying_) return false;
        return widget_session::Apply(window_,prefs_,next,Limits,loaded_.state,applying_,error_,false,
            [this](const auto& p,bool){return Runtime(p);},[this](const auto& p){return store_.Save(path_,p);});
    }
    void Native(platform::windows::WidgetAction action, const widget::Preferences& bounds) {
        using platform::windows::WidgetAction;
        if (stopped_ || applying_) return;
        if (action == WidgetAction::Create) { if (const auto another = create_) another(); return; }
        const auto request = materialSelection_;
        const auto material=widget_session::Selection(ports_.type,action);
        if(request&&material!=ui::PageCommand::Invalid){request(material,window_.Handle());return;}
        if (action == WidgetAction::Settings) { OpenSettings(); return; }
        const auto next = widget_session::ActionPreferences(action, prefs_, bounds, Limits, false);
        if (!next) return;
        const bool ok = Apply(action == WidgetAction::Reset ? Fitted(*next) : *next);
        if (notify_) notify_(State(), !ok);
    }

    std::string path_; Notify notify_; std::function<void()> openSettings_; WidgetShellPorts ports_;
    MaterialSelectionHandler materialSelection_; std::function<void()> create_;
    platform::windows::LocalSettingsFileStore localFiles_; settings::IFileStore& files_;
    widget::PreferencesStore store_; widget::LoadedPreferences loaded_; widget::Preferences prefs_;
    bool stopped_ = false, applying_ = false; std::wstring error_;
    uint32_t glassScope_ = 0;
    platform::windows::NativeWidgetWindow window_;
};
}  // namespace lume::shell
