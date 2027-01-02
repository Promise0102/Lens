#include "platform/windows/application_tray.h"
#include "platform/windows/diagnostics/runtime_log.h"
#include "platform/windows/lume_window_ids.h"
#include "platform/windows/widget_ui/LumeWidgetMenu.h"
#include "platform/windows/lume_resource.h"
#include <shellapi.h>
#include <wtsapi32.h>
#include <utility>
namespace lume::platform::windows {
namespace {
constexpr UINT kTrayMessage = WM_APP + 41;
constexpr UINT_PTR kHeartbeatTimer = 0x7b5;
constexpr const wchar_t* kTrayClass = lume::window_ids::TrayClass;
}
std::optional<TrayAction> MapTrayCommand(UINT command) {
    if (command == 1) return TrayAction::Open;
    if (command == 2) return TrayAction::Exit;
    return std::nullopt;
}
bool ApplicationTray::AddIcon() {
    NOTIFYICONDATAW icon{};
    icon.cbSize = sizeof(icon); icon.hWnd = window_; icon.uID = 1;
    icon.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP; icon.uCallbackMessage = kTrayMessage;
    icon.hIcon = LoadIconW(GetModuleHandleW(nullptr), MAKEINTRESOURCEW(IDI_LUME_APP));
    lstrcpynW(icon.szTip, L"Lens", static_cast<int>(sizeof(icon.szTip)/sizeof(wchar_t)));
    return Shell_NotifyIconW(NIM_ADD, &icon) != FALSE;
}
bool ApplicationTray::ShowDiagnosticNotice(bool english) {
    if(!window_)return false;
    NOTIFYICONDATAW notice{};
    notice.cbSize=sizeof(notice);notice.hWnd=window_;notice.uID=1;
    notice.uFlags=NIF_INFO;notice.dwInfoFlags=NIIF_WARNING;
    lstrcpynW(notice.szInfoTitle,L"Lens",
        static_cast<int>(sizeof(notice.szInfoTitle)/sizeof(wchar_t)));
    lstrcpynW(notice.szInfo,english
        ?L"A desktop effect may not be working. Open Diagnostics & maintenance for details."
        :L"桌面效果可能未按设置生效，点击此处查看诊断与维护。",
        static_cast<int>(sizeof(notice.szInfo)/sizeof(wchar_t)));
    return Shell_NotifyIconW(NIM_MODIFY,&notice)!=FALSE;
}
bool ApplicationTray::ShowNotice(const std::wstring& title, const std::wstring& text) {
    if(!window_)return false;
    NOTIFYICONDATAW notice{};
    notice.cbSize=sizeof(notice);notice.hWnd=window_;notice.uID=1;
    notice.uFlags=NIF_INFO;notice.dwInfoFlags=NIIF_WARNING;
    lstrcpynW(notice.szInfoTitle,title.c_str(),static_cast<int>(sizeof(notice.szInfoTitle)/sizeof(wchar_t)));
    lstrcpynW(notice.szInfo,text.c_str(),static_cast<int>(sizeof(notice.szInfo)/sizeof(wchar_t)));
    return Shell_NotifyIconW(NIM_MODIFY,&notice)!=FALSE;
}
bool ApplicationTray::Create(HINSTANCE instance, std::function<void(TrayAction)> handler,
    std::function<void()> heartbeat, std::function<void()> invalidateTrayCache) {
    handler_ = std::move(handler);
    heartbeat_ = std::move(heartbeat);
    invalidateTrayCache_ = std::move(invalidateTrayCache);
    taskbarCreated_ = RegisterWindowMessageW(L"TaskbarCreated");
    if (!taskbarCreated_) diag::Log("dock-tray", "TaskbarCreated registration failed");
    WNDCLASSW wc{}; wc.hInstance=instance; wc.lpfnWndProc=WindowProc; wc.lpszClassName=kTrayClass;
    if (!RegisterClassW(&wc) && GetLastError()!=ERROR_CLASS_ALREADY_EXISTS) return false;
    window_=CreateWindowExW(WS_EX_TOOLWINDOW,kTrayClass,L"Lens",WS_POPUP,0,0,0,0,nullptr,nullptr,instance,this);
    if (!window_) return false;
    if (invalidateTrayCache_) {
        sessionNotifications_ = WTSRegisterSessionNotification(window_, NOTIFY_FOR_THIS_SESSION) != FALSE;
        if (!sessionNotifications_)
            diag::Log("dock-tray", "Session notification registration failed, win32=" + std::to_string(GetLastError()));
    }
    if(heartbeat_)SetTimer(window_,kHeartbeatTimer,5000,nullptr);
    return AddIcon();
}
ApplicationTray::~ApplicationTray() {
    if (!window_) return;
    if (sessionNotifications_) WTSUnRegisterSessionNotification(window_);
    NOTIFYICONDATAW icon{}; icon.cbSize=sizeof(icon); icon.hWnd=window_; icon.uID=1;
    Shell_NotifyIconW(NIM_DELETE,&icon); DestroyWindow(window_);
}
LRESULT CALLBACK ApplicationTray::WindowProc(HWND hwnd,UINT message,WPARAM wparam,LPARAM lparam) {
    if(message==WM_NCCREATE) SetWindowLongPtrW(hwnd,GWLP_USERDATA,reinterpret_cast<LONG_PTR>(reinterpret_cast<CREATESTRUCTW*>(lparam)->lpCreateParams));
    auto* self=reinterpret_cast<ApplicationTray*>(GetWindowLongPtrW(hwnd,GWLP_USERDATA));
    if (!self) return DefWindowProcW(hwnd,message,wparam,lparam);
    if (self->taskbarCreated_ && message == self->taskbarCreated_) {
        if (self->invalidateTrayCache_) self->invalidateTrayCache_();
        self->AddIcon();
        return 0;
    }
    if (message == WM_WTSSESSION_CHANGE && self->invalidateTrayCache_) {
        switch (wparam) {
        case WTS_SESSION_LOCK:
        case WTS_SESSION_UNLOCK:
        case WTS_SESSION_LOGOFF:
        case WTS_CONSOLE_DISCONNECT:
        case WTS_CONSOLE_CONNECT:
        case WTS_REMOTE_DISCONNECT:
        case WTS_REMOTE_CONNECT:
            self->invalidateTrayCache_();
            break;
        }
        return 0;
    }
    if(message==WM_TIMER&&wparam==kHeartbeatTimer) {
        if(self->heartbeat_)self->heartbeat_();
        return 0;
    }
    if (message == lume::window_ids::TrayOpenMessage) { if (self->handler_) self->handler_(TrayAction::Open); return 0; }
    if (message == kTrayMessage) {
        if (lparam == WM_LBUTTONDBLCLK) { if(self->handler_) self->handler_(TrayAction::Open); }
        else if(lparam == NIN_BALLOONUSERCLICK) { if(self->handler_) self->handler_(TrayAction::OpenDiagnostics); }
        else if(lparam == WM_RBUTTONUP || lparam == WM_CONTEXTMENU) {
            POINT point{}; GetCursorPos(&point); SetForegroundWindow(hwnd);
            const UINT result=LumeWidgetMenu::ShowItems(hwnd,point,
                {{L"打开 Lens",1},{L"",0},{L"退出 Lens",2}},true,LumeWidgetMenu::Scope::Application);
            PostMessageW(hwnd,WM_NULL,0,0);
            if (self->handler_) {
                if (const auto action = MapTrayCommand(result)) self->handler_(*action);
            }
        }
        return 0;
    }
    return DefWindowProcW(hwnd,message,wparam,lparam);
}
}
