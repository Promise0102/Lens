#include "platform/windows/taskbar/taskbar_watch.h"
#include <cwchar>
#include <shellapi.h>

namespace lume::platform::windows {
thread_local TaskbarWatch* TaskbarWatch::current_ = nullptr;
TaskbarWatch::~TaskbarWatch() { Stop(); }
bool TaskbarWatch::Start() {
    if (window_) return true;
    if (current_) return false;
    const auto instance = GetModuleHandleW(nullptr);
    WNDCLASSEXW wc{}; wc.cbSize = sizeof(wc); wc.hInstance = instance;
    wc.lpfnWndProc = WindowProc; wc.lpszClassName = L"LumeTaskbarWatch";
    if (!RegisterClassExW(&wc) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) return false;
    taskbarCreated_ = RegisterWindowMessageW(L"TaskbarCreated");
    if (!taskbarCreated_) return false;
    // HWND_MESSAGE would not receive Explorer's broadcast messages.
    window_ = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, wc.lpszClassName, L"",
                              WS_POPUP, 0, 0, 0, 0, nullptr, nullptr, instance, this);
    if (!window_) return false;
    current_ = this;
    foreground_ = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, nullptr, EventProc,
                                  0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
    objects_ = SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_LOCATIONCHANGE, nullptr, EventProc,
                               0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
    if (!foreground_ || !objects_) { Stop(); return false; }
    return true;
}
void TaskbarWatch::TrackRedraw(bool enabled) {
    if (!window_)return;
    if (enabled && !trayPid_) {
        if(const HWND tray=FindWindowW(L"Shell_TrayWnd",nullptr))GetWindowThreadProcessId(tray,&trayPid_);
    }
    if(enabled==trackRedraw_)return;
    trackRedraw_=enabled;
    if(enabled){
        shellMessage_=RegisterWindowMessageW(L"SHELLHOOK");
        shellRegistered_=shellMessage_ && RegisterShellHookWindow(window_);
    }else{
        if(shellRegistered_)DeregisterShellHookWindow(window_);
        shellRegistered_=false;shellMessage_=0;trayPid_=0;
    }
}
void TaskbarWatch::Stop() {
    TrackRedraw(false);
    if (foreground_) { UnhookWinEvent(foreground_); foreground_ = nullptr; }
    if (objects_) { UnhookWinEvent(objects_); objects_ = nullptr; }
    if (window_) { DestroyWindow(window_); window_ = nullptr; }
    if (current_ == this) current_ = nullptr;
    change_ = Change::None;
}
TaskbarWatch::Change TaskbarWatch::Consume() { const auto change = change_; change_ = Change::None; return change; }
LRESULT CALLBACK TaskbarWatch::WindowProc(HWND window, UINT message, WPARAM w, LPARAM l) {
    auto* self = reinterpret_cast<TaskbarWatch*>(GetWindowLongPtrW(window, GWLP_USERDATA));
    if (message == WM_NCCREATE) {
        self = static_cast<TaskbarWatch*>(reinterpret_cast<CREATESTRUCTW*>(l)->lpCreateParams);
        SetWindowLongPtrW(window, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
    }
    if (self) {
        if (message == self->taskbarCreated_ || message == WM_DISPLAYCHANGE || message == WM_DWMCOMPOSITIONCHANGED) {
            // Explorer can restart with a different shell PID and lose the
            // registration. The next successful controller tick renews it.
            if(message==self->taskbarCreated_)self->TrackRedraw(false);
            self->change_ = Change::Environment;
        } else if (self->shellRegistered_ && message==self->shellMessage_) {
            // The shell notifies taskbar consumers when a button is created,
            // removed, made to flash, or needs a new icon. No window data
            // from the message are retained or dereferenced.
            if ((w==HSHELL_REDRAW || w==HSHELL_FLASH || w==HSHELL_WINDOWCREATED ||
                 w==HSHELL_WINDOWDESTROYED || w==HSHELL_WINDOWREPLACED) && self->change_!=Change::Environment)
                self->change_ = Change::Layout;
            return 0;
        }
        else if ((message == WM_THEMECHANGED || message == WM_SETTINGCHANGE ||
                  message == WM_DWMCOLORIZATIONCOLORCHANGED) && self->change_ != Change::Environment)
            self->change_ = Change::Layout;
    }
    return DefWindowProcW(window, message, w, l);
}
void CALLBACK TaskbarWatch::EventProc(HWINEVENTHOOK, DWORD event, HWND window, LONG object, LONG, DWORD, DWORD) {
    if (!current_) return;
    const auto changed = [] {
        if (current_->change_ == Change::None) current_->change_ = Change::Appearance;
    };
    const auto layout = [] {
        if (current_->change_ != Change::Environment) current_->change_ = Change::Layout;
    };
    if (event == EVENT_SYSTEM_FOREGROUND) { layout(); return; }
    if (!window) return;
    if (object != OBJID_WINDOW) {
        // Client notifications from the taskbar's compatibility band may
        // arrive without any change to Shell_TrayWnd's outer bounds.
        if(object!=OBJID_CLIENT || !current_->trackRedraw_ || !current_->trayPid_)return;
        DWORD pid=0;
        if(!GetWindowThreadProcessId(window,&pid)||pid!=current_->trayPid_)return;
    }
    const auto root = GetAncestor(window, GA_ROOT);
    if (object==OBJID_WINDOW && (event == EVENT_OBJECT_LOCATIONCHANGE || event == EVENT_OBJECT_STATECHANGE) &&
        (root ? root : window) == GetForegroundWindow()) {
        changed();
    }
    wchar_t name[64]{};
    if (GetClassNameW(root ? root : window, name, 64) &&
        (!wcscmp(name, L"Shell_TrayWnd") || !wcscmp(name, L"Shell_SecondaryTrayWnd")))
        layout();
}
}  // namespace lume::platform::windows
