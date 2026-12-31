#include "platform/windows/dynamic_island/notification_receiver.h"
#include "platform/windows/diagnostics/runtime_log.h"
#include "platform/windows/brim_bridge.h"
#include <windows.h>
#include <appmodel.h>
#include <dwmapi.h>
#include <wintrust.h>
#include <softpub.h>
#include <wincrypt.h>
#pragma comment(lib,"wintrust.lib")
#pragma comment(lib,"crypt32.lib")
#include <ole2.h>
#include <uiautomation.h>
#include <array>
#include <optional>
#include <shldisp.h>
#include <wrl/client.h>
#include <winrt/base.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.ApplicationModel.h>
#include <winrt/Windows.UI.Notifications.h>
#include <winrt/Windows.UI.Notifications.Management.h>
#include <algorithm>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <cstdint>
#include <cstdio>
#include <cwctype>
#include <deque>
#include <functional>
#include <mutex>
#include <unordered_set>
#include <utility>

namespace lume::platform::windows {
namespace {
using namespace winrt::Windows::UI::Notifications;
using namespace winrt::Windows::UI::Notifications::Management;
using Access = UserNotificationListenerAccessStatus;
constexpr std::size_t MaxPending = 20, MaxBaseline = 1024;
constexpr UINT WakeMessage = WM_APP + 0x361;
bool Same(const NotificationReceiverOptions& a, const NotificationReceiverOptions& b) {
    return a.enabled == b.enabled && a.qq == b.qq && a.wechat == b.wechat && a.preview == b.preview &&
        a.wechatSummaries == b.wechatSummaries && a.ai == b.ai;
}
bool Listening(const NotificationReceiverOptions& o) { return o.enabled && (o.qq || o.wechat || o.ai); }
bool PackageIdentity() {
    UINT32 length = 0;
    return GetCurrentPackageFullName(&length, nullptr) == ERROR_INSUFFICIENT_BUFFER;
}
std::wstring Lower(std::wstring_view value) {
    std::wstring result(value);
    std::transform(result.begin(), result.end(), result.begin(), [](wchar_t c) { return static_cast<wchar_t>(std::towlower(c)); });
    return result;
}
std::wstring Executable(HWND window) {
    DWORD processId = 0;
    GetWindowThreadProcessId(window, &processId);
    if (!processId || processId == GetCurrentProcessId()) return {};
    const auto process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, processId);
    if (!process) return {};
    wchar_t path[32768]; DWORD length = static_cast<DWORD>(std::size(path));
    const bool ok = QueryFullProcessImageNameW(process, 0, path, &length) != FALSE;
    CloseHandle(process);
    return ok ? std::wstring(path, length) : std::wstring{};
}
bool ApplicationWindow(HWND window, std::string_view source) {
    if (!IsWindow(window) || GetAncestor(window, GA_ROOT) != window) return false;
    const auto path = Executable(window);
    if (source == "wechat") return IsWeChatExecutablePath(path);
    return source == "qq" && IsQQExecutablePath(path);
}
struct ShellProperty {
    VARIANT value{};
    ~ShellProperty() { VariantClear(&value); }
    std::wstring Read(FolderItem2& item, const wchar_t* name) {
        const auto key = SysAllocString(name);
        if (!key) return {};
        const auto result = item.ExtendedProperty(key, &value);
        SysFreeString(key);
        if (FAILED(result) || value.vt != VT_BSTR || !value.bstrVal) return {};
        return std::wstring(value.bstrVal, SysStringLen(value.bstrVal));
    }
};
bool OpenInstalledApp(std::string_view source) {
    using Microsoft::WRL::ComPtr;
    // Use the same per-user application entries that Windows Start exposes.
    // Resolve the target locally since the copied notification contains no launch data.
    const auto initialized = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    if (FAILED(initialized)) return false;
    struct Apartment { ~Apartment() { CoUninitialize(); } } apartment;
    CLSID shellClass{};
    ComPtr<IShellDispatch> shell;
    if (FAILED(CLSIDFromProgID(L"Shell.Application", &shellClass)) ||
        FAILED(CoCreateInstance(shellClass, nullptr, CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER,
                                IID_PPV_ARGS(&shell)))) return false;
    ShellProperty name;
    name.value.vt = VT_BSTR;
    name.value.bstrVal = SysAllocString(L"shell:AppsFolder");
    ComPtr<Folder> directory;
    ComPtr<FolderItems> items;
    long count = 0;
    if (!name.value.bstrVal || FAILED(shell->NameSpace(name.value, &directory)) || !directory ||
        FAILED(directory->Items(&items)) || !items || FAILED(items->get_Count(&count))) return false;
    for (long i = 0; i < count && i < 4096; ++i) {
        VARIANT index{};
        index.vt = VT_I4;
        index.lVal = i;
        ComPtr<FolderItem> item;
        ComPtr<FolderItem2> properties;
        if (FAILED(items->Item(index, &item)) || !item || FAILED(item.As(&properties))) continue;
        const auto identity = ShellProperty{}.Read(*properties.Get(), L"System.AppUserModel.ID");
        if (identity.empty() || (source == "qq" && !IsQQNotificationSource(identity))) continue;
        const auto target = ShellProperty{}.Read(*properties.Get(), L"System.Link.TargetParsingPath");
        if (!MatchesInstalledNotificationApp(source, identity, target)) continue;
        const auto attributes = GetFileAttributesW(target.c_str());
        if (attributes == INVALID_FILE_ATTRIBUTES || (attributes & FILE_ATTRIBUTE_DIRECTORY)) continue;
        VARIANT defaultVerb{};
        defaultVerb.vt = VT_ERROR;
        defaultVerb.scode = DISP_E_PARAMNOTFOUND;
        return SUCCEEDED(properties->InvokeVerb(defaultVerb));
    }
    return false;
}
std::string AccessName(Access access) {
    return access == Access::Allowed ? "connected" : access == Access::Denied ? "denied" : "access-required";
}
}

bool IsWeChatNotificationSource(std::wstring_view id) {
    if(id==L"WeChat"||id==L"Weixin"||id==L"Tencent.WeChat"||id==L"Tencent.Weixin"||
       id==L"TencentWeChatLimited.WeChatUWP_sdtnhv12zgd7a!App")return true;
    return MatchesInstalledNotificationApp("wechat",id,id);
}
bool IsQQNotificationSource(std::wstring_view identity) {
    // Desktop Windows can identify a sender by its local executable instead
    // of its registered AUMID. Never match a display name or a substring.
    return identity == L"QQ" || MatchesInstalledNotificationApp("qq",identity,identity);
}
bool IsQQExecutablePath(std::wstring_view path) {
    if (path.empty() || path.size() > 32767) return false;
    const auto slash = path.find_last_of(L"\\/");
    return Lower(path.substr(slash == std::wstring_view::npos ? 0 : slash + 1)) == L"qq.exe";
}
bool IsWeChatExecutablePath(std::wstring_view path) {
    if (path.empty() || path.size() > 32767) return false;
    const auto slash = path.find_last_of(L"\\/");
    const auto name = Lower(path.substr(slash == std::wstring_view::npos ? 0 : slash + 1));
    return name == L"wechat.exe" || name == L"weixin.exe";
}
bool MatchesInstalledNotificationApp(std::string_view source, std::wstring_view identity, std::wstring_view target) {
    // A desktop shortcut has an absolute local executable target. Accept a
    // DOS path and reject notification URLs, arguments and remote shares.
    if (target.size() < 4 || target.size() > 32767 || target[1] != L':' || target[2] != L'\\' ||
        !((target[0] >= L'A' && target[0] <= L'Z') || (target[0] >= L'a' && target[0] <= L'z')) ||
        target.find_first_of(L":<>|\"*?\r\n", 2) != std::wstring_view::npos ||
        target.find(L"\\..\\") != std::wstring_view::npos || target.find(L"\\.\\") != std::wstring_view::npos ||
        target.find(L'/') != std::wstring_view::npos || target.find(L'\0') != std::wstring_view::npos ||
        identity.find(L'\0') != std::wstring_view::npos)
        return false;
    if (source == "qq") return IsQQExecutablePath(target) && (identity == L"QQ" || Lower(identity) == Lower(target));
    return source == "wechat" && IsWeChatExecutablePath(target) && Lower(identity) == Lower(target);
}
QQNotificationChannel SelectQQNotificationChannel(bool enabled, bool /*packaged*/,
                                                  QQNotificationAccess access, bool systemUsable) {
    if (!enabled) return QQNotificationChannel::Disabled;
    if (access == QQNotificationAccess::Allowed && systemUsable) return QQNotificationChannel::System;
    // Shell attention reports no notification text. It remains usable without
    // requesting or overriding Windows notification-listener permission.
    return QQNotificationChannel::Attention;
}
void QQNotificationDeduplicator::Reset(std::int64_t listeningSince) {
    since_ = listeningSince; discardedThrough_ = 0; order_.clear(); seen_.clear(); versions_.clear();
}
bool QQNotificationDeduplicator::CanAccept(std::uint32_t id, std::int64_t creationTime) const {
    if (creationTime < since_ || creationTime <= discardedThrough_) return false;
    const auto key = std::to_string(id) + ":" + std::to_string(creationTime);
    if (seen_.count(key)) return false;
    return order_.size() < Capacity || creationTime > std::max(discardedThrough_, order_.front().second);
}
bool QQNotificationDeduplicator::Accept(std::uint32_t id, std::int64_t creationTime) {
    if (!CanAccept(id, creationTime)) return false;
    const auto key = std::to_string(id) + ":" + std::to_string(creationTime);
    if (order_.size() == Capacity) {
        discardedThrough_ = std::max(discardedThrough_, order_.front().second);
        versions_.erase(order_.front().first);seen_.erase(order_.front().first);order_.pop_front();
        if (creationTime <= discardedThrough_) return false;
    }
    seen_.insert(key); order_.emplace_back(key, creationTime); return true;
}

bool QQNotificationDeduplicator::CanRefresh(std::uint32_t id,std::int64_t creationTime) const{
    return creationTime>=since_&&creationTime>discardedThrough_&&
        versions_.count(std::to_string(id)+":"+std::to_string(creationTime))!=0;
}
bool QQNotificationDeduplicator::AcceptVersion(std::uint32_t id,std::int64_t creationTime,std::size_t hash){
    const auto key=std::to_string(id)+":"+std::to_string(creationTime);
    auto old=versions_.find(key);
    if(old!=versions_.end()){
        if(!hash||old->second==hash||creationTime<since_||creationTime<=discardedThrough_)return false;
        old->second=hash;return true;
    }
    if(!Accept(id,creationTime))return false;
    versions_.emplace(key,hash);return true;
}

// Titles and bodies are bounded in UTF-16 code units. Distinct Windows toast
// elements can legitimately repeat. Only dedupe overlapping UIA text nodes.
namespace popup {
using View = std::wstring_view;
using Microsoft::WRL::ComPtr;
constexpr std::size_t TitleLimit=256, BodyLimit=8192;
bool Selected(const NotificationReceiverOptions& o,std::string_view source) {
    return o.enabled && ((source=="qq" && o.qq) || (source=="wechat" && o.wechat) || (source=="ai" && o.ai));
}
// Based on BrimDeck's WindowsNoticeApps AI categories. Match a desktop ID
// or a complete package family, never an arbitrary title or a browser tab.
View AiName(View id){
    const auto bang=id.find(L'!');
    if(bang!=id.npos){
        const auto app=id.substr(bang+1);
        if(app.empty()||app.size()>64||app.find_first_not_of(
           L"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.-")!=View::npos)return {};
        const auto family=id.substr(0,bang);
        if(family==L"OpenAI.Codex_2p2nqsd0c76g0")return L"Codex";
        if(family==L"OpenAI.ChatGPT-Desktop_2p2nqsd0c76g0")return L"ChatGPT";
        if(family==L"Claude_pzs8sxrjxfjjc")return L"Claude";
        return {};
    }
    if(id==L"Codex"||id==L"OpenAI.Codex")return L"Codex";
    if(id==L"ChatGPT"||id==L"OpenAI.ChatGPT"||id==L"OpenAI.ChatGPT-Desktop")return L"ChatGPT";
    if(id==L"Claude"||id==L"Anthropic.Claude"||id==L"com.squirrel.claude.Claude")return L"Claude";
    if(id==L"Cursor"||id==L"Anysphere.Cursor")return L"Cursor";
    if(id==L"Gemini"||id==L"com.google.gemini.windows")return L"Gemini";
    return {};
}
std::string Source(const NotificationReceiverOptions& o,View id) {
    if (o.enabled && o.qq && IsQQNotificationSource(id)) return "qq";
    if (o.enabled && o.wechat && IsWeChatNotificationSource(id)) return "wechat";
    if (o.enabled && o.ai && !AiName(id).empty()) return "ai";
    return {};
}
bool IsUnlocked(){
    const auto desktop=OpenInputDesktop(0,FALSE,DESKTOP_READOBJECTS);
    if(!desktop)return false;
    wchar_t name[40]{}; DWORD bytes=0;
    const bool ok=GetUserObjectInformationW(desktop,UOI_NAME,name,sizeof(name),&bytes)&&!_wcsicmp(name,L"Default");
    CloseDesktop(desktop);return ok;
}
bool Preview(const NotificationReceiverOptions& o,bool denied,bool unlocked){
    return Listening(o) && o.preview && !denied && unlocked;
}
bool HeaderOnly(const NotificationReceiverOptions& o,bool denied,bool system){
    return Listening(o)&&!o.preview&&!denied&&!system;
}
std::wstring Clean(View text,std::size_t maximum) {
    std::wstring value;
    for(std::size_t i=0;i<text.size();++i){
        if(value.size()>=maximum)break;
        auto c=text[i];
        if(c==L'\r'){
            if(i+1<text.size()&&text[i+1]==L'\n')continue;
            c=L'\n';
        }
        if((c<32&&c!=L'\n')||c==127||(c>=0x202a&&c<=0x202e)||(c>=0x2066&&c<=0x2069))c=L' ';
        if(value.empty()&&std::iswspace(c))continue;
        value.push_back(c);
    }
    while(!value.empty()&&std::iswspace(value.back()))value.pop_back();
    if(!value.empty()&&value.back()>=0xd800&&value.back()<=0xdbff)value.pop_back();
    return value;
}
using Json=nlohmann::json;
std::wstring Field(const Json& item,const char* name,std::size_t limit){
    auto it=item.find(name);
    if(it==item.end()||!it->is_string())return {};
    const auto& utf8=it->get_ref<const std::string&>();
    return utf8.size()<=4*limit?Clean(winrt::to_hstring(utf8),limit):std::wstring{};
}
struct Content{
    std::wstring title,body,last;
    std::vector<std::string> rows;
    void Add(View raw,bool heading,bool sameBounds=false){
        auto line=Clean(raw,BodyLimit);
        if(line.empty()||(sameBounds&&line==last))return;
        last=line;
        rows.emplace_back(winrt::to_string(line));
        if(heading&&title.empty()&&body.empty()&&line.size()<=TitleLimit){title=std::move(line);return;}
        if(body.size()+1>=BodyLimit)return;
        if(!body.empty())body+=L'\n';
        body+=Clean(line,BodyLimit-body.size());
    }
    void Publish(ReceivedIslandNotification& dest){
        // An unlabelled single line can itself be the entire message.
        if(body.empty()){body=std::move(title);title.clear();}
        dest.title=std::move(title);dest.body=std::move(body);
    }
    // Only previously identified, opted-in sources reach this function.
    // Preserve row boundaries, including repeated text, for WindowsNoticeApps.
    void PublishToast(ReceivedIslandNotification& dest,View id,View name){
        if(!rows.empty()){
            const auto result=InvokeBrim({{"op","toast"},{"appId",winrt::to_string(id)},
                                          {"name",winrt::to_string(name)},{"lines",rows}});
            if(result.contains("source")&&result["source"]==dest.source){
                auto heading=Field(result,"title",TitleLimit),message=Field(result,"body",BodyLimit);
                if(!message.empty()||(!heading.empty()&&rows.size()==1)){
                    dest.title=std::move(heading);dest.body=std::move(message);return;
                }
            }
        }
        Publish(dest);
    }
};
void LabelAi(ReceivedIslandNotification& notice,View app){
    if(notice.source=="ai"&&!app.empty())notice.app=app;
    if(notice.source!="ai"||app.empty()||notice.title==app||(notice.title.empty()&&notice.body.empty()))return;
    std::wstring title{app};
    if(!notice.title.empty()){
        title+=L" · ";
        if(title.size()+notice.title.size()<=TitleLimit)title+=notice.title;
        else{
            notice.body=Clean(notice.title+L"\n"+notice.body,BodyLimit);
            title=app;
        }
    }
    notice.title=std::move(title);
}
std::string VisibleApp(View identity) {
    if(identity==L"微信"||identity==L"WeChat"||identity==L"Weixin")return "wechat";
    if(identity==L"QQ"||identity==L"腾讯QQ"||identity==L"腾讯 QQ")return "qq";
    if(!identity.empty()&&AiName(identity)==identity)return "ai";
    return {};
}
bool AccessRevoked(bool available,bool oldDenied,bool allowed,bool denied){
    return (available&&(!allowed||denied))||(denied&&!oldDenied);
}
// WeChat's accessible list has its own separate consent.
bool SummaryAllowed(const NotificationReceiverOptions& o,bool unlocked){
    return o.enabled&&o.wechat&&o.wechatSummaries&&o.preview&&unlocked;
}
bool Digits(View text){
    return !text.empty()&&std::all_of(text.begin(),text.end(),[](wchar_t c){return c>=L'0'&&c<=L'9';});
}
void Normalize(ReceivedIslandNotification& notice){
    if(notice.source=="ai")return;
    auto& title=notice.title;auto& body=notice.body;
    if(VisibleApp(title)==notice.source||title==L"QQ 通知"||title==L"微信通知")title.clear();
    if(title.empty()&&!body.empty()){
        const auto newline=body.find(L'\n');
        const auto at=body.find_first_of(L"：:");
        if(newline!=body.npos&&newline<=64&&newline&&newline<at){
            title=Clean(View(body).substr(0,newline),TitleLimit);
            body=Clean(View(body).substr(newline+1),BodyLimit);
        }else if(at!=body.npos&&at>0&&at<=64&&at+1<body.size()&&
            (body[at]==L'：'||body[at+1]==L' ')&&!Digits(View(body).substr(0,at))){
            auto sender=Clean(View(body).substr(0,at),TitleLimit);
            if(!sender.empty()&&VisibleApp(sender).empty()){
                title=std::move(sender);body=Clean(View(body).substr(at+1),BodyLimit);
            }
        }
    }
    if(!title.empty()&&body.size()>title.size()+1&&View(body).substr(0,title.size())==title&&
       (body[title.size()]==L'：'||body[title.size()]==L':'))
        body=Clean(View(body).substr(title.size()+1),BodyLimit);
    // QQ group summaries sometimes provide sender and text as distinct rows.
    const auto newline=body.find(L'\n');
    if(notice.source=="qq"&&!title.empty()&&title.find(L'群')!=title.npos&&newline!=body.npos&&newline>0&&newline<=18&&
       body.find_first_of(L":：。！？!? ")>=newline)body[newline]=L'：';
}
bool Placeholder(const ReceivedIslandNotification& item){
    if(!item.title.empty()&&VisibleApp(item.title).empty())return false;
    return item.body.empty()||item.body==L"收到一条新消息"||item.body==L"你有一条新消息"||
           item.body==L"有新消息"||item.body==L"New message"||item.body==L"You have a new message";
}
std::size_t Fingerprint(const ReceivedIslandNotification& item){
    if(item.title.empty()&&item.body.empty())return 0;
    auto value=std::hash<std::wstring>{}(item.title+L"\n"+item.body);
    return value?value:1u;
}
enum class Origin{System,Popup,Summary,Attention};
// A single popup HWND can be reused while still visible. A growing preview
// updates the same row, a new sender or unrelated text must get its own ID.
// Keep hashes only, not a second copy of the sender or chat content.
struct BannerVersion {
    std::size_t heading=0,body=0,length=0;
    std::uint64_t label=0;
    std::string source;
    bool Update(const ReceivedIslandNotification& item,std::uint64_t& serial){
        if(item.title.empty()&&item.body.empty())return false;
        const std::hash<View> hash;
        const auto nextHeading=hash(item.title),nextBody=hash(item.body);
        if(source!=item.source){source=item.source;label=0;}
        if(label&&heading==nextHeading&&body==nextBody)return false;
        const bool extended=heading==nextHeading&&item.body.size()>length&&
            hash(View(item.body).substr(0,length))==body;
        const bool filled=heading==hash(View{})&&body==nextHeading&&!item.title.empty();
        if(!label||(!extended&&!filled))label=++serial;
        heading=nextHeading;body=nextBody;length=item.body.size();
        return true;
    }
};
struct Recent{
    struct Stamp{std::size_t hash;unsigned origins;ULONGLONG at;};
    std::deque<Stamp> recent;
    bool Accept(std::size_t hash,Origin origin,ULONGLONG now){
        if(!hash)return true;
        while(!recent.empty()&&now-recent.front().at>3000)recent.pop_front();
        // Match each occurrence once per channel. A second identical message
        // from the same app is real even if its other channel arrives late.
        const unsigned bit=1u<<static_cast<unsigned>(origin);
        for(auto& old:recent)if(old.hash==hash&&!(old.origins&bit)){
            old.origins|=bit;return false;
        }
        if(recent.size()==16)recent.pop_front();
        recent.push_back({hash,bit,now});return true;
    }
};
bool PopupClass(View cls){
    for(View value:{L"WeChatNotificationWnd",L"WeChatNotifyWnd",L"WeChatToastWnd",L"WeixinNotificationWnd",
          L"WeixinNotifyWnd",L"QQNotificationWnd",L"QQNotifyWnd",L"MessageNotificationWindow",
          L"NotificationPopup",L"NotificationWindow",L"MessageToast",L"ToastWindow",L"ToastWnd",
          L"ChatMessageNotification",L"MessageTipWindow",L"NewMessageNotification"})
        if(cls==value)return true;
    return false;
}
bool IsSystemHost(View path){
    wchar_t win[MAX_PATH]{};const auto len=GetWindowsDirectoryW(win,MAX_PATH);
    if(!len||len>=MAX_PATH)return false;
    const auto normalized=Lower(path),base=Lower(win);
    if(normalized==base+L"\\system32\\shellhost.exe")return true;
    if(normalized.rfind(base+L"\\systemapps\\",0)!=0)return false;
    const auto pos=normalized.find_last_of(L'\\');
    return normalized.substr(pos+1)==L"shellexperiencehost.exe"||normalized.substr(pos+1)==L"shellhost.exe";
}
struct Surface{
    HWND window=nullptr;DWORD pid=0;
    std::string source;
    bool shell=false,explicitPopup=false;
    RECT rect{};
    bool Valid()const{
        DWORD owner=0,cloaked=0;
        if(!IsWindowVisible(window)||IsIconic(window)||GetAncestor(window,GA_ROOT)!=window||
           !GetWindowThreadProcessId(window,&owner)||owner!=pid||
           (SUCCEEDED(DwmGetWindowAttribute(window,DWMWA_CLOAKED,&cloaked,sizeof(cloaked)))&&cloaked))return false;
        RECT current{};return GetWindowRect(window,&current)&&EqualRect(&current,&rect);
    }
};
// A Windows-hosted toast can be a CoreWindow without WS_POPUP or
// WS_EX_TOOLWINDOW. Keep the stricter geometry for application windows.
bool ShellGeometry(int width,int height,unsigned dpi,LONG_PTR style,LONG_PTR ex){
    return !(style&WS_CHILD)&&(ex&WS_EX_TOPMOST)&&!(ex&WS_EX_APPWINDOW)&&
        width>=120&&height>=36&&width*96LL<=740LL*dpi&&height*96LL<=510LL*dpi;
}
bool Geometry(int width,int height,unsigned dpi,LONG_PTR style,LONG_PTR ex){
    return ShellGeometry(width,height,dpi,style,ex)&&(style&WS_POPUP)&&(ex&(WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE));
}
bool ShellClass(View cls){
    return cls==L"Windows.UI.Core.CoreWindow"||cls==L"ToastView"||cls==L"ToastWnd"||
        cls==L"Xaml_WindowedPopupClass"||cls==L"Windows.UI.Composition.DesktopWindowContentBridge";
}
struct VisibleWindows{
    const NotificationReceiverOptions& current;
    std::vector<Surface> surfaces;
    static BOOL CALLBACK Visit(HWND w,LPARAM arg)noexcept{
        auto& self=*reinterpret_cast<VisibleWindows*>(arg);
        try{
            Surface s;s.window=w;
            if(!IsWindowVisible(w)||IsIconic(w)||!GetWindowRect(w,&s.rect))return TRUE;
            const auto ex=GetWindowLongPtrW(w,GWL_EXSTYLE);
            const auto style=GetWindowLongPtrW(w,GWL_STYLE);
            const auto width=s.rect.right-s.rect.left,height=s.rect.bottom-s.rect.top;
            const auto dpi=std::max(96u,GetDpiForWindow(w));
            if(!ShellGeometry(width,height,dpi,style,ex)||!MonitorFromRect(&s.rect,MONITOR_DEFAULTTONULL))return TRUE;
            if(!GetWindowThreadProcessId(w,&s.pid)||s.pid==GetCurrentProcessId()||!s.Valid())return TRUE;
            DWORD ours=0,theirs=0;
            if(!ProcessIdToSessionId(GetCurrentProcessId(),&ours)||!ProcessIdToSessionId(s.pid,&theirs)||ours!=theirs)return TRUE;
            const auto exe=Executable(w);
            wchar_t className[128]{};
            if(!GetClassNameW(w,className,128))return TRUE;
            const View cls(className);
            if(ShellClass(cls)&&IsSystemHost(exe))s.shell=true;
            else if(!self.current.preview||!Geometry(width,height,dpi,style,ex))return TRUE;
            else if(IsWeChatExecutablePath(exe))s.source="wechat";
            else if(IsQQExecutablePath(exe))s.source="qq";
            else return TRUE;
            if(!s.shell&&!Selected(self.current,s.source))return TRUE;
            s.explicitPopup=PopupClass(cls);
            if(!s.shell&&!s.explicitPopup&&!(ex&WS_EX_NOACTIVATE))return TRUE;
            self.surfaces.push_back(std::move(s));
            return self.surfaces.size()<12;
        }catch(...){return TRUE;}
    }
};
struct String{
    BSTR data=nullptr;
    ~String(){SysFreeString(data);}
    View Get()const{return data?View(data,SysStringLen(data)):View{};}
};
bool Header(View id) {
    return id==L"AppName"||id==L"AppNameTextBlock"||id==L"AppDisplayName"||
        id==L"ToastAppName"||id==L"ApplicationName"||id==L"AttributionAppName"||
        id==L"AppDisplayNameTextBlock"||id==L"ToastAppNameTextBlock"||id==L"AppNameText";
}
bool Center(View id){
    return id==L"ActionCenter"||id==L"NotificationCenter"||id==L"ActionCenterView"||id==L"NotificationCenterView";
}
constexpr View ToastContainers[]={L"ToastView",L"ToastNotificationView",L"ToastNotification",L"ToastContentView",L"ToastContent"};
bool ShellToast(View name){
    return std::find(std::begin(ToastContainers),std::end(ToastContainers),name)!=std::end(ToastContainers);
}
struct VisibleReader{
    ComPtr<IUIAutomation> api;
    ComPtr<IUIAutomationCondition> texts;
    ComPtr<IUIAutomationCacheRequest> geometry;
    bool Initialize(){
        if(geometry)return true;
        if(FAILED(CoCreateInstance(__uuidof(CUIAutomation8),nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(&api)))||!api)return false;
        ComPtr<IUIAutomation2> limits;
        if(SUCCEEDED(api.As(&limits))&&limits){limits->put_ConnectionTimeout(160);limits->put_TransactionTimeout(180);}
        VARIANT t{};t.vt=VT_I4;t.lVal=UIA_TextControlTypeId;
        if(FAILED(api->CreatePropertyCondition(UIA_ControlTypePropertyId,t,&texts)))return false;
        ComPtr<IUIAutomationCacheRequest> cache;
        if(FAILED(api->CreateCacheRequest(&cache)))return false;
        for(auto p:{UIA_AutomationIdPropertyId,UIA_IsOffscreenPropertyId,UIA_IsPasswordPropertyId,UIA_BoundingRectanglePropertyId})
            if(FAILED(cache->AddProperty(p)))return false;
        geometry=std::move(cache);return true;
    }
    // Different Windows builds wrap the toast in a CoreWindow. Match only a
    // single known container, taking the outer toast before its content.
    bool FindToast(ComPtr<IUIAutomationElement>& root){
        for(const auto name:ToastContainers){
            ComPtr<IUIAutomationCondition> filter;
            for(auto property:{UIA_ClassNamePropertyId,UIA_AutomationIdPropertyId}){
                String value;value.data=SysAllocString(name.data());
                VARIANT v{};v.vt=VT_BSTR;v.bstrVal=value.data;
                ComPtr<IUIAutomationCondition> part,joined;
                if(!value.data||FAILED(api->CreatePropertyCondition(property,v,&part)))return false;
                if(!filter)filter=std::move(part);
                else{if(FAILED(api->CreateOrCondition(filter.Get(),part.Get(),&joined)))return false;filter=std::move(joined);}
            }
            ComPtr<IUIAutomationElementArray> cards;int n=0;
            if(FAILED(root->FindAll(TreeScope_Descendants,filter.Get(),&cards))||!cards||
               FAILED(cards->get_Length(&n))||n>1)return false;
            if(n==1)return SUCCEEDED(cards->GetElement(0,&root))&&root;
        }
        return false;
    }
    ReceivedIslandNotification Read(const Surface& s,const NotificationReceiverOptions& options){
        if(!options.preview&&!s.shell)return {};
        if(!s.Valid()||!IsUnlocked()||!Initialize())return {};
        ComPtr<IUIAutomationElement> root;
        if(FAILED(api->ElementFromHandle(s.window,&root))||!root)return {};
        String cls,id;
        root->get_CurrentClassName(&cls.data);root->get_CurrentAutomationId(&id.data);
        if(s.shell&&(Center(cls.Get())||Center(id.Get())))return {};
        if(!s.shell&&!s.explicitPopup&&!PopupClass(cls.Get())&&!PopupClass(id.Get()))return {};
        if(s.shell&&!ShellToast(cls.Get())&&!ShellToast(id.Get())&&!FindToast(root))return {};
        ComPtr<IUIAutomationElementArray> list;int count=0;
        if(FAILED(root->FindAllBuildCache(TreeScope_Descendants,texts.Get(),geometry.Get(),&list))||!list||
           FAILED(list->get_Length(&count))||count<1||count>48)return {};
        std::vector<ComPtr<IUIAutomationElement>> body;
        std::string source=s.source;
        std::wstring ai;
        for(int i=0;i<count;++i){
            ComPtr<IUIAutomationElement> node;BOOL hidden=TRUE,password=TRUE;RECT box{},common{};
            if(FAILED(list->GetElement(i,&node))||!node||FAILED(node->get_CachedIsOffscreen(&hidden))||hidden||
               FAILED(node->get_CachedIsPassword(&password))||password||
               FAILED(node->get_CachedBoundingRectangle(&box))||!IntersectRect(&common,&box,&s.rect))continue;
            String tag;
            node->get_CachedAutomationId(&tag.data);
            if(Header(tag.Get())){
                if(!s.shell)continue;
                String name;
                if(!source.empty()||FAILED(node->get_CurrentName(&name.data)))return {};
                source=VisibleApp(name.Get());
                if(!Selected(options,source))return {};
                if(source=="ai")ai=AiName(name.Get());
            }else if(options.preview)body.push_back(std::move(node));
        }
        if(!Selected(options,source)||!s.Valid()||!IsUnlocked())return {};
        if(!options.preview){
            // Only the host-provided application label has been queried.
            // It identifies the visible banner and is discarded before queueing.
            if(source=="ai"&&ai.empty())return {};
            return {source,{},source=="ai"?std::move(ai):source=="qq"?L"QQ":L"WeChat",{}};
        }
        Content text;
        RECT previous{};
        for(const auto& node:body){
            RECT box{},clip{};BOOL hidden=TRUE,password=TRUE;
            if(!s.Valid()||FAILED(node->get_CurrentIsOffscreen(&hidden))||hidden||
               FAILED(node->get_CurrentIsPassword(&password))||password||
               FAILED(node->get_CurrentBoundingRectangle(&box))||!IntersectRect(&clip,&box,&s.rect))continue;
            String name;
            if(SUCCEEDED(node->get_CurrentName(&name.data))&&!name.Get().empty()){
                text.Add(name.Get(),true,EqualRect(&previous,&box)!=FALSE);
                previous=box;
            }
            if(text.body.size()>=BodyLimit)break;
        }
        if(!s.Valid()||!IsUnlocked())return {};
        ReceivedIslandNotification result{source,{}, {}, {}};
        const View idForSource=source=="ai"?View(ai):source=="qq"?View(L"QQ"):View(L"Weixin");
        text.PublishToast(result,idForSource,idForSource);LabelAi(result,ai);return result;
    }
};
// The optional summary reader accepts no path or account from the page.
// The candidate must be a visible main window in this desktop session and
// owned by an installed, signed WeChat executable. Trust is checked locally.
bool LocalWeChatPath(View path){
    if(!MatchesInstalledNotificationApp("wechat",path,path)||path.find(L'/')!=path.npos||
        path.find(L"\\..\\")!=path.npos||path.find(L"\\.\\")!=path.npos)return false;
    return true;
}
bool TencentPublisher(const std::wstring& path){
    if(!LocalWeChatPath(path))return false;
    const wchar_t volume[]{path.front(),L':',L'\\',L'\0'};
    if(GetDriveTypeW(volume)!=DRIVE_FIXED)return false;
    const auto attr=GetFileAttributesW(path.c_str());
    if(attr==INVALID_FILE_ATTRIBUTES||(attr&(FILE_ATTRIBUTE_DIRECTORY|FILE_ATTRIBUTE_REPARSE_POINT|FILE_ATTRIBUTE_OFFLINE)))return false;
    WINTRUST_FILE_INFO file{};file.cbStruct=sizeof(file);file.pcwszFilePath=path.c_str();
    WINTRUST_DATA data{};data.cbStruct=sizeof(data);data.dwUIChoice=WTD_UI_NONE;
    data.fdwRevocationChecks=WTD_REVOKE_NONE;
    data.dwUnionChoice=WTD_CHOICE_FILE;data.pFile=&file;
    data.dwStateAction=WTD_STATEACTION_VERIFY;data.dwProvFlags=WTD_CACHE_ONLY_URL_RETRIEVAL;
    GUID trust=WINTRUST_ACTION_GENERIC_VERIFY_V2;
    const auto status=WinVerifyTrust(nullptr,&trust,&data);
    bool verified=false;
    if(status==ERROR_SUCCESS&&data.hWVTStateData){
        auto* state=WTHelperProvDataFromStateData(data.hWVTStateData);
        auto* signer=state?WTHelperGetProvSignerFromChain(state,0,FALSE,0):nullptr;
        auto* leaf=signer?WTHelperGetProvCertFromChain(signer,0):nullptr;
        if(leaf&&leaf->pCert){
            wchar_t org[256]{};
            char oid[]=szOID_ORGANIZATION_NAME;
            if(CertGetNameStringW(leaf->pCert,CERT_NAME_ATTR_TYPE,0,oid,org,ARRAYSIZE(org))>1){
                for(const auto* known:{L"Tencent Technology (Shenzhen) Company Limited",
                     L"Shenzhen Tencent Computer Systems Company Limited",L"Tencent Technology (Shenzhen) Co., Ltd.",
                     L"腾讯科技（深圳）有限公司",L"深圳市腾讯计算机系统有限公司"})
                    if(!_wcsicmp(org,known)){verified=true;break;}
            }
        }
    }
    data.dwStateAction=WTD_STATEACTION_CLOSE;
    WinVerifyTrust(nullptr,&trust,&data);return verified;
}
// Whitelist the signed process behind each visible (possibly minimized)
// WeChat main window. BrimDeck validates the window title, class and list.
struct WeChatLists {
    std::unordered_map<DWORD,std::wstring> verified;
    std::vector<DWORD> allowed;
    static BOOL CALLBACK Find(HWND window,LPARAM context)noexcept{
        try{
            auto& self=*reinterpret_cast<WeChatLists*>(context);
            if(!IsWindowVisible(window)||GetWindow(window,GW_OWNER)||GetAncestor(window,GA_ROOT)!=window)return TRUE;
            wchar_t name[64]{};
            if(!GetClassNameW(window,name,64)||View(name).substr(0,2)!=L"Qt")return TRUE;
            DWORD pid=0,own=0,other=0;
            if(!GetWindowThreadProcessId(window,&pid)||pid==GetCurrentProcessId()||
               !ProcessIdToSessionId(GetCurrentProcessId(),&own)||!ProcessIdToSessionId(pid,&other)||own!=other||
               std::find(self.allowed.begin(),self.allowed.end(),pid)!=self.allowed.end())return TRUE;
            const auto path=Executable(window);
            if(!LocalWeChatPath(path))return TRUE;
            const auto cached=self.verified.find(pid);
            if(cached==self.verified.end()||cached->second!=path){
                if(!TencentPublisher(path))return TRUE;
                self.verified[pid]=path;
            }
            self.allowed.push_back(pid);
            return self.allowed.size()<16;
        }catch(...){return TRUE;}
    }
    void Refresh(){
        allowed.clear();
        EnumWindows(Find,reinterpret_cast<LPARAM>(this));
        for(auto it=verified.begin();it!=verified.end();){
            if(std::find(allowed.begin(),allowed.end(),it->first)==allowed.end())it=verified.erase(it);
            else ++it;
        }
    }
    std::vector<ReceivedIslandNotification> Messages(const Json& result,std::uint64_t& serial)const{
        std::vector<ReceivedIslandNotification> messages;
        const auto rows=result.find("items");
        if(rows==result.end()||!rows->is_array())return messages;
        for(const auto& row:*rows){
            const auto pid=row.find("pid");
            if(pid==row.end()||!pid->is_number_integer()||*pid<=0||*pid>MAXDWORD||
               std::find(allowed.begin(),allowed.end(),pid->get<DWORD>())==allowed.end())continue;
            auto title=Field(row,"title",TitleLimit),body=Field(row,"body",BodyLimit);
            if(title.empty()||body.empty())continue;
            const auto chat=std::to_wstring(pid->get<DWORD>())+L":"+title;
            messages.push_back({"wechat","wechat:summary:"+std::to_string(++serial),std::move(title),std::move(body),chat});
        }
        return messages;
    }
};
}  // namespace popup
struct IslandNotificationReceiver::Impl : std::enable_shared_from_this<Impl> {
    mutable std::mutex mutex;
    std::condition_variable wake;
    NotificationReceiverOptions options;
    NotificationReceiverState state;
    std::deque<ReceivedIslandNotification> pending;
    struct NotificationEvent { std::uint32_t id; std::uint64_t generation; ULONGLONG arrived; bool removed; std::wstring expectedApp{}; };
    std::deque<NotificationEvent> notificationEvents;
    std::unordered_set<std::uint32_t> removedNotificationIds;
    std::deque<std::uint32_t> removedNotificationOrder;
    std::int64_t listeningSince = 0;
    HWND wakeTarget = nullptr;
    UINT wakeTargetMessage = 0;
    WPARAM wakeTargetCookie = 0;
    bool wakePosted = false;
    std::atomic<bool> stopped{false}, dirty{false};
    std::atomic<DWORD> threadId{0};
    std::uint64_t generation = 0;
    const bool packaged = PackageIdentity();
    bool done = false, requesting = false;
    bool qqAttention = false, listenerDenied = false, listenerAllowed = false;
    UINT shellMessage = 0;
    ULONGLONG lastWechat = 0, lastQQ = 0;
    std::deque<std::string> failures;

    void Failure(const char* stage, HRESULT code) {
        char value[16]{};
        std::snprintf(value, sizeof(value), "0x%08lX", static_cast<unsigned long>(code));
        const auto detail = std::string("stage=") + stage + " hr=" + value;
        if (std::find(failures.begin(), failures.end(), detail) != failures.end()) return;
        if (failures.size() == 16) failures.pop_front();
        failures.push_back(detail);
        // Do not record notification contents, titles, identities or exception text.
        diag::Log("island-receiver", detail + " packaged=" + (packaged ? "true" : "false"));
    }

    void Wake() {
        wake.notify_all();
        if (const auto id = threadId.load()) PostThreadMessageW(id, WakeMessage, 0, 0);
    }
    void PostPendingWake() {
        // The caller holds mutex. PostMessage is asynchronous: shutdown can
        // clear this target under the same lock without ever waiting on the UI.
        if (!stopped && !pending.empty() && wakeTarget && wakeTargetMessage && !wakePosted)
            wakePosted = PostMessageW(wakeTarget, wakeTargetMessage, wakeTargetCookie, 0) != FALSE;
    }
    struct AttentionState{
        ULONGLONG due=0,lastRich=0,placeholderAt=0;
        std::string placeholder;
    };
    std::array<AttentionState,2> attention{};
    struct PopupStamp{
        HWND window;DWORD pid;ULONGLONG first=0;bool ignored=false;
        popup::BannerVersion version{};
    };
    std::array<popup::Recent,3> recent{};
    popup::WeChatLists summaryWindows;
    bool summaryActive=false,flashPending=false;
    DWORD flashPid=0;
    ULONGLONG nextSummary=0,lastFlash=0;
    std::uint64_t popupSerial=0;
    std::vector<PopupStamp> popups;
    std::unordered_map<std::string,popup::BannerVersion> systemVersions;
    popup::VisibleReader visibleReader;
    bool newBaseline=true;
    ULONGLONG nextVisibility=0;
    bool Sources() const{return Listening(options);}
    bool Current(std::uint64_t expected) const{return !stopped&&generation==expected&&Sources();}
    void Queue(ReceivedIslandNotification notice,popup::Origin origin=popup::Origin::System) {
        const unsigned channel=notice.source=="qq"?0u:notice.source=="wechat"?1u:2u;
        if(origin==popup::Origin::System)popup::Normalize(notice);
        if(origin==popup::Origin::System&&(!notice.title.empty()||!notice.body.empty())){
            // A growing preview keeps its row. Some apps recycle an ID and
            // creation time for unrelated messages, which get distinct rows.
            if(systemVersions.size()>=128&&!systemVersions.count(notice.id))systemVersions.clear();
            auto& version=systemVersions[notice.id];
            if(!version.Update(notice,popupSerial))return;
            notice.id+=":"+std::to_string(version.label);
        }
        const auto now=GetTickCount64();
        if(!recent[channel].Accept(popup::Fingerprint(notice),origin,now))return;
        if(channel<attention.size()){
            auto& fallback=attention[channel];
            if(origin==popup::Origin::Attention||popup::Placeholder(notice)){
                if(fallback.lastRich&&now-fallback.lastRich<=3000)return;
                if(fallback.placeholderAt&&now-fallback.placeholderAt<=3000)return;
                fallback.due=0;fallback.placeholder=notice.id;fallback.placeholderAt=now;
            }else{
                fallback.due=0;fallback.lastRich=now;
                // The shell flash can precede UI Automation by seconds. Reuse
                // the placeholder key even after the UI has drained the queue.
                if(fallback.placeholderAt&&now-fallback.placeholderAt<=3500)
                    notice.id=std::move(fallback.placeholder);
                fallback.placeholderAt=0;
            }
        }
        for(auto& item:pending){
            if(item.id==notice.id&&item.source==notice.source){
                item=std::move(notice);PostPendingWake();return;
            }
        }
        const bool empty = pending.empty();
        if (pending.size() == MaxPending) pending.pop_front();
        pending.push_back(std::move(notice));
        if (empty) PostPendingWake();
    }
    void ClearSource(std::string_view source) {
        pending.erase(std::remove_if(pending.begin(), pending.end(), [source](const auto& notice) {
            return notice.source == source;
        }), pending.end());
        if (pending.empty()) wakePosted = false;
    }
    // Called with mutex held. Windows access is independent of WeChat's
    // separately authorized accessible list.
    void SetAccess(bool allowed,bool denied){
        const bool available=allowed&&!denied;
        if(popup::AccessRevoked(listenerAllowed,listenerDenied,allowed,denied)){
            ++state.contentEpoch;
            pending.clear();wakePosted=false;recent={};attention={};
            systemVersions.clear();
            popups.clear();newBaseline=true;visibleReader={};
        }
        listenerDenied=denied;listenerAllowed=available;
        if(options.ai)state.ai=denied?"denied":available?"connected":"access-required";
    }
    void Attention(HWND window) {
        NotificationReceiverOptions current;
        bool allowQQ;
        { std::lock_guard lock(mutex); current = options; allowQQ = qqAttention; }
        if (!current.enabled) return;
        const bool qq = current.qq && allowQQ && ApplicationWindow(window, "qq");
        if (!qq && (!current.wechat || !ApplicationWindow(window, "wechat"))) return;
        // An attention event means only that the app requested attention. It
        // is not a message count and provides no access to chat text.
        const auto now = GetTickCount64();
        std::lock_guard lock(mutex);
        if (stopped || !options.enabled || (qq ? !options.qq || !qqAttention : !options.wechat)) return;
        auto& last = qq ? lastQQ : lastWechat;
        if(!qq){
            lastFlash=now;nextSummary=0;flashPending=true;
            GetWindowThreadProcessId(window,&flashPid);
        }
        if (last && now - last < 5000) return;
        last = now;
        const auto source = qq ? "qq" : "wechat";
        auto& fallback=attention[qq?0:1];
        if((!qq&&popup::SummaryAllowed(current,true))||((current.preview||listenerAllowed)&&!listenerDenied)){
            if(!fallback.lastRich||now-fallback.lastRich>1800)fallback.due=now+1450;
        }else Queue({source, std::string(source) + ":attention:" + std::to_string(now), {}, {}},popup::Origin::Attention);
    }
    // Invoked by the receiver's MTA thread outside mutex. Clear managed
    // and native baselines together so an unlock cannot replay old rows.
    void ClearSummaries(){
        if(summaryActive)InvokeBrim({{"op","clearChat"}});
        summaryActive=flashPending=false;summaryWindows={};nextSummary=lastFlash=0;flashPid=0;
        std::lock_guard lock(mutex);
        state.summaryAvailable=false;
    }
    void PollSummaries(const NotificationReceiverOptions& current,std::uint64_t expected,ULONGLONG now){
        if(!popup::SummaryAllowed(current,true)){
            if(summaryActive)ClearSummaries();
            return;
        }
        if(!popup::IsUnlocked()){ClearSummaries();return;}
        if(now<nextSummary)return;
        summaryWindows.Refresh();
        const bool flashed=std::exchange(flashPending,false);
        // A flash and its new row can arrive in either order. Follow the
        // BrimDeck WeChatSource retry schedule before a textless alert.
        nextSummary=flashed?now+400:lastFlash&&now-lastFlash<1200?lastFlash+1200:now+2000;
        if(!popup::IsUnlocked()){ClearSummaries();return;}
        {
            std::lock_guard lock(mutex);
            if(!Current(expected)||!popup::SummaryAllowed(options,true))return;
        }
        summaryActive=true;
        const auto result=InvokeBrim({{"op","wechat"},{"allowedPids",summaryWindows.allowed},
                                      {"flash",flashed},{"pid",flashPid}});
        if(!popup::IsUnlocked()){ClearSummaries();return;}
        const bool reading=result.contains("reading")&&result["reading"]==true;
        auto messages=summaryWindows.Messages(result,popupSerial);
        std::lock_guard lock(mutex);
        if(!Current(expected)||!popup::SummaryAllowed(options,true))return;
        if(state.summaryAvailable!=reading)
            diag::Log("island-receiver",reading?"wechat-list=ready":"wechat-list=waiting");
        state.summaryAvailable=reading;
        for(auto& item:messages)Queue(std::move(item),popup::Origin::Summary);
    }
    void PollVisible(const NotificationReceiverOptions current,std::uint64_t expected,bool system){
        const auto now=GetTickCount64();
        bool denied=false;
        {
            std::lock_guard lock(mutex);
            if(!Current(expected))return;
            denied=listenerDenied;
        }
        const bool headerOnly=popup::HeaderOnly(current,denied,system);
        if((popup::Preview(current,denied,true)||headerOnly)&&now>=nextVisibility){
            nextVisibility=now+450;
            if(!popup::IsUnlocked()){
                popups.clear();newBaseline=true;ClearSummaries();systemVersions.clear();
                std::lock_guard lock(mutex);
                if(Current(expected)){pending.clear();wakePosted=false;recent={};attention={};}
                return;
            }
            popup::VisibleWindows scan{current,{}};
            EnumWindows(popup::VisibleWindows::Visit,reinterpret_cast<LPARAM>(&scan));
            std::vector<PopupStamp> next;
            for(const auto& s:scan.surfaces){
                // Shell toasts without a usable AppInfo can escape WinRT.
                // The per-occurrence cache merges matching copies.
                const auto found=std::find_if(popups.begin(),popups.end(),[&](const auto& prev){
                    return prev.window==s.window&&prev.pid==s.pid;
                });
                auto item=found!=popups.end()?*found:PopupStamp{s.window,s.pid,now,newBaseline};
                if(!item.ignored&&now-item.first<=30000){
                    {std::lock_guard lock(mutex);if(!Current(expected)||listenerDenied)return;}
                    auto notice=visibleReader.Read(s,current);
                    if(!headerOnly)popup::Normalize(notice);
                    if(item.version.Update(notice,popupSerial)){
                        item.first=now;
                        if(headerOnly)notice.title.clear();
                        notice.id=notice.source+":visible:"+std::to_string(item.version.label);
                        std::lock_guard lock(mutex);
                        if(Current(expected)&&popup::Selected(options,notice.source)&&!listenerDenied&&
                           (options.preview||headerOnly))
                            Queue(std::move(notice),popup::Origin::Popup);
                    }
                }
                next.push_back(item);
            }
            popups.swap(next);newBaseline=false;
        }else if(denied||(!current.preview&&!headerOnly)){
            popups.clear();newBaseline=true;visibleReader={};
        }
        PollSummaries(current,expected,now);
        std::lock_guard lock(mutex);
        if(!Current(expected))return;
        for(unsigned i=0;i<2;++i){
            auto& slot=attention[i];
            if(!slot.due||now<slot.due)continue;
            slot.due=0;
            const std::string source=i?"wechat":"qq";
            if(popup::Selected(options,source)&&popup::IsUnlocked())
                Queue({source,source+":attention:"+std::to_string(now),{},{}},popup::Origin::Attention);
        }
    }
    static LRESULT CALLBACK WindowProc(HWND window, UINT message, WPARAM wparam, LPARAM lparam) {
        auto* self = reinterpret_cast<Impl*>(GetWindowLongPtrW(window, GWLP_USERDATA));
        if (message == WM_NCCREATE) {
            self = static_cast<Impl*>(reinterpret_cast<CREATESTRUCTW*>(lparam)->lpCreateParams);
            SetWindowLongPtrW(window, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
        }
        if (self && message == self->shellMessage && wparam == HSHELL_FLASH) self->Attention(reinterpret_cast<HWND>(lparam));
        return DefWindowProcW(window, message, wparam, lparam);
    }
    HWND CreateAttentionWindow() {
        const auto instance = GetModuleHandleW(nullptr);
        WNDCLASSW type{}; type.lpfnWndProc = WindowProc; type.hInstance = instance;
        type.lpszClassName = L"LumeIslandNotificationReceiver";
        if (!RegisterClassW(&type) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) return nullptr;
        shellMessage = RegisterWindowMessageW(L"SHELLHOOK");
        const auto window = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, type.lpszClassName, L"", WS_POPUP,
                                            0, 0, 0, 0, nullptr, nullptr, instance, this);
        if (window && shellMessage && RegisterShellHookWindow(window)) return window;
        if (window) DestroyWindow(window);
        return nullptr;
    }
    template<class Operation> bool Complete(Operation const& operation, std::uint64_t expected,
                                            const std::function<void()>& processEvents) {
        // No unbounded WinRT .get(): a wedged notification service must not
        // hold shutdown or keep an old subscription alive forever.
        const auto deadline = GetTickCount64() + 10000;
        while (operation.Status() == winrt::Windows::Foundation::AsyncStatus::Started) {
            if (stopped || GetTickCount64() >= deadline) { operation.Cancel(); return false; }
            {
                std::unique_lock lock(mutex);
                if (generation != expected) { lock.unlock(); operation.Cancel(); return false; }
                wake.wait_for(lock, std::chrono::milliseconds(50));
            }
            // A slow Windows notification query must not hold WeChat shell
            // attention events behind it for the duration of the query.
            MSG message{};
            while (PeekMessageW(&message, nullptr, 0, 0, PM_REMOVE)) {
                if (message.message != WakeMessage) { TranslateMessage(&message); DispatchMessageW(&message); }
            }
            if (processEvents) processEvents();
        }
        return operation.Status() == winrt::Windows::Foundation::AsyncStatus::Completed;
    }
    static ReceivedIslandNotification Notice(winrt::Windows::UI::Notifications::UserNotification const& notification, const std::string& source,popup::View app,
                                             std::uint32_t id, std::int64_t created, bool preview) {
        ReceivedIslandNotification notice{source, source+":" + std::to_string(id) + ":" + std::to_string(created), {}, {}};
        if(preview&&popup::IsUnlocked())try{
            const auto binding=notification.Notification().Visual().GetBinding(KnownNotificationBindings::ToastGeneric());
            if(binding){
                popup::Content text;
                const auto elements=binding.GetTextElements();
                const auto count=std::min<std::uint32_t>(64,elements.Size());
                for(std::uint32_t i=0;i<count&&text.body.size()<popup::BodyLimit;++i){
                    const auto line=elements.GetAt(i).Text();
                    text.Add({line.c_str(),line.size()},i==0&&count>1);
                }
                if(popup::IsUnlocked()){
                    text.PublishToast(notice,app,source=="ai"?popup::AiName(app):source=="qq"?popup::View(L"QQ"):popup::View(L"WeChat"));
                    if(source=="ai")popup::LabelAi(notice,popup::AiName(app));
                }
            }
        }catch(...){notice.title.clear();notice.body.clear();}
        return notice;
    }
    static bool Removed(const ReceivedIslandNotification& item,std::uint32_t id) {
        return item.id.rfind(item.source+":"+std::to_string(id)+":",0)==0;
    }
    void InvalidateEvents(std::uint64_t expected, bool denied) {
        std::lock_guard lock(mutex);
        if (generation != expected) return;
        notificationEvents.clear(); removedNotificationIds.clear(); removedNotificationOrder.clear();
        qqAttention = false; SetAccess(false,denied);
        state.qqRealtime = false;
        if (denied) { if(options.qq)state.qq = "denied"; }
        else if (options.qq && state.qq != "requesting") state.qq = "access-required";
    }
    bool logActive=false;
    ULONGLONG retryLog=0;
    void StopLog(){
        if(logActive)InvokeBrim({{"op","toastStop"}});
        logActive=false;
    }
    void StartLog(){
        const auto now=GetTickCount64();
        if(logActive||now<retryLog)return;
        retryLog=now+60000;
        const auto result=InvokeBrim({{"op","toastStart"},{"thread",GetCurrentThreadId()},{"wake",WakeMessage}});
        logActive=result.value("running",false);
        diag::Log("island-receiver",logActive?"BrimDeck push events ready":"using timed notification snapshots");
    }
    void LogSignals(const NotificationReceiverOptions& current,std::uint64_t expected){
        const auto result=InvokeBrim({{"op","toastPoll"}});
        if(!result.value("running",false)){StopLog();dirty=true;return;}
        if(result.value("reconcile",false))dirty=true;
        const auto rows=result.find("items");
        if(rows==result.end()||!rows->is_array())return;
        std::lock_guard lock(mutex);
        if(!Current(expected)||!listenerAllowed||listenerDenied)return;
        for(const auto& item:*rows){
            const auto id=item.value("id",0u);
            const auto app=popup::Field(item,"app",512);
            if(id&&!app.empty()&&!popup::Source(current,app).empty())
                notificationEvents.push_back({id,expected,GetTickCount64(),false,app});
        }
    }
    void ProcessEvents(UserNotificationListener const& listener, const NotificationReceiverOptions current,
                       std::uint64_t expected, QQNotificationDeduplicator& deduplicator) {
        std::deque<NotificationEvent> events;
        {
            std::lock_guard lock(mutex);
            if (stopped || expected != generation || !Sources()) return;
            events.swap(notificationEvents);
        }
        if (events.empty()) return;
        try {
            const auto access = listener.GetAccessStatus();
            if (access != Access::Allowed) { InvalidateEvents(expected, access == Access::Denied); dirty = true; return; }
        } catch (...) { dirty = true; return; }
        for (const auto& event : events) {
            if (event.generation != expected) continue;
            if (event.removed) {
                std::lock_guard lock(mutex);
                if (generation == expected) {
                    pending.erase(std::remove_if(pending.begin(), pending.end(), [&](const auto& notice) {
                        return Removed(notice,event.id);
                    }), pending.end());
                    if (pending.empty()) wakePosted = false;
                }
                continue;
            }
            try {
                const auto notification = listener.GetNotification(event.id);
                if (!notification) continue;
                const auto info = notification.AppInfo();
                if(!info)continue;
                const auto app=info.AppUserModelId();
                if(!event.expectedApp.empty()&&_wcsicmp(event.expectedApp.c_str(),app.c_str())!=0)continue;
                const auto source=popup::Source(current,app);
                if(source.empty())continue;
                const auto created = notification.CreationTime().time_since_epoch().count();
                {
                    std::lock_guard lock(mutex);
                    if (stopped || expected != generation || !Sources() || !listenerAllowed || listenerDenied || removedNotificationIds.count(event.id)) continue;
                    if (!deduplicator.CanAccept(event.id, created)&&
                        !(current.preview&&deduplicator.CanRefresh(event.id,created))) continue;
                }
                auto notice = Notice(notification, source, app, event.id, created, current.preview);
                std::lock_guard lock(mutex);
                if (!stopped && expected == generation && popup::Selected(options,source) && listenerAllowed && !listenerDenied && !removedNotificationIds.count(event.id) &&
                    deduplicator.AcceptVersion(event.id,created,popup::Fingerprint(notice)))
                    Queue(std::move(notice));
            } catch (const winrt::hresult_error& error) {
                // A dismissed toast can disappear before GetNotification. It
                // is not an error that warrants replaying a full snapshot.
                if (error.code() == E_ACCESSDENIED) { InvalidateEvents(expected, true); dirty = true; return; }
            } catch (...) { dirty = true; }
        }
    }
    bool ReadSystem(UserNotificationListener const& listener, const NotificationReceiverOptions current,
                std::uint64_t expected, QQNotificationDeduplicator& deduplicator, bool eventsAvailable, const char*& stage) {
        stage = "snapshot-request";
        const auto operation = listener.GetNotificationsAsync(NotificationKinds::Toast);
        const std::function<void()> fastEvents = eventsAvailable ? std::function<void()>([&] {
            ProcessEvents(listener, current, expected, deduplicator);
        }) : std::function<void()>{};
        stage = "snapshot-wait";
        if (!Complete(operation, expected, fastEvents)) {
            const auto code = operation.Status() == winrt::Windows::Foundation::AsyncStatus::Error
                ? operation.ErrorCode() : winrt::hresult(HRESULT_FROM_WIN32(ERROR_TIMEOUT));
            throw winrt::hresult_error(code);
        }
        stage = "snapshot-results";
        const auto notifications = operation.GetResults();
        std::size_t examined = 0, matchedSources = 0;
        bool unreadableSource = false;
        stage = "snapshot-enumerate";
        for (const auto& notification : notifications) {
            if (++examined > 4096) break;
            if (eventsAvailable) ProcessEvents(listener, current, expected, deduplicator);
            try {
            stage = "snapshot-metadata";
            const auto id = notification.Id();
            const auto created = notification.CreationTime().time_since_epoch().count();
            // The OS provides a snapshot, but never inspect an old toast's
            // identity or content. The baseline resets on every preference change.
            // Some desktop producers revise a visible toast in place without
            // sending a second Added event. Compare only recently seen IDs.
            const bool refresh=current.preview&&deduplicator.CanRefresh(id,created)&&
                winrt::clock::now().time_since_epoch().count()-created<=600000000LL;
            if(!deduplicator.CanAccept(id,created)&&!refresh)continue;
            stage = "snapshot-app-info";
            const auto info = notification.AppInfo();
            stage = "snapshot-app-id";
            if (!info) { unreadableSource = true; continue; }
            const auto app=info.AppUserModelId();
            const auto source=popup::Source(current,app);
            if(source.empty())continue;
            if (++matchedSources > MaxBaseline) break;
            {
                std::lock_guard lock(mutex);
                if (stopped || expected != generation || !Sources() || !listenerAllowed || listenerDenied) return false;
                if (removedNotificationIds.count(id) || (!deduplicator.CanAccept(id, created)&&!refresh)) continue;
            }
            auto notice = Notice(notification, source, app, id, created, current.preview);
            std::lock_guard lock(mutex);
            if (stopped || expected != generation || !Sources() || !listenerAllowed || listenerDenied) return false;
            if (!removedNotificationIds.count(id) && deduplicator.AcceptVersion(id,created,popup::Fingerprint(notice))) Queue(std::move(notice));
            } catch (const winrt::hresult_error& error) {
                if (error.code() == E_ACCESSDENIED) throw;
                // One desktop toast without AppInfo must not disconnect the
                // subscription or hide subsequent, identifiable QQ toasts.
                // Never read text from a notification whose source is unknown.
                unreadableSource = true;
                Failure(stage, error.code());
            }
        }
        std::lock_guard lock(mutex);
        if (stopped || expected != generation || !Sources() || !listenerAllowed || listenerDenied) return false;
        return !unreadableSource || matchedSources > 0;
    }
    void Run() {
        threadId = GetCurrentThreadId();
        MSG message{}; PeekMessageW(&message, nullptr, 0, 0, PM_NOREMOVE);
        bool apartment = false;
        try { winrt::init_apartment(winrt::apartment_type::multi_threaded); apartment = true; } catch (...) {}
        UserNotificationListener listener{nullptr};
        winrt::event_token subscription{}; bool subscribed = false, eventsUnavailable = false;
        QQNotificationDeduplicator deduplicator;
        HWND attentionWindow = nullptr;
        std::uint64_t observed = ~std::uint64_t{0};
        ULONGLONG nextRead = 0, nextAttentionAttempt = 0;
        auto channel = QQNotificationChannel::Disabled;
        for (;;) {
            NotificationReceiverOptions current; std::uint64_t expected; std::int64_t listenSince;
            {
                std::unique_lock lock(mutex);
                if (!Sources()) {
                    // Tear down before sleeping as well as after a pump. A
                    // disable can arrive between the last pump and this lock.
                    lock.unlock();
                    if (attentionWindow) { DeregisterShellHookWindow(attentionWindow); DestroyWindow(attentionWindow); attentionWindow = nullptr; }
                    popups.clear();visibleReader={};ClearSummaries();systemVersions.clear();recent={};
                    if (subscribed) { try { listener.NotificationChanged(subscription); } catch (...) {} subscribed = false; }
                    StopLog();
                    listener = nullptr; deduplicator.Reset(winrt::clock::now().time_since_epoch().count());
                    lock.lock();
                    wake.wait(lock, [this] { return stopped || Sources(); });
                }
                if (stopped) break;
                current = options; expected = generation; listenSince = listeningSince;
            }
            if (observed != expected) {
                StopLog(); retryLog=0;
                if (subscribed) { try { listener.NotificationChanged(subscription); } catch (...) {} subscribed = false; }
                deduplicator.Reset(listenSince);
                nextRead = 0; nextAttentionAttempt = 0; observed = expected; lastWechat = lastQQ = 0;
                popups.clear(); newBaseline=true; nextVisibility=0; visibleReader={}; attention={};
                ClearSummaries();systemVersions.clear();recent={};
                eventsUnavailable = false;
                failures.clear();
            }
            if (!apartment) {
                channel = SelectQQNotificationChannel(true, packaged, QQNotificationAccess::Unavailable, false);
            } else {
                if (logActive && listener) LogSignals(current,expected);
                if ((subscribed || logActive) && listener) ProcessEvents(listener, current, expected, deduplicator);
                if (dirty.exchange(false) || GetTickCount64() >= nextRead) {
                const auto readStarted = GetTickCount64();
                nextRead = readStarted + 5000;
                auto observedAccess = QQNotificationAccess::Unavailable;
                const char* stage = "listener-current";
                try {
                    if (!listener) listener = UserNotificationListener::Current();
                    stage = "access-status";
                    const auto access = listener.GetAccessStatus();
                    observedAccess = access == Access::Allowed ? QQNotificationAccess::Allowed :
                        access == Access::Denied ? QQNotificationAccess::Denied : QQNotificationAccess::Unspecified;
                    {
                        std::lock_guard lock(mutex);
                        if (expected == generation) {
                            SetAccess(access==Access::Allowed,access==Access::Denied);
                            if (current.qq && state.qq != "requesting" && access != Access::Allowed) state.qq = AccessName(access);
                        }
                        if (expected==generation && access != Access::Allowed) {
                            notificationEvents.clear(); state.qqRealtime = false;
                        }
                    }
                    if (access == Access::Allowed) {
                        if (!subscribed && !eventsUnavailable) {
                            const std::weak_ptr<Impl> weak = shared_from_this();
                            try {
                                subscription = listener.NotificationChanged([weak, expected](auto&&, UserNotificationChangedEventArgs const& args) noexcept {
                                    try {
                                        const auto kind = args.ChangeKind();
                                        if (kind != UserNotificationChangedKind::Added && kind != UserNotificationChangedKind::Removed) return;
                                        if (const auto self = weak.lock()) {
                                            const auto id = args.UserNotificationId();
                                            {
                                                std::lock_guard lock(self->mutex);
                                                if (self->stopped || self->generation != expected || !self->Sources() || self->listenerDenied) return;
                                                const bool removed = kind == UserNotificationChangedKind::Removed;
                                                if (removed) {
                                                    if (!self->removedNotificationIds.count(id)) {
                                                        if (self->removedNotificationOrder.size() == 64) {
                                                            self->removedNotificationIds.erase(self->removedNotificationOrder.front());
                                                            self->removedNotificationOrder.pop_front();
                                                        }
                                                        self->removedNotificationIds.insert(id); self->removedNotificationOrder.push_back(id);
                                                    }
                                                    self->pending.erase(std::remove_if(self->pending.begin(), self->pending.end(), [&](const auto& notice) {
                                                        return Removed(notice,id);
                                                    }), self->pending.end());
                                                    if (self->pending.empty()) self->wakePosted = false;
                                                } else {
                                                    self->removedNotificationIds.erase(id);
                                                    self->removedNotificationOrder.erase(std::remove(self->removedNotificationOrder.begin(), self->removedNotificationOrder.end(), id), self->removedNotificationOrder.end());
                                                }
                                                // Supersede duplicate additions; a removal also cancels
                                                // additions not yet passed to GetNotification.
                                                self->notificationEvents.erase(std::remove_if(self->notificationEvents.begin(), self->notificationEvents.end(),
                                                    [id](const auto& event) { return event.id == id; }), self->notificationEvents.end());
                                                if (self->notificationEvents.size() == 64) { self->notificationEvents.pop_front(); self->dirty = true; }
                                                self->notificationEvents.push_back({id, expected, GetTickCount64(), removed});
                                            }
                                            self->Wake();
                                        }
                                    } catch (...) {}
                                });
                                subscribed = true;
                            } catch (...) { eventsUnavailable = true; Failure("subscribe", winrt::to_hresult()); }
                        }
                        if(eventsUnavailable)StartLog();
                        stage = "snapshot";
                        const bool usable = ReadSystem(listener, current, expected, deduplicator, subscribed, stage);
                        channel = SelectQQNotificationChannel(true, packaged, observedAccess, usable);
                        // Some desktop environments allow the public snapshot
                        // API but reject the change event. Keep that working
                        // channel with bounded, content-filtered synchronization.
                        const auto finished = GetTickCount64();
                        nextRead = eventsUnavailable ? std::max(readStarted + 1000, finished + 100) : finished + 5000;
                    } else {
                        StopLog();
                        if (subscribed) { listener.NotificationChanged(subscription); subscribed = false; }
                        deduplicator.Reset(winrt::clock::now().time_since_epoch().count());
                        channel = SelectQQNotificationChannel(true, packaged, observedAccess, false);
                    }
                } catch (...) {
                    const auto code = winrt::to_hresult();
                    Failure(stage, code);
                    if (code == E_ACCESSDENIED) {
                        observedAccess = QQNotificationAccess::Denied;
                        // Unpackaged Windows may reject Current() before
                        // there is an access status at all. Do not infer that
                        // a user explicitly refused visible banner previews.
                        const bool unavailable=!packaged&&std::string_view(stage)=="listener-current";
                        bool denied=!unavailable;
                        {std::lock_guard lock(mutex);denied=denied||listenerDenied||listenerAllowed;}
                        InvalidateEvents(expected,denied);
                    }else{
                        std::lock_guard lock(mutex);
                        if(expected==generation)SetAccess(false,listenerDenied);
                    }
                    if (subscribed) { try { listener.NotificationChanged(subscription); } catch (...) {} subscribed = false; }
                    StopLog();
                    listener = nullptr; deduplicator.Reset(winrt::clock::now().time_since_epoch().count());
                    { std::lock_guard lock(mutex); if (expected == generation) { notificationEvents.clear(); state.qqRealtime = false; } }
                    channel = SelectQQNotificationChannel(true, packaged, observedAccess, false);
                    nextRead = GetTickCount64() + 5000;
                }
                }
            }
            const bool attentionWanted = current.wechat || (current.qq && channel == QQNotificationChannel::Attention);
            if (attentionWanted) {
                if (!attentionWindow && GetTickCount64() >= nextAttentionAttempt) {
                    nextAttentionAttempt = GetTickCount64() + 30000;
                    attentionWindow = CreateAttentionWindow();
                }
            } else if (attentionWindow) {
                DeregisterShellHookWindow(attentionWindow); DestroyWindow(attentionWindow); attentionWindow = nullptr;
            }
            {
                std::lock_guard lock(mutex);
                if (expected == generation) {
                    if (listenerDenied) channel = QQNotificationChannel::Attention;
                    state.qqRealtime = current.qq && channel == QQNotificationChannel::System && (subscribed || logActive) && listenerAllowed;
                    if(current.ai&&!apartment)state.ai="error";
                    qqAttention = current.qq && channel == QQNotificationChannel::Attention;
                    if (current.wechat) state.wechat = (attentionWindow||channel==QQNotificationChannel::System) ? "listening" : "error";
                    if(!current.qq)state.qq="disabled";
                    else if(requesting)state.qq="requesting";
                    else if(listenerDenied)state.qq="denied";
                    else {
                        switch (channel) {
                        case QQNotificationChannel::Disabled: state.qq = "disabled"; break;
                        case QQNotificationChannel::System: state.qq = "connected"; break;
                        case QQNotificationChannel::Denied: state.qq = "denied"; ClearSource("qq"); break;
                        case QQNotificationChannel::AccessRequired: state.qq = "access-required"; break;
                        case QQNotificationChannel::Attention: state.qq = attentionWindow ? "attention" : "package-required"; break;
                        default: state.qq = "error"; ClearSource("qq"); break;
                        }
                    }
                }
            }
            try{PollVisible(current,expected,channel==QQNotificationChannel::System);}catch(...){visibleReader={};ClearSummaries();}
            // Shell notifications are event driven. The five-second QQ sync
            // repairs a missed change event and rechecks permission revocation.
            DWORD waitMilliseconds = 500;
            if (apartment) {
                const auto now = GetTickCount64();
                waitMilliseconds = nextRead > now ? static_cast<DWORD>(std::min<ULONGLONG>(500, nextRead - now)) : 0;
            }
            MsgWaitForMultipleObjectsEx(0, nullptr, waitMilliseconds, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            while (PeekMessageW(&message, nullptr, 0, 0, PM_REMOVE)) {
                if (message.message != WakeMessage) { TranslateMessage(&message); DispatchMessageW(&message); }
            }
            // Disabling must destroy listeners before going back to idle.
            bool inactive;
            { std::lock_guard lock(mutex); inactive = !Sources(); }
            if (inactive) {
                StopLog();
                if (attentionWindow) { DeregisterShellHookWindow(attentionWindow); DestroyWindow(attentionWindow); attentionWindow = nullptr; }
                if (subscribed) { try { listener.NotificationChanged(subscription); } catch (...) {} subscribed = false; }
                listener = nullptr; deduplicator.Reset(winrt::clock::now().time_since_epoch().count());
            }
        }
        if (attentionWindow) { DeregisterShellHookWindow(attentionWindow); DestroyWindow(attentionWindow); }
        if (subscribed) { try { listener.NotificationChanged(subscription); } catch (...) {} }
        StopLog();
        listener = nullptr;
        visibleReader={};ClearSummaries();
        if (apartment) winrt::uninit_apartment();
        { std::lock_guard lock(mutex); pending.clear(); notificationEvents.clear(); state.qqRealtime = false; wakePosted = false; done = true; }
        wake.notify_all(); threadId = 0;
    }
};

IslandNotificationReceiver::IslandNotificationReceiver() : impl_(std::make_shared<Impl>()) {}
IslandNotificationReceiver::~IslandNotificationReceiver() { Shutdown(); }
void IslandNotificationReceiver::Configure(NotificationReceiverOptions next) {
    {
        std::lock_guard lock(impl_->mutex);
        if (impl_->stopped || Same(impl_->options, next)) return;
        // A disabled notification source needs no MTA or Windows message queue.
        // Start before publishing the options so a failed start is retryable.
        if (Listening(next) && !worker_.joinable()) {
            try { worker_ = std::thread([self = impl_] { self->Run(); }); }
            catch (...) {
                impl_->state.qq = next.qq ? "error" : "disabled";
                impl_->state.wechat = next.wechat ? "error" : "disabled";
                impl_->state.ai = next.ai ? "error" : "disabled";
                return;
            }
        }
        impl_->options = next; ++impl_->generation; impl_->pending.clear(); impl_->notificationEvents.clear(); impl_->wakePosted = false; impl_->qqAttention = false;
        impl_->removedNotificationIds.clear(); impl_->removedNotificationOrder.clear();
        impl_->listeningSince = winrt::clock::now().time_since_epoch().count();
        impl_->state.qqRealtime = false; impl_->state.summaryAvailable=false; impl_->listenerAllowed = false;
        impl_->state.qq = !next.enabled || !next.qq ? "disabled" : "access-required";
        impl_->state.wechat = !next.enabled || !next.wechat ? "disabled" : "starting";
        impl_->state.ai = !next.enabled || !next.ai ? "disabled" : "starting";
    }
    impl_->Wake();
}
void IslandNotificationReceiver::SetWakeTarget(HWND target, UINT message, WPARAM cookie) {
    std::lock_guard lock(impl_->mutex);
    if (impl_->stopped) return;
    if (impl_->wakeTarget != target || impl_->wakeTargetMessage != message || impl_->wakeTargetCookie != cookie)
        impl_->wakePosted = false;
    impl_->wakeTarget = target;
    impl_->wakeTargetMessage = target ? message : 0;
    impl_->wakeTargetCookie = target ? cookie : 0;
    impl_->PostPendingWake();
}
bool IslandNotificationReceiver::RequestAccess(bool userInitiated) {
    if(!userInitiated)return false;
    {
        std::lock_guard lock(impl_->mutex);
        if(impl_->stopped||impl_->requesting||impl_->listenerAllowed||impl_->listenerDenied||
           !impl_->options.enabled||(!impl_->options.qq&&!impl_->options.ai))return false;
        impl_->requesting=true;
    }
    const auto done=[weak=std::weak_ptr<Impl>(impl_)]{
        if(const auto self=weak.lock()){
            {std::lock_guard lock(self->mutex);self->requesting=false;self->dirty=true;}
            self->Wake();
        }
    };
    // Like BrimDeck's WindowsNoticeSource, request only on a settings click,
    // from the UI thread. The receiver rechecks GetAccessStatus on completion.
    try{
        const auto listener=UserNotificationListener::Current();
        if(listener.GetAccessStatus()!=Access::Unspecified){done();return false;}
        listener.RequestAccessAsync().Completed([done](auto&&,auto&&){done();});
        return true;
    }catch(...){done();return false;}
}
NotificationReceiverState IslandNotificationReceiver::Snapshot() const {
    std::lock_guard lock(impl_->mutex); return impl_->state;
}
std::vector<ReceivedIslandNotification> IslandNotificationReceiver::Drain() {
    std::lock_guard lock(impl_->mutex);
    std::vector<ReceivedIslandNotification> result;
    result.reserve(impl_->pending.size());
    if(!impl_->pending.empty()&&!popup::IsUnlocked())impl_->pending.clear();
    while (!impl_->pending.empty()) { result.push_back(std::move(impl_->pending.front())); impl_->pending.pop_front(); }
    impl_->wakePosted = false;
    return result;
}
bool IslandNotificationReceiver::OpenApp(std::string_view source, NotificationOpenOrigin origin) {
    if (source != "qq" && source != "wechat") return false;
    {
        std::lock_guard lock(impl_->mutex);
        if (impl_->stopped) return false;
        if (origin == NotificationOpenOrigin::Popup &&
            (!impl_->options.enabled || (source == "qq" ? !impl_->options.qq : !impl_->options.wechat))) return false;
    }
    struct Search { std::string_view source; HWND window = nullptr; } search{source};
    EnumWindows([](HWND window, LPARAM data) -> BOOL {
        auto& context = *reinterpret_cast<Search*>(data);
        if (!IsWindowVisible(window) || GetWindow(window, GW_OWNER) || !ApplicationWindow(window, context.source)) return TRUE;
        context.window = window; return FALSE;
    }, reinterpret_cast<LPARAM>(&search));
    if (!search.window || !ApplicationWindow(search.window, source))
        return origin == NotificationOpenOrigin::History && OpenInstalledApp(source);
    ShowWindowAsync(search.window, SW_RESTORE);
    return SetForegroundWindow(search.window) != FALSE;
}
void IslandNotificationReceiver::Shutdown() {
    if (!impl_) return;
    {
        std::lock_guard lock(impl_->mutex);
        if (impl_->stopped) return;
        impl_->stopped = true; ++impl_->generation; impl_->pending.clear(); impl_->state = {}; impl_->qqAttention = false;
        impl_->notificationEvents.clear();
        impl_->wakeTarget = nullptr; impl_->wakeTargetMessage = 0; impl_->wakeTargetCookie = 0; impl_->wakePosted = false;
    }
    if (!worker_.joinable()) return;
    impl_->Wake();
    bool done;
    { std::unique_lock lock(impl_->mutex); done = impl_->wake.wait_for(lock, std::chrono::milliseconds(750), [this] { return impl_->done; }); }
    // The worker owns shared state and never calls the UI. A broken system
    // service therefore cannot block closing Lume or use a destroyed session.
    if (done) worker_.join(); else worker_.detach();
}
}
