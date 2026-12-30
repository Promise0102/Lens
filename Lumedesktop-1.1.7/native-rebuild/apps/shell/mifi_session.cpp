#include "apps/shell/mifi_session.h"
#include "apps/shell/mifi_feed.h"
#include "apps/shell/widget_session_common.h"
#include "platform/windows/local_settings_file_store.h"
#include "platform/windows/material/glass_scope.h"
#include "platform/windows/widget_ui/widget_corner.h"
#include "vendor/nlohmann/json.hpp"
#include <windowsx.h>
#include <algorithm>
#include <array>
#include <filesystem>
#include <utility>

namespace lume::shell {
using namespace platform::windows;
namespace {
constexpr widget::Limits kLimits{328,304,264,250,680,540};
constexpr widget::Limits kLoadLimits{328,304,264,128,680,540};
constexpr UINT_PTR kCardTimer = 0x4d46;
constexpr wchar_t kDefaultAddress[] = L"http://192.168.66.1:6677/";

// The address is local UI configuration. The login session stays inside MiFi.exe.
std::wstring ReadAddress(const LocalSettingsFileStore& files) {
    wchar_t folder[MAX_PATH]{};
    const auto n = GetEnvironmentVariableW(L"LOCALAPPDATA",folder,MAX_PATH);
    if (!n || n >= MAX_PATH) return kDefaultAddress;
    const auto file = std::filesystem::path(folder)/L"Lume-MiFi"/L"settings.json";
    std::string raw;
    if (!files.ReadBounded(file.u8string(),16384,raw)) return kDefaultAddress;
    const auto settings = nlohmann::json::parse(raw,nullptr,false);
    const auto entry = settings.find("Url");
    if (entry == settings.end() || !entry->is_string()) return kDefaultAddress;
    const auto& url = entry->get_ref<const std::string&>();
    const std::size_t offset = url.rfind("https://",0) == 0 ? 8u : url.rfind("http://",0) == 0 ? 7u : 0u;
    if (!offset || url.size() > 220) return kDefaultAddress;
    const auto address = url.substr(offset);
    if (address.empty() || address[0] == '/' ||
        (address.find('/') != std::string::npos && address.find('/') != address.size()-1) ||
        address.find_first_not_of("0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz:./-%[]") != std::string::npos)
        return kDefaultAddress;
    return std::wstring(url.begin(),url.end());
}

bool Includes(const WidgetRect& r, float x, float y) {
    return x >= r.x && y >= r.y && x < r.x+r.width && y < r.y+r.height;
}

// One continuous inset ring, so the glow follows the individual message
// rather than the window bounds and stays legible over light wallpapers.
void NewMessageBorder(WidgetCanvas& c,const WidgetRect& box,float scale) {
    const float x=box.x,y=box.y,r=10.f*scale,right=x+box.width,bottom=y+box.height;
    c.Rounded(box,r,0x41d9d0,.12f);
    const auto outline=[&](float width,float alpha) {
        const float inner=r-width*.5f,outer=r+width*.5f;
        constexpr unsigned tint=0x68fae7;
        c.Line(x+r,y,right-r,y,tint,alpha,width);
        c.Line(x+r,bottom,right-r,bottom,tint,alpha,width);
        c.Line(x,y+r,x,bottom-r,tint,alpha,width);
        c.Line(right,y+r,right,bottom-r,tint,alpha,width);
        c.AnnularSector(x+r,y+r,inner,outer,270,90,tint,alpha);
        c.AnnularSector(right-r,y+r,inner,outer,0,90,tint,alpha);
        c.AnnularSector(right-r,bottom-r,inner,outer,90,90,tint,alpha);
        c.AnnularSector(x+r,bottom-r,inner,outer,180,90,tint,alpha);
    };
    outline(6*scale,.065f);
    outline(3*scale,.14f);
    outline(1.35f*scale,.96f);
}

std::wstring Fit(WidgetCanvas& canvas,const std::wstring& value,float width,float size,WidgetTextWeight weight) {
    if (canvas.MeasureText(value,size,weight)<=width) return value;
    std::size_t lo=0,hi=value.size();
    const auto cut=[&](std::size_t n) {
        if(n && value[n-1]>=0xd800 && value[n-1]<=0xdbff)--n;
        return value.substr(0,n)+L"…";
    };
    while(lo<hi) {
        const auto mid=(lo+hi+1)/2;
        if (canvas.MeasureText(cut(mid),size,weight)<=width) lo=mid;
        else hi=mid-1;
    }
    return cut(lo);
}

// WidgetCanvas already scales DIPs for the monitor. Ask Windows for the icon
// label height at 96 DPI so neither the monitor nor the card scales it twice.
float SmsBodySize() {
    LOGFONTW icon{};
    if (!SystemParametersInfoForDpi(SPI_GETICONTITLELOGFONT,sizeof(icon),&icon,0,96) || !icon.lfHeight)
        return 13.f;
    const float height=static_cast<float>(icon.lfHeight);
    return (height<0 ? -height : height)+1.f;
}

struct SmsLayout {
    static constexpr float senderSize=13.f,clockSize=11.f,heading=19.f;
    const float size=SmsBodySize();
    const float line=std::max(19.f,1.45f*size);
    bool TwoLines(float rowHeight) const {
        return rowHeight>=heading+2*line+13.f;
    }
};
}

struct MifiSession::Impl {
    Impl(HINSTANCE instance,std::string file,Notify callback,Open launcher)
        : path(std::move(file)),notify(std::move(callback)),open(std::move(launcher)),
          store(files,kLoadLimits),prefs(widget::Clamped(store.Load(path).value,kLimits)),
          window(instance,L"Lens · WiFi 小窗",kLimits,Ports()) {
        // The four supported surface choices never use the generic solid panel.
        prefs.solid=false;
        std::string choice;
        if (files.ReadBounded(path+".button",64,choice) && choice=="hidden") showButton=false;
    }
    ~Impl() { Shutdown(); }

    WidgetWindowPorts Ports() {
        WidgetWindowPorts p{};
        p.glass=true;
        p.glassScope=glass_scope::Mifi;
        p.hoverPane=false;
        p.supportsNoMaterial=true;
        p.cornerRadius=[](float,float){return widget_corner::Resolve(glass_scope::Mifi,widget_corner::Default);};
        p.draw = [this](WidgetCanvas& c,float w,float h) { Draw(c,w,h); };
        p.action = [this](WidgetAction action,const widget::Preferences& bounds) { Native(action,bounds); };
        // The shared menu's refresh entry is weather-specific. This card polls
        // its own feed and only needs the standard settings/material actions.
        p.canRefresh = false;
        p.interactiveAt = [this](float x,float y) { return At(x,y)>=0; };
        p.event = [this](HWND hwnd,UINT msg,WPARAM w,LPARAM l) { return Event(hwnd,msg,w,l); };
        return p;
    }

    void Draw(WidgetCanvas& c,float w,float h) {
        using Weight = WidgetTextWeight;
        using Align = WidgetTextAlign;
        const float s=std::clamp(std::min(w/304.f,h/296.f),.82f,1.85f);
        const float pad=17.f*s, body=w-2*pad;
        // The native window owns the entire surface. A second panel here
        // would mask glass controls and linger when switching to "none".
        const float cx=pad+16*s,cy=32*s;
        for(int j=0;j<3;++j) {
            const float outer=(16.f-4.1f*static_cast<float>(j))*s;
            c.AnnularSector(cx,cy,outer-2.35f*s,outer,0,360,0xffffff,.18f);
            c.AnnularSector(cx,cy,outer-2.35f*s,outer,-51,102,0xffffff);
        }
        c.Ellipse({cx-1.9f*s,cy-1.9f*s,3.8f*s,3.8f*s},0xffffff);
        auto host=address.substr(address.find(L"//")+2);
        if (!host.empty()&&host.back()==L'/')host.pop_back();
        const float left=pad+42*s;
        const float titleWidth=w-left-(showButton?92.f:29.f)*s;
        c.Text(L"WiFi",{left,9*s,53*s,26*s},19.5f*s,0xffffff,1.f,Weight::Bold);
        const bool ready=data.status==L"ok"||data.status==L"partial";
        const auto badge=data.demo?L"模拟数据":data.status==L"login"?L"待登录":
            data.status==L"offline"?L"未连接":data.status==L"partial"?L"部分可用":
            ready?L"已连接":L"连接中";
        c.Ellipse({left+54*s,20*s,5*s,5*s},data.demo?0xf4c381:ready?0x74ebd4:0xb1b7c2);
        c.Text(badge,{left+64*s,12*s,titleWidth-65*s,21*s},11*s,0xffffff,.78f,Weight::Medium);
        c.Text(Fit(c,host,titleWidth,11.5f*s,Weight::Medium),{left,33*s,titleWidth,16*s},
               11.5f*s,0xffffff,.74f,Weight::Medium);
        if(showButton) {
            // Leave the top right corner free for the native hover-close control.
            button={w-89*s,18*s,61*s,28*s};
            const bool hot=hover==0;
            c.Rounded(button,14*s,0xffffff,pressed==0&&hot?.34f:hot?.23f:.115f);
            for(int row=0;row<2;++row)for(int col=0;col<2;++col)
                c.Rounded({button.x+(10.f+6.f*static_cast<float>(col))*s,
                           button.y+(9.f+6.f*static_cast<float>(row))*s,4.4f*s,4.4f*s},1.3f*s,0xffffff,.96f);
            c.Text(L"管理",{button.x+25*s,button.y,29*s,button.height},12*s,0xffffff,.98f,Weight::Semibold,Align::Center);
        } else button={};
        const float column=body/3;
        const auto metric=[&](int i,const std::wstring& value,const wchar_t* label) {
            const float x=pad+static_cast<float>(i)*column;
            const std::wstring shown=value.empty()?L"—":value;
            float font=18.5f*s;
            while(font>12*s && c.MeasureText(shown,font,Weight::Bold)>column-6*s)font-=.5f*s;
            c.Text(Fit(c,shown,column-5*s,font,Weight::Bold),{x,58*s,column,25*s},font,0xffffff,1.f,Weight::Bold,Align::Center);
            c.Text(label,{x,83*s,column,16*s},11.5f*s,0xffffff,.7f,Weight::Medium,Align::Center);
            if(i>0)c.Line(x,65*s,x,93*s,0xffffff,.16f,.85f);
        };
        metric(0,data.network,L"网络类型");
        metric(1,data.band,L"频段");
        metric(2,data.temp,L"温度");
        c.Line(pad,108*s,w-pad,108*s,0xffffff,.20f,.8f);
        const float y0=114*s,remaining=h-y0-11*s, rowHeight=remaining/3;
        if(!ready||data.messages.empty()) {
            const auto note=data.status==L"login"?L"请打开管理窗口登录路由器":
                data.status==L"offline"?L"设备离线，请检查网络连接":
                data.status==L"partial"?L"暂无可显示的短信":
                ready?L"收件箱暂无短信":L"正在同步设备数据…";
            c.Text(note,{pad,y0,body,remaining},13*s,0xffffff,.73f,Weight::Medium,Align::Center);
            return;
        }
        static const SmsLayout sms;
        for(std::size_t i=0;i<data.messages.size()&&i<3;++i) {
            const auto& msg=data.messages[i];
            const float y=y0+static_cast<float>(i)*rowHeight;
            const std::wstring text=msg.text.empty()?L"（空短信）":msg.text;
            const bool wrap=sms.TwoLines(rowHeight)&&c.MeasureText(text,sms.size,Weight::Normal)>body;
            const float textTop=y+(rowHeight-sms.heading-(wrap?2.f:1.f)*sms.line)*.5f;
            const float clockWidth=std::min(body*.43f,c.MeasureText(msg.time,sms.clockSize,Weight::Normal)+3.f);
            const float senderWidth=body-clockWidth-7.f;
            if (i && !msg.fresh && !data.messages[i-1].fresh) c.Line(pad,y,w-pad,y,0xffffff,.105f,.8f);
            if (msg.fresh) NewMessageBorder(c,{pad-7*s,y+3.5f*s,body+14*s,rowHeight-7*s},s);
            c.Text(Fit(c,msg.sender.empty()?L"未知发件人":msg.sender,senderWidth,sms.senderSize,Weight::Semibold),
                {pad,textTop,senderWidth,sms.heading},sms.senderSize,msg.fresh?0x99ffed:0xffffff,.99f,Weight::Semibold);
            c.Text(msg.time,{w-pad-clockWidth,textTop,clockWidth,sms.heading},sms.clockSize,0xffffff,.65f,Weight::Normal,Align::Right);
            // The canvas uses DirectWrite emergency word breaking and character
            // trimming, so long tokens wrap without splitting surrogate pairs.
            if (wrap)
                c.WrappedText(text,{pad,textTop+sms.heading,body,2*sms.line},sms.size,0xffffff,.82f,Weight::Normal,Align::Left,true);
            else
                c.Text(Fit(c,text,body,sms.size,Weight::Normal),
                    {pad,textTop+sms.heading,body,sms.line},sms.size,0xffffff,.82f,Weight::Normal);
        }
    }

    int At(float x,float y) const {return showButton && Includes(button,x,y)?0:-1;}
    void Refresh() {
        bool repaint=feed.Poll(data);
        if (repaint) lastPacket=GetTickCount64();
        const auto now=GetTickCount64();
        if(data.status==L"loading" && now-lastPacket>18000) {
            data={};data.status=L"offline";repaint=true;
        }
        if(now>=nextAddressCheck) {
            const auto next=ReadAddress(files);
            if (next!=address) { address=next;repaint=true; }
            nextAddressCheck=now+10000;
        }
        if(repaint)window.Paint();
    }
    std::optional<LRESULT> Event(HWND hwnd,UINT msg,WPARAM w,LPARAM l) {
        if (stopped) return {};
        if (msg==WM_TIMER && w==kCardTimer) {
            if (!applying) Refresh();
            return 0;
        }
        if (msg==WM_SETCURSOR && LOWORD(l)==HTCLIENT) {
            POINT cursor{};
            if (GetCursorPos(&cursor) && ScreenToClient(hwnd,&cursor)) {
                const auto factor=96.f/static_cast<float>(std::max(48u,GetDpiForWindow(hwnd)));
                if (At(static_cast<float>(cursor.x)*factor,static_cast<float>(cursor.y)*factor)>=0) {
                    SetCursor(LoadCursorW(nullptr,IDC_HAND)); return TRUE;
                }
            }
        }
        if (msg==WM_CAPTURECHANGED) {
            if (pressed>=0) { pressed=-1;window.Paint(); }
            return {};
        }
        if (msg!=WM_LBUTTONDOWN && msg!=WM_LBUTTONUP && msg!=WM_LBUTTONDBLCLK &&
            msg!=WM_MOUSEMOVE && msg!=WM_MOUSELEAVE) return {};
        const auto factor=96.f/static_cast<float>(std::max(48u,GetDpiForWindow(hwnd)));
        const int over=msg==WM_MOUSELEAVE?-1:At(static_cast<float>(GET_X_LPARAM(l))*factor,
                                                   static_cast<float>(GET_Y_LPARAM(l))*factor);
        if (msg==WM_MOUSEMOVE || msg==WM_MOUSELEAVE) {
            if (hover!=over) { hover=over;window.Paint(); }
            return {};
        }
        if (msg==WM_LBUTTONDOWN || msg==WM_LBUTTONDBLCLK) {
            if (over<0) return {};
            hover=pressed=over;SetCapture(hwnd);window.Paint();return 0;
        }
        if (pressed<0) return {};
        const auto start=pressed;pressed=-1;
        if (GetCapture()==hwnd) ReleaseCapture();
        window.Paint();
        if (start==over && open) open(L"open");
        return 0;
    }
    void StopRuntime() {
        if (const auto hwnd=window.Handle()) KillTimer(hwnd,kCardTimer);
        hover=pressed=-1;
        feed.Stop(); data={};
        window.Stop();
    }
    bool Runtime(const widget::Preferences& value) {
        if (!value.enabled) { StopRuntime();return window.Configure(value); }
        const bool starting = !window.Handle();
        if (starting) address=ReadAddress(files);
        if (!window.Configure(value) || !window.Start()) return false;
        if (starting) {
            lastPacket=GetTickCount64();
            if(feed.Start()) { if(open)open(L"widget"); }
            else data.status=L"offline";
        }
        SetTimer(window.Handle(),kCardTimer,1000,nullptr);
        return true;
    }
    bool Restore() {
        if (stopped || applying) return false;
        applying=true;
        const bool ok=Runtime(prefs);
        if (!ok) { error=window.PlacementFailed()?L"layer":L"runtime";StopRuntime(); }
        else error.clear();
        applying=false;return ok;
    }
    bool Apply(widget::Preferences next) {
        if (stopped || applying) return false;
        next.solid=false;
        applying=true;
        if (!Runtime(next)) {
            const bool placement=window.PlacementFailed();
            error=!Runtime(prefs)?L"rollback":placement?L"layer":L"runtime";
        } else {
            if (next.enabled) {
                const auto bounds=widget::Clamped(window.PreferredBounds(),kLimits);
                next.x=bounds.x;next.y=bounds.y;next.placed=bounds.placed;
                next.width=bounds.width;next.height=bounds.height;
            }
            if (store.Save(path,next)) { prefs=next;error.clear(); }
            else error=Runtime(prefs)?L"save":L"rollback";
        }
        applying=false;
        return error.empty();
    }
    void ResetAppearance() {
        if (resetGlass && !resetGlass()) error=L"save";
        if (window.Handle()) window.Paint();
    }
    void Native(WidgetAction action,const widget::Preferences& bounds) {
        if (applying || stopped) return;
        if (action==WidgetAction::Settings) { if (open) open(L"open");return; }
        if (const auto next=widget_session::ActionPreferences(action,prefs,bounds,kLimits,false)) {
            if (Apply(*next) && action==WidgetAction::Reset) ResetAppearance();
            if (notify) notify(State());
        }
    }
    void Shutdown() { if (!stopped) { stopped=true;StopRuntime(); } }
    std::wstring State() const {
        const auto material=prefs.transparent?L"none":prefs.acrylic?L"acrylic":
            prefs.frosted?L"frosted-glass":L"liquid-glass";
        return std::wstring(L"{\"version\":1,\"type\":\"mifi-state\",\"enabled\":")+
            (prefs.enabled?L"true":L"false")+L",\"running\":"+
            (window.Handle()?L"true":L"false")+L",\"showButton\":"+(showButton?L"true":L"false")+
            L",\"material\":\""+material+L"\",\"error\":\""+error+L"\"}";
    }
    std::optional<std::wstring> HandleMessage(std::wstring_view message) {
        if (stopped || applying || message.size()>512 || message.find(L"\"mifi\"")==std::wstring_view::npos) return {};
        const auto cmd=nlohmann::json::parse(message.begin(),message.end(),nullptr,false);
        if (!cmd.is_object() || !cmd.contains("version") || !cmd["version"].is_number_integer() || cmd["version"]!=1 ||
            !cmd.contains("scope") || cmd["scope"]!="mifi" || !cmd.contains("action") || !cmd["action"].is_string()) return {};
        const auto& action=cmd["action"].get_ref<const std::string&>();
        if (cmd.size()!=(action=="material"?4u:3u)) return {};
        if (action=="material" || action=="resetMaterial") {
            const bool reset=action=="resetMaterial";
            if (!reset && (!cmd.contains("value") || !cmd["value"].is_string())) return State();
            const auto value=reset?std::string("liquid-glass"):cmd["value"].get<std::string>();
            if (value!="liquid-glass" && value!="frosted-glass" && value!="acrylic" && value!="none") return State();
            auto next=prefs;
            next.frosted=value=="frosted-glass";
            next.acrylic=value=="acrylic";
            next.transparent=value=="none";
            if (Apply(next) && reset) ResetAppearance();
        } else if (action=="showButton" || action=="hideButton") {
            const bool next=action=="showButton";
            const auto pref=path+".button",tmp=pref+".tmp";
            if (path.empty() || !files.Write(tmp,next?"shown":"hidden") || !files.Rename(tmp,pref)) {
                if(!path.empty()) files.Remove(tmp);
                error=L"save";
            } else {
                error.clear();showButton=next;pressed=hover=-1;
                if(window.Handle())window.Paint();
            }
        } else if (action=="enable" || action=="disable") {
            auto next=prefs;next.enabled=action=="enable";Apply(next);
        } else if (action=="open" || action=="monitor" || action=="advanced" || action=="sms" || action=="traffic") {
            if (open) open(std::wstring(action.begin(),action.end()));
        } else return {};
        return State();
    }
    std::string path;
    Notify notify;
    Open open;
    std::function<bool()> resetGlass;
    LocalSettingsFileStore files;
    widget::PreferencesStore store;
    widget::Preferences prefs;
    std::wstring address=kDefaultAddress,error;
    int pressed=-1,hover=-1;
    bool stopped=false,applying=false;
    bool showButton=true;
    WidgetRect button{};
    MifiFeed feed;
    MifiSnapshot data{};
    ULONGLONG lastPacket=0,nextAddressCheck=0;
    NativeWidgetWindow window;
};

MifiSession::MifiSession(HINSTANCE instance,std::string path,Notify notify,Open open)
    : impl_(std::make_unique<Impl>(instance,std::move(path),std::move(notify),std::move(open))) {}
MifiSession::~MifiSession()=default;
bool MifiSession::Restore() { return impl_->Restore(); }
void MifiSession::Shutdown() { impl_->Shutdown(); }
void MifiSession::SetGlassResetHandler(std::function<bool()> reset) { impl_->resetGlass=std::move(reset); }
HWND MifiSession::Handle() const { return impl_->window.Handle(); }
std::wstring MifiSession::State() const { return impl_->State(); }
std::optional<std::wstring> MifiSession::HandleMessage(std::wstring_view message) { return impl_->HandleMessage(message); }
}

