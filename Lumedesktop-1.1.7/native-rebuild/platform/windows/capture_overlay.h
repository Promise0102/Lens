#pragma once
#include <windows.h>
#include <cwchar>
#include <initializer_list>

namespace lume::platform::windows::capture_overlay {
// A selection surface can be an opaque popup containing a desktop snapshot.
// WS_EX_LAYERED alone cannot tell it apart from a borderless application.
enum class Source { Other, Host, Tool, Chat, SnowShot };
inline Source Image(const wchar_t* path) {
    if (!path) return Source::Other;
    const wchar_t* name=path;
    for (const auto* at=path; *at; ++at) if (*at==L'\\'||*at==L'/') name=at+1;
    // The desktop Qt release uses snow_shot.exe. Earlier packages and
    // Mini use different separators, so compare entire basenames only.
    for (const auto* exe : {L"snow_shot.exe",L"snow-shot.exe",L"SnowShot.exe",L"Snow Shot.exe",
                            L"snow_shot_mini.exe",L"snow-shot-mini.exe",L"SnowShotMini.exe",L"Snow Shot Mini.exe"})
        if (!_wcsicmp(name,exe)) return Source::SnowShot;
    for (const auto* exe : {L"ScreenClippingHost.exe",L"ScreenClipping.exe",L"QQScreenShot.exe",
                            L"WeChatScreenShot.exe",L"WeixinScreenShot.exe",L"TXScreenCapture.exe"})
        if (!_wcsicmp(name,exe)) return Source::Host;
    for (const auto* exe : {L"SnippingTool.exe",L"ScreenSketch.exe",L"Snipaste.exe",L"PixPin.exe",
                            L"ShareX.exe",L"Greenshot.exe",L"Lightshot.exe",L"flameshot.exe",L"FSCapture.exe"})
        if (!_wcsicmp(name,exe)) return Source::Tool;
    for (const auto* exe : {L"QQ.exe",L"QQNT.exe",L"TIM.exe",L"WeChat.exe",L"Weixin.exe",
                            L"WeChatAppEx.exe",L"WeixinAppEx.exe"})
        if (!_wcsicmp(name,exe)) return Source::Chat;
    return Source::Other;
}
inline bool SelectionClass(const wchar_t* name) {
    if (!name || !*name) return false;
    for (const auto* cls : {L"LumeScreenshotEditor",L"ScreenClippingHost",L"ScreenClippingHostWindow",
                            L"SnippingOverlay",L"ScreenCaptureWnd",L"ScreenShotWnd",L"WeChatScreenShotWnd",
                            L"WeChatScreenShotWindow",L"WeixinScreenShotWnd",L"QQScreenShotWnd"})
        if (!_wcsicmp(name,cls)) return true;
    return false;
}
inline bool Candidate(DWORD style,DWORD exStyle) {
    if (style & WS_CHILD) return false;
    return (style&WS_POPUP) || (exStyle&(WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE|WS_EX_TOPMOST)) ||
           !(style & (WS_CAPTION|WS_THICKFRAME));
}
inline bool Matches(Source source,DWORD style,DWORD exStyle,const wchar_t* cls) {
    if (!Candidate(style,exStyle)) return false;
    if (SelectionClass(cls) || source==Source::Host) return true;
    // Qt may keep non-client style bits on a frameless tool window.
    // Snow Shot's selector is also shown with WA_ShowWithoutActivating.
    if(source==Source::SnowShot){
        const bool overlay=(exStyle&(WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE))!=0;
        const bool frameless=(style&WS_CAPTION)!=WS_CAPTION;
        return (overlay&&((exStyle&WS_EX_TOPMOST)||frameless)) ||
               (frameless&&(style&WS_POPUP));
    }
    // A normal editor, chat window, or an ordinary game still occludes.
    if ((style&WS_CAPTION)==WS_CAPTION) return false;
    if (source==Source::Tool) return true;
    if (source!=Source::Chat || (exStyle&WS_EX_APPWINDOW)) return false;
    return (exStyle & (WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE)) ||
           ((style&WS_POPUP) && (exStyle&WS_EX_TOPMOST));
}

// Query only the owner of a candidate HWND. Cache classifications, never paths,
// titles or process handles. Window styles and class are rechecked every time.
inline Source ProcessSource(DWORD pid) {
    struct Slot { DWORD pid=0; ULONGLONG expires=0; Source source=Source::Other; };
    static thread_local Slot cache[16];
    static thread_local unsigned next=0;
    const ULONGLONG now=GetTickCount64();
    for (const auto& item : cache)
        if (item.pid==pid && now<item.expires) return item.source;
    Source source=Source::Other;
    if (HANDLE process=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,FALSE,pid)) {
        wchar_t path[1024]{};
        DWORD length=ARRAYSIZE(path);
        if (QueryFullProcessImageNameW(process,0,path,&length)) source=Image(path);
        CloseHandle(process);
    }
    cache[next++%ARRAYSIZE(cache)]={pid,now+2000,source};
    return source;
}
inline bool IsSelection(HWND window,DWORD pid,DWORD exStyle) {
    if (!window || !pid) return false;
    const auto style=static_cast<DWORD>(GetWindowLongPtrW(window,GWL_STYLE));
    if (!Candidate(style,exStyle)) return false;
    wchar_t cls[96]{};
    GetClassNameW(window,cls,ARRAYSIZE(cls));
    if (SelectionClass(cls)) return true;
    return pid!=GetCurrentProcessId() && Matches(ProcessSource(pid),style,exStyle,nullptr);
}
inline bool IsSelection(HWND window) {
    if (!window) return false;
    DWORD pid=0;
    GetWindowThreadProcessId(window,&pid);
    return IsSelection(window,pid,static_cast<DWORD>(GetWindowLongPtrW(window,GWL_EXSTYLE)));
}
} // namespace lume::platform::windows::capture_overlay
