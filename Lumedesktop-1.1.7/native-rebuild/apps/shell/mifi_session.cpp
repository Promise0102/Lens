#include "apps/shell/mifi_session.h"
#include "apps/shell/mifi_feed.h"
#include "apps/shell/widget_session_common.h"
#include "platform/windows/local_settings_file_store.h"
#include "platform/windows/material/glass_scope.h"
#include "platform/windows/widget_ui/widget_corner.h"
#include <windowsx.h>
#include <algorithm>
#include <cfloat>
#include <filesystem>
#include <iterator>
#include <utility>

namespace lume::shell {
using namespace platform::windows;
namespace {
constexpr widget::Limits kLimits{328,304,264,250,680,540};
constexpr widget::Limits kLoadLimits{328,304,264,128,680,540};
constexpr UINT_PTR kCardTimer = 0x4d46;
using widget::bridge::Files;
using widget::bridge::Str;
using widget::bridge::Text;
using widget_paint::Wide;
using widget_paint::Writer;
using widget_paint::To;
using widget_paint::Borrow;
struct MifiState {
    widget::Preferences prefs;
    int error=0;
    bool show=true;
};
struct MifiCard {
    widget_session::Runtime runtime;
    widget::Limits limits;
    const Files* files;
    Str path;
    bool (*reset)(void*);
    void (*open)(void*,Wide);
    void (*stop)(void*);
};
struct MifiPoll { ULONGLONG lastPacket=0,nextAddressCheck=0; };
enum class Reply { Ignore, State, Paint, Button };
struct MifiButton {
    WidgetRect area;
    bool pressed=false,hover=false;
};
enum class MifiInput { Ignore, Paint, Capture, Release, Open };
enum class MifiColumn { Sender, Time, Body };
struct MifiField {
    Wide placeholder;
    WidgetRect area;
    float size;
    unsigned color;
    float alpha;
    WidgetTextWeight weight;
    WidgetTextAlign align;
    bool fit,wrap;
};
struct MifiDisplay {
    void* context;
    float (*field)(void*,std::size_t,MifiColumn,const MifiField*,bool);
    Wide address,status,metrics[3];
    std::size_t count;
    float iconHeight;
    bool demo,fresh[3];
};
extern "C" {
std::size_t lens_mifi_prefix(void*,std::size_t,float,float(*)(void*,std::size_t,bool,bool*));
void lens_mifi_draw(const widget_paint::Panel*,const MifiDisplay*,MifiButton*,bool,float,float);
bool lens_mifi_hit(const MifiButton*,bool,float,float);
MifiInput lens_mifi_pointer(MifiButton*,unsigned,bool);
void lens_mifi_address(const Files*,Str,Writer);
bool lens_mifi_poll(MifiPoll*,ULONGLONG,bool,bool,bool*);
void lens_mifi_load(MifiState*,const Files*,Str,widget::Limits);
bool lens_mifi_restore(MifiState*,const MifiCard*);
void lens_mifi_state(const MifiState*,bool,Writer);
Reply lens_mifi_native(MifiState*,const MifiCard*,WidgetAction,const widget::Preferences*);
Reply lens_mifi_message(MifiState*,const MifiCard*,Wide);
}
std::wstring ReadAddress(const Files& files) {
    wchar_t folder[MAX_PATH]{};
    const auto n=GetEnvironmentVariableW(L"LOCALAPPDATA",folder,MAX_PATH);
    std::string path;
    if (n && n<MAX_PATH) path=(std::filesystem::path(folder)/L"Lume-MiFi"/L"settings.json").u8string();
    std::wstring address;
    lens_mifi_address(&files,Text(path),To(&address));
    return address;
}

// WidgetCanvas already scales DIPs for the monitor. Ask Windows for the icon
// label height at 96 DPI so neither the monitor nor the card scales it twice.
float IconHeight() {
    LOGFONTW icon{};
    if (!SystemParametersInfoForDpi(SPI_GETICONTITLELOGFONT,sizeof(icon),&icon,0,96)) return 0;
    return static_cast<float>(icon.lfHeight);
}

// Draw directly from the existing local feed. Only dimensions, split flags,
// row counts and freshness flags are exposed to the layout code.
struct Rows { WidgetCanvas& canvas; const MifiSnapshot& data; };
struct TextRun {
    WidgetCanvas& canvas;
    const std::wstring& value;
    const MifiField& field;
    std::wstring clipped;
    static float Measure(void* context,std::size_t count,bool ellipsis,bool* split) noexcept {
        auto& run=*static_cast<TextRun*>(context);
        try {
            if (!ellipsis) return run.canvas.MeasureText(run.value,run.field.size,run.field.weight);
            *split=count>0 && IS_HIGH_SURROGATE(run.value[count-1]);
            run.clipped.assign(run.value,0,count-static_cast<std::size_t>(*split)).push_back(L'…');
            return run.canvas.MeasureText(run.clipped,run.field.size,run.field.weight);
        } catch (...) { return FLT_MAX; }
    }
    const std::wstring& Text() {
        if (!field.fit) return value;
        const auto end=lens_mifi_prefix(this,value.size(),field.area.width,Measure);
        if (end==value.size()) return value;
        clipped.assign(value,0,end).push_back(L'…');
        return clipped;
    }
};
float MessageField(void* context,std::size_t index,MifiColumn column,const MifiField* f,bool paint) noexcept {
    auto& rows=*static_cast<Rows*>(context);
    if (index>=rows.data.messages.size()) return 0;
    const auto& msg=rows.data.messages[index];
    const auto& value=column==MifiColumn::Sender?msg.sender:column==MifiColumn::Time?msg.time:msg.text;
    auto& c=rows.canvas;
    try {
        const auto missing=value.empty()?f->placeholder.Copy():std::wstring{};
        const auto& shown=value.empty()?missing:value;
        if (!paint) return c.MeasureText(shown,f->size,f->weight);
        if (f->wrap)
            c.WrappedText(shown,f->area,f->size,f->color,f->alpha,f->weight,f->align,f->fit);
        else {
            TextRun run{c,shown,*f,{}};
            c.Text(run.Text(),f->area,f->size,f->color,f->alpha,f->weight,f->align);
        }
    } catch (...) {}
    return 0;
}
}

struct MifiSession::Impl {
    Impl(HINSTANCE instance,std::string file,Notify callback,Open launcher)
        : path(std::move(file)),notify(std::move(callback)),open(std::move(launcher)),
          store(files,kLoadLimits),state{store.Load(path).value},
          window(instance,L"Lens · WiFi 小窗",kLimits,Ports()) {
        lens_mifi_load(&state,&filePort,Text(path),kLimits);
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
        p.interactiveAt = [this](float x,float y) { return At(x,y); };
        p.event = [this](HWND hwnd,UINT msg,WPARAM w,LPARAM l) { return Event(hwnd,msg,w,l); };
        return p;
    }

    void Draw(WidgetCanvas& c,float w,float h) {
        static const float iconHeight=IconHeight();
        const auto surface=widget_paint::Surface(c);
        Rows rows{c,data};
        MifiDisplay display{&rows,MessageField,Borrow(address),Borrow(data.status),
            {Borrow(data.network),Borrow(data.band),Borrow(data.temp)},data.messages.size(),
            iconHeight,data.demo,{}};
        for (std::size_t i=0;i<data.messages.size() && i<std::size(display.fresh);++i)
            display.fresh[i]=data.messages[i].fresh;
        lens_mifi_draw(&surface,&display,&button,state.show,w,h);
    }

    bool At(float x,float y) const { return lens_mifi_hit(&button,state.show,x,y); }
    void Refresh() {
        bool repaint=feed.Poll(data);
        bool offline=false;
        const bool readAddress=lens_mifi_poll(&poll,GetTickCount64(),repaint,data.status==L"loading",&offline);
        if (offline) { data={};data.status=L"offline";repaint=true; }
        if (readAddress) {
            const auto next=ReadAddress(filePort);
            if (next!=address) { address=next;repaint=true; }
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
                if (At(static_cast<float>(cursor.x)*factor,static_cast<float>(cursor.y)*factor)) {
                    SetCursor(LoadCursorW(nullptr,IDC_HAND)); return TRUE;
                }
            }
        }
        if (msg!=WM_LBUTTONDOWN && msg!=WM_LBUTTONUP && msg!=WM_LBUTTONDBLCLK &&
            msg!=WM_MOUSEMOVE && msg!=WM_MOUSELEAVE && msg!=WM_CAPTURECHANGED) return {};
        bool over=false;
        if (msg!=WM_CAPTURECHANGED && msg!=WM_MOUSELEAVE) {
            const auto factor=96.f/static_cast<float>(std::max(48u,GetDpiForWindow(hwnd)));
            over=At(static_cast<float>(GET_X_LPARAM(l))*factor,static_cast<float>(GET_Y_LPARAM(l))*factor);
        }
        const auto input=lens_mifi_pointer(&button,msg,over);
        if (input==MifiInput::Ignore) return {};
        if (input==MifiInput::Capture) SetCapture(hwnd);
        if ((input==MifiInput::Release || input==MifiInput::Open) && GetCapture()==hwnd) ReleaseCapture();
        window.Paint();
        if (input==MifiInput::Open && open) open(L"open");
        if (input==MifiInput::Paint) return {};
        return 0;
    }
    void StopRuntime() {
        if (const auto hwnd=window.Handle()) KillTimer(hwnd,kCardTimer);
        button={};
        feed.Stop(); data={};
        window.Stop();
    }
    bool Runtime(const widget::Preferences& value) {
        if (!value.enabled) { StopRuntime();return window.Configure(value); }
        const bool starting = !window.Handle();
        if (starting) address=ReadAddress(filePort);
        if (!window.Configure(value) || !window.Start()) return false;
        if (starting) {
            poll.lastPacket=GetTickCount64();
            if(feed.Start()) { if(open)open(L"widget"); }
            else data.status=L"offline";
        }
        SetTimer(window.Handle(),kCardTimer,1000,nullptr);
        return true;
    }
    MifiCard Card() {
        const widget_session::Runtime runtime{this,
            [](void* ctx,const widget::Preferences* p,bool) noexcept {
                try { return static_cast<Impl*>(ctx)->Runtime(*p); } catch (...) { return false; }
            },
            [](void* ctx,const widget::Preferences* p) noexcept {
                auto& self=*static_cast<Impl*>(ctx);
                try { return self.store.Save(self.path,*p); } catch (...) { return false; }
            },
            [](void* ctx,widget::Preferences* p) noexcept { *p=static_cast<Impl*>(ctx)->window.PreferredBounds(); },
            [](void* ctx) noexcept { return static_cast<Impl*>(ctx)->window.PlacementFailed(); }};
        return {runtime,kLimits,&filePort,Text(path),
            [](void* ctx) noexcept {
                auto& reset=static_cast<Impl*>(ctx)->resetGlass;
                try { return !reset || reset(); } catch (...) { return false; }
            },
            [](void* ctx,Wide action) noexcept {
                auto& launch=static_cast<Impl*>(ctx)->open;
                try { if (launch) launch(action.Copy()); } catch (...) {}
            },
            [](void* ctx) noexcept { static_cast<Impl*>(ctx)->StopRuntime(); }};
    }
    bool Restore() {
        if (stopped || applying) return false;
        applying=true;
        const auto port=Card();
        auto next=state;
        const bool ok=lens_mifi_restore(&next,&port);
        state=next;
        applying=false;
        return ok;
    }
    template<class Command> bool Dispatch(Command command) {
        if (applying || stopped) return false;
        // A synchronous window event may paint the confirmed state during a
        // native callback. Rust only borrows the local transaction copy.
        applying=true;
        const auto port=Card();
        auto next=state;
        const auto reply=command(&next,&port);
        state=next;
        applying=false;
        if (reply==Reply::Button) button={};
        if ((reply==Reply::Paint || reply==Reply::Button) && window.Handle()) window.Paint();
        return reply!=Reply::Ignore;
    }
    void Native(WidgetAction action,const widget::Preferences& bounds) {
        if (Dispatch([&](auto* next,const auto* port) {
            return lens_mifi_native(next,port,action,&bounds);
        }) && notify) notify(State());
    }
    void Shutdown() { if (!stopped) { stopped=true;StopRuntime(); } }
    std::wstring State() const {
        std::wstring text;
        lens_mifi_state(&state,window.Handle()!=nullptr,To(&text));
        return text;
    }
    std::optional<std::wstring> HandleMessage(std::wstring_view message) {
        if (!Dispatch([&](auto* next,const auto* port) {
            return lens_mifi_message(next,port,Borrow(message));
        })) return {};
        return State();
    }
    std::string path;
    Notify notify;
    Open open;
    std::function<bool()> resetGlass;
    LocalSettingsFileStore files;
    const Files filePort=widget::bridge::Port(files);
    widget::PreferencesStore store;
    MifiState state;
    std::wstring address;
    bool stopped=false,applying=false;
    MifiButton button{};
    MifiFeed feed;
    MifiSnapshot data{};
    MifiPoll poll;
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

