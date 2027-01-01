#include "platform/windows/dynamic_island/notification_receiver.h"
#include "platform/windows/dynamic_island/notification_ffi.h"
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
#include "platform/windows/text_util.h"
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
#include <utility>

namespace lume::platform::windows {
namespace policy = notice_policy;
namespace {
constexpr UINT WakeMessage = WM_APP + 0x361;
bool Same(const NotificationReceiverOptions& a, const NotificationReceiverOptions& b) {
    return a.enabled == b.enabled && a.qq == b.qq && a.wechat == b.wechat && a.preview == b.preview &&
        a.wechatSummaries == b.wechatSummaries && a.ai == b.ai;
}
bool Listening(const NotificationReceiverOptions& o) {return policy::lens_notice_access(&o,false,false,false).listening;}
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
}

bool IsWeChatNotificationSource(std::wstring_view id) {
    return policy::lens_notice_aumid(policy::Borrow("wechat"),policy::View(id)) || MatchesInstalledNotificationApp("wechat",id,id);
}
bool IsQQNotificationSource(std::wstring_view id) {
    return policy::lens_notice_aumid(policy::Borrow("qq"),policy::View(id)) || MatchesInstalledNotificationApp("qq",id,id);
}
bool IsQQExecutablePath(std::wstring_view path) {
    return path.size()<=32767 && policy::lens_notice_exe(policy::Borrow("qq"),policy::View(Lower(path)));
}
bool IsWeChatExecutablePath(std::wstring_view path) {
    return path.size()<=32767 && policy::lens_notice_exe(policy::Borrow("wechat"),policy::View(Lower(path)));
}
bool MatchesInstalledNotificationApp(std::string_view source,std::wstring_view identity,std::wstring_view target) {
    // Preserve the host CRT's case folding for local paths.
    if(target.size()>32767)return false;
    const auto path=Lower(target);
    return policy::lens_notice_path(policy::Borrow(source),policy::View(path),policy::View(identity),
        identity.size()==target.size()&&Lower(identity)==path);
}
QQNotificationChannel SelectQQNotificationChannel(bool enabled, bool /*packaged*/,
                                                  QQNotificationAccess access, bool systemUsable) {
    return static_cast<QQNotificationChannel>(policy::lens_notice_channel(enabled,access==QQNotificationAccess::Allowed,systemUsable));
}
QQNotificationDeduplicator::QQNotificationDeduplicator():seen_(policy::lens_notice_seen_new(Capacity)){}
QQNotificationDeduplicator::~QQNotificationDeduplicator(){policy::lens_notice_seen_drop(seen_);}
void QQNotificationDeduplicator::Reset(std::int64_t since){policy::lens_notice_seen_reset(seen_,since);}
bool QQNotificationDeduplicator::CanAccept(std::uint32_t id,std::int64_t at)const{
    return policy::lens_notice_seen_can(seen_,id,at,false);
}
bool QQNotificationDeduplicator::Accept(std::uint32_t id,std::int64_t at){
    return policy::lens_notice_seen_add(seen_,id,at,false,0);
}
bool QQNotificationDeduplicator::CanRefresh(std::uint32_t id,std::int64_t at)const{
    return policy::lens_notice_seen_can(seen_,id,at,true);
}
bool QQNotificationDeduplicator::AcceptVersion(std::uint32_t id,std::int64_t at,std::size_t hash){
    return policy::lens_notice_seen_add(seen_,id,at,true,hash);
}

// Titles and bodies are bounded in UTF-16 code units. Distinct Windows toast
// elements can legitimately repeat. Only dedupe overlapping UIA text nodes.
namespace popup {
using View = std::wstring_view;
using Microsoft::WRL::ComPtr;
constexpr std::size_t TitleLimit=256, BodyLimit=8192;
bool Selected(const NotificationReceiverOptions& o,std::string_view source) {
    return policy::lens_notice_selected(&o,policy::Borrow(source));
}
std::wstring AiName(View id){
    const auto name=policy::lens_notice_ai(policy::View(id));
    return std::wstring(name.data,name.data+name.size);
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
    return policy::lens_notice_access(&o,denied,unlocked,false).preview;
}
bool HeaderOnly(const NotificationReceiverOptions& o,bool denied,bool system){
    return policy::lens_notice_access(&o,denied,false,system).header;
}
std::wstring Clean(View text,std::size_t maximum){
    std::wstring result;
    policy::lens_notice_clean(policy::View(text),maximum,policy::Space,
        {&result,[](void* ctx,policy::Text value,policy::Text)noexcept{*static_cast<std::wstring*>(ctx)=policy::Copy(value);}});
    return result;
}
using Json=nlohmann::json;
std::wstring Field(const Json& item,const char* name,std::size_t limit){
    auto it=item.find(name);
    if(it==item.end()||!it->is_string())return {};
    const auto& utf8=it->get_ref<const std::string&>();
    return utf8.size()<=4*limit?Clean(text::Wide(utf8),limit):std::wstring{};
}
struct Content{
    std::wstring title,body,last;
    std::vector<std::string> rows;
    void Add(View raw,bool heading,bool sameBounds=false){
        auto line=Clean(raw,BodyLimit);
        const auto plan=policy::lens_notice_line(policy::View(line),heading,sameBounds&&line==last,!title.empty(),body.size());
        if(plan==policy::Line::Skip)return;
        last=line;
        rows.emplace_back(text::Utf8(line));
        if(plan==policy::Line::Heading){title=std::move(line);return;}
        if(plan==policy::Line::RowOnly)return;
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
            const auto result=InvokeBrim({{"op","toast"},{"appId",text::Utf8(id)},
                                          {"name",text::Utf8(name)},{"lines",rows}});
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
    if(notice.source!="ai"||app.empty())return;
    notice.app=app;
    ReceivedIslandNotification formatted;
    policy::lens_notice_label(policy::View(app),policy::View(notice.title),policy::View(notice.body),
        policy::Space,policy::Write(formatted));
    if(!formatted.title.empty()){
        notice.title=std::move(formatted.title);notice.body=std::move(formatted.body);
    }
}
std::string VisibleApp(View identity){return policy::lens_notice_visible(policy::View(identity)).String();}
bool AccessRevoked(bool available,bool oldDenied,bool allowed,bool denied){
    return policy::lens_notice_revoked(available,oldDenied,allowed,denied);
}
bool SummaryAllowed(const NotificationReceiverOptions& o,bool unlocked){
    return policy::lens_notice_access(&o,false,unlocked,false).summary;
}
void Normalize(ReceivedIslandNotification& notice){
    ReceivedIslandNotification formatted;
    policy::lens_notice_normalize(policy::Borrow(notice.source),policy::View(notice.title),policy::View(notice.body),
        policy::Space,policy::Write(formatted));
    notice.title=std::move(formatted.title);notice.body=std::move(formatted.body);
}
bool Placeholder(const ReceivedIslandNotification& item){
    return policy::lens_notice_placeholder(policy::View(item.title),policy::View(item.body));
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
    policy::Banner state{};
    std::string source;
    bool Update(const ReceivedIslandNotification& item,std::uint64_t& serial){
        const std::hash<View> hash;
        const policy::Version next{hash(item.title),hash(item.body),item.body.size(),
            hash(View(item.body).substr(0,state.length)),hash(View{}),item.source==source,!item.title.empty()};
        if(!policy::lens_notice_banner(&state,&next,&serial))return false;
        source=item.source;
        return true;
    }
};
struct Recent{
    policy::Recent state{};
    bool Accept(std::size_t hash,Origin origin,ULONGLONG now){
        return policy::lens_notice_recent(&state,hash,static_cast<unsigned>(origin),now);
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
    std::unique_ptr<policy::Events,decltype(&policy::lens_notice_events_drop)> events{
        policy::lens_notice_events_new(),policy::lens_notice_events_drop};
    bool Removed(std::uint32_t id) const {return policy::lens_notice_was_removed(events.get(),id);}
    void ClearEvents(bool reset=false){policy::lens_notice_events_clear(events.get(),reset);}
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
        if (policy::lens_notice_should_post(stopped, pending.size(), wakeTarget != nullptr, wakeTargetMessage, wakePosted))
            wakePosted = PostMessageW(wakeTarget, wakeTargetMessage, wakeTargetCookie, 0) != FALSE;
    }
    struct AttentionState{
        policy::Attention timer{};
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
            notice.id+=":"+std::to_string(version.state.label);
        }
        const auto now=GetTickCount64();
        if(!recent[channel].Accept(popup::Fingerprint(notice),origin,now))return;
        if(channel<attention.size()){
            auto& fallback=attention[channel];
            const auto plan=policy::lens_notice_merge(&fallback.timer,now,
                origin==popup::Origin::Attention||popup::Placeholder(notice));
            if(plan==policy::Merge::Drop)return;
            if(plan==policy::Merge::Save)fallback.placeholder=notice.id;
            if(plan==policy::Merge::Reuse)notice.id=std::move(fallback.placeholder);
        }
        const auto action = policy::lens_notice_push(this, pending.size(), [](const void* receiver, std::size_t i) noexcept {
            return policy::Identify(static_cast<const Impl*>(receiver)->pending[i]);
        }, policy::Identify(notice));
        if (action.slot < pending.size()) pending[action.slot] = std::move(notice);
        else {
            if (action.evict) pending.pop_front();
            pending.push_back(std::move(notice));
        }
        if (action.wake) PostPendingWake();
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
        if(policy::lens_notice_flash(&attention[qq?0:1].timer,&last,now,&current,qq,listenerAllowed,listenerDenied)){
            const auto source=qq?"qq":"wechat";
            Queue({source,std::string(source)+":attention:"+std::to_string(now),{},{}},popup::Origin::Attention);
        }
    }
    // Invoked by the receiver's MTA thread outside mutex. Clear Rust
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
        nextSummary=policy::lens_notice_next_summary(now,lastFlash,flashed);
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
                        notice.id=notice.source+":visible:"+std::to_string(item.version.state.label);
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
            auto& slot=attention[i].timer;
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
    void Dismiss(std::uint32_t id) {
        pending.erase(std::remove_if(pending.begin(), pending.end(), [id](const auto& item) {
            return policy::lens_notice_matches_event(policy::Identify(item),id);
        }), pending.end());
        if (pending.empty()) wakePosted = false;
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
            if(id&&!app.empty()&&!popup::Source(current,app).empty()&&
               policy::lens_notice_brim_event(events.get(),id,expected,policy::View(app))) dirty=true;
        }
    }
    using Weak = std::weak_ptr<Impl>;
    static void Signal(std::uintptr_t ctx, std::uint64_t expected, std::uint32_t id,
                       bool removed, bool release) noexcept {
        auto port = reinterpret_cast<Weak*>(ctx);
        if (release) { delete port; return; }
        try {
            if (const auto self = port->lock()) {
                {
                    std::lock_guard lock(self->mutex);
                    if (!self->Current(expected) || !self->listenerAllowed || self->listenerDenied) return;
                    if (removed) self->Dismiss(id);
                    if (policy::lens_notice_signal(self->events.get(),id,expected,removed)) self->dirty = true;
                }
                self->Wake();
            }
        } catch (...) {}
    }
    static unsigned Gate(void* owner, std::uint64_t expected, std::uint32_t id, policy::Text app) noexcept {
        try {
            auto& self = *static_cast<Impl*>(owner);
            std::lock_guard lock(self.mutex);
            if (!self.Current(expected)) return 0;
            if (!app.ptr) return 1;
            if (!self.listenerAllowed || self.listenerDenied || self.Removed(id) ||
                popup::Source(self.options, {app.ptr,app.size}).empty()) return 1;
            return self.options.preview ? 3u : 2u;
        } catch (...) { return 0; }
    }
    static void Status(void* owner, std::uint64_t expected, unsigned code) noexcept {
        try {
            auto& self = *static_cast<Impl*>(owner);
            std::lock_guard lock(self.mutex);
            if (!self.Current(expected)) return;
            // Current() may be unavailable without package identity. Preserve
            // earlier denial and revoke a previously allowed content lease.
            const bool denied = code==2 || (code==3 && (self.listenerAllowed || self.listenerDenied)) ||
                                (code==4 && self.listenerDenied);
            self.SetAccess(code==1,denied);
            if (code!=1) {
                self.ClearEvents(true);
                self.qqAttention=false; self.state.qqRealtime=false;
                if (self.options.qq && self.state.qq!="requesting")
                    self.state.qq=denied ? "denied" : "access-required";
            }
        } catch (...) {}
    }
    static policy::Batch* Take(void* owner, std::uint64_t expected) noexcept {
        auto& self = *static_cast<Impl*>(owner);
        std::lock_guard lock(self.mutex);
        return self.Current(expected) ? policy::lens_notice_events_take(self.events.get(),expected) : nullptr;
    }
    static void Publish(void* owner, std::uint64_t expected, std::uint32_t id, std::int64_t created,
                        policy::Text app, policy::Seen* seen, const void* toast) noexcept {
        try {
            auto& self = *static_cast<Impl*>(owner);
            const popup::View identity{app.ptr,app.size};
            std::string source;
            {
                std::lock_guard lock(self.mutex);
                if (!self.Current(expected) || !self.listenerAllowed || self.listenerDenied || self.Removed(id)) return;
                source=popup::Source(self.options,identity);
                if (source.empty()) return;
            }
            ReceivedIslandNotification item{source,source+":"+std::to_string(id)+":"+std::to_string(created),{},{}};
            if (toast && popup::IsUnlocked()) {
                popup::Content text;
                const bool ok=policy::lens_toast_lines(toast,&text,[](void* out,policy::Text line,bool heading) noexcept {
                    auto& lines = *static_cast<popup::Content*>(out);
                    try { lines.Add({line.ptr,line.size},heading); }
                    catch (...) { lines={}; return false; }
                    return lines.body.size()<popup::BodyLimit;
                });
                if (ok && popup::IsUnlocked()) {
                    text.PublishToast(item,identity,source=="ai"?popup::AiName(identity):
                        source=="qq"?popup::View(L"QQ"):popup::View(L"WeChat"));
                    if(source=="ai")popup::LabelAi(item,popup::AiName(identity));
                }
            }
            std::lock_guard lock(self.mutex);
            if (self.Current(expected) && self.listenerAllowed && !self.listenerDenied && !self.Removed(id) &&
                popup::Selected(self.options,source) && policy::lens_notice_seen_add(seen,id,created,true,popup::Fingerprint(item)))
                self.Queue(std::move(item));
        } catch (...) {}
    }
    static bool Log(void* owner, std::uint64_t expected, unsigned op) noexcept {
        auto& self = *static_cast<Impl*>(owner);
        try {
            if (op==0) self.StopLog();
            else {
                NotificationReceiverOptions current;
                { std::lock_guard lock(self.mutex);
                  if (!self.Current(expected) || !self.listenerAllowed || self.listenerDenied) return self.logActive;
                  current=self.options; }
                if (op==1) self.StartLog();
                else self.LogSignals(current,expected);
            }
        } catch (...) { self.dirty=true; }
        return self.logActive;
    }
    void Run() {
        threadId = GetCurrentThreadId();
        MSG message{}; PeekMessageW(&message, nullptr, 0, 0, PM_NOREMOVE);
        std::unique_ptr<policy::Listener,decltype(&policy::lens_toast_drop)> listener(
            policy::lens_toast_new({this,reinterpret_cast<std::uintptr_t>(new Weak(weak_from_this())),
                Signal,Gate,Status,Take,Publish,Log,[](void* owner,const char* stage,std::int32_t code) noexcept {
                    try {static_cast<Impl*>(owner)->Failure(stage,code);} catch (...) {}
                }}), policy::lens_toast_drop);
        HWND attentionWindow = nullptr;
        std::uint64_t observed = ~std::uint64_t{0};
        ULONGLONG nextAttentionAttempt = 0;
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
                    policy::lens_toast_reset(listener.get());
                    lock.lock();
                    wake.wait(lock, [this] { return stopped || Sources(); });
                }
                if (stopped) break;
                current = options; expected = generation; listenSince = listeningSince;
            }
            if (observed != expected) {
                retryLog=0;
                nextAttentionAttempt = 0; observed = expected; lastWechat = lastQQ = 0;
                popups.clear(); newBaseline=true; nextVisibility=0; visibleReader={}; attention={};
                ClearSummaries();systemVersions.clear();recent={};
                failures.clear();
            }
            const auto poll=policy::lens_toast_poll(listener.get(),expected,listenSince,
                dirty.exchange(false),current.preview,packaged);
            const auto channel=static_cast<QQNotificationChannel>(poll.channel);
            const bool attentionWanted = current.wechat || (current.qq && channel == QQNotificationChannel::Attention);
            if (attentionWanted) {
                if (!attentionWindow && GetTickCount64() >= nextAttentionAttempt) {
                    nextAttentionAttempt = GetTickCount64() + 30000;
                    attentionWindow = CreateAttentionWindow();
                }
            } else if (attentionWindow) {
                DeregisterShellHookWindow(attentionWindow); DestroyWindow(attentionWindow); attentionWindow = nullptr;
            }
            bool system=channel==QQNotificationChannel::System;
            {
                std::lock_guard lock(mutex);
                if(expected==generation){
                    const auto plan=policy::lens_notice_connection(&current,static_cast<unsigned>(channel),
                        listenerAllowed,listenerDenied,poll.realtime,poll.apartment,attentionWindow!=nullptr,requesting);
                    system=plan.system;
                    state.qqRealtime=plan.realtime;
                    qqAttention=plan.attention;
                    state.qq=plan.qq.String();
                    if(plan.ai.size)state.ai=plan.ai.String();
                    if(plan.wechat.size)state.wechat=plan.wechat.String();
                    if(plan.clearQQ)ClearSource("qq");
                }
            }
            try{PollVisible(current,expected,system);}catch(...){visibleReader={};ClearSummaries();}
            // Shell notifications are event driven. The five-second QQ sync
            // repairs a missed change event and rechecks permission revocation.
            DWORD waitMilliseconds = 500;
            if (poll.apartment) {
                const auto now = GetTickCount64();
                const auto nextRead = poll.next;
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
                if (attentionWindow) { DeregisterShellHookWindow(attentionWindow); DestroyWindow(attentionWindow); attentionWindow = nullptr; }
                policy::lens_toast_reset(listener.get());
            }
        }
        if (attentionWindow) { DeregisterShellHookWindow(attentionWindow); DestroyWindow(attentionWindow); }
        visibleReader={};ClearSummaries();
        listener.reset();
        { std::lock_guard lock(mutex); pending.clear(); ClearEvents(); state.qqRealtime = false; wakePosted = false; done = true; }
        wake.notify_all(); threadId = 0;
    }
};

IslandNotificationReceiver::IslandNotificationReceiver() : impl_(std::make_shared<Impl>()) {}
IslandNotificationReceiver::~IslandNotificationReceiver() { Shutdown(); }
void IslandNotificationReceiver::Configure(NotificationReceiverOptions next) {
    {
        std::lock_guard lock(impl_->mutex);
        if (impl_->stopped || Same(impl_->options, next)) return;
        const auto setStarting=[&](bool error){
            const auto status=policy::lens_notice_starting(&next,error);
            impl_->state.qq=status.qq.String();
            impl_->state.wechat=status.wechat.String();
            impl_->state.ai=status.ai.String();
        };
        // Start before publishing the options so a failed start is retryable.
        if (Listening(next) && !worker_.joinable()) {
            try { worker_ = std::thread([self = impl_] { self->Run(); }); }
            catch (...) {
                setStarting(true);
                return;
            }
        }
        impl_->options = next; ++impl_->generation; impl_->pending.clear(); impl_->ClearEvents(true); impl_->wakePosted = false; impl_->qqAttention = false;
        impl_->listeningSince = policy::lens_toast_utc();
        impl_->state.qqRealtime = false; impl_->state.summaryAvailable=false; impl_->listenerAllowed = false;
        setStarting(false);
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
    auto weak = new (std::nothrow) Impl::Weak(impl_);
    if (!weak) { std::lock_guard lock(impl_->mutex); impl_->requesting=false; return false; }
    return policy::lens_toast_request(reinterpret_cast<std::uintptr_t>(weak),[](std::uintptr_t ctx) noexcept {
        std::unique_ptr<Impl::Weak> port(reinterpret_cast<Impl::Weak*>(ctx));
        if (const auto self=port->lock()) {
            {std::lock_guard lock(self->mutex); self->requesting=false; if(self->stopped)return; self->dirty=true;}
            self->Wake();
        }
    });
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
        impl_->ClearEvents();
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
