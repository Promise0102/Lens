#include "apps/shell/netease_local_playback.h"
#include "apps/shell/island_playback.h"
#include "platform/windows/brim_bridge.h"
#include "platform/windows/dynamic_island/playback_wake.h"
#include "platform/windows/text_util.h"

#include <windows.h>
#include <ole2.h>
#include <uiautomation.h>
#include <mmdeviceapi.h>
#include <audiopolicy.h>
#include <endpointvolume.h>
#include <vector>
#include <wrl/client.h>
#include <algorithm>
#include <chrono>
#include <condition_variable>
#include <cmath>
#include <functional>
#include <mutex>
#include <string_view>
#include <utility>

namespace lume::shell {
namespace local_playback {
using Microsoft::WRL::ComPtr;
using View = std::wstring_view;
using Media = dynamic_island::Media;
using OptionalMedia = std::optional<Media>;
constexpr ULONGLONG ActiveDelay = 360, QuietDelay = 900, AbsentDelay = 2600, Expiry = 2100;
constexpr ULONGLONG RecheckDelay = 240, TitleGrace = 1450;

View Trim(View s) {
    constexpr View space=L" \t\u00a0\u3000";
    const auto at=s.find_first_not_of(space);
    if(at==s.npos)return {};
    return s.substr(at,s.find_last_not_of(space)-at+1);
}
bool Equal(View a,View b) {
    return a.size()==b.size()&&!a.empty()&&a.size()<1024&&
        CompareStringOrdinal(a.data(),static_cast<int>(a.size()),b.data(),static_cast<int>(b.size()),TRUE)==CSTR_EQUAL;
}
using dynamic_island::ffi::Text;
inline Text Wide(View value) {return dynamic_island::ffi::View(value);}
struct Track {std::wstring title,artist;};
struct Notes {Text title,artist;};
Notes Borrow(const Track& t){return {Wide(t.title),Wide(t.artist)};}
struct Timeline {
    int elapsed=-1,total=0;
    double fraction=0;
    double Seconds()const{return elapsed+fraction;}
    bool Valid() const;
};
struct Range {
    double value=-1,minimum=0,maximum=-1;
    bool Valid() const;
    Timeline Resolve(int total,int current,bool seconds,bool milliseconds) const;
};
struct Favorite {int value;bool recognized;};
extern "C" {
Notes lens_player_title(Text) noexcept;
int lens_player_clock(Text) noexcept;
int lens_player_duration(Text) noexcept;
Timeline lens_player_pair(Text) noexcept;
bool lens_player_timed(Timeline) noexcept;
bool lens_player_range(Range) noexcept;
Timeline lens_player_resolve(Range,int,int,bool,bool) noexcept;
Favorite lens_player_favorite(Text,int,Text) noexcept;
}
static_assert(sizeof(Notes)==32&&sizeof(Timeline)==16&&sizeof(Range)==24&&sizeof(Favorite)==8);
Track ParseTitle(View value){
    const auto result=lens_player_title(Wide(value));
    if(!result.title.size)return {};
    return {{result.title.ptr,result.title.size},{result.artist.ptr,result.artist.size}};
}
int Clock(View s){return lens_player_clock(Wide(s));}
Timeline ParsePair(View s){return lens_player_pair(Wide(s));}
bool Timeline::Valid()const{return lens_player_timed(*this);}
bool Range::Valid()const{return lens_player_range(*this);}
Timeline Range::Resolve(int total,int current,bool seconds,bool milliseconds)const{
    return lens_player_resolve(*this,total,current,seconds,milliseconds);
}
View AriaValue(View data,View key) {
    while(!data.empty()){
        const auto end=data.find(L';');
        const auto entry=Trim(data.substr(0,end));
        const auto equal=entry.find(L'=');
        if(equal!=entry.npos&&Equal(Trim(entry.substr(0,equal)),key))return Trim(entry.substr(equal+1));
        if(end==data.npos)break;
        data.remove_prefix(end+1);
    }
    return {};
}
int ControlRank(CONTROLTYPEID type){
    return type==UIA_ImageControlTypeId?1:(type==UIA_MenuItemControlTypeId||type==UIA_ButtonControlTypeId)?2:0;
}
struct Anchor {
    RECT player{};
    RECT previous{},next{};
    int dpi=96;
    int previousRank=0,nextRank=0;
    bool ambiguous=false;
    bool Set(bool back,RECT bounds,CONTROLTYPEID type){
        auto& target=back?previous:next;
        auto& rank=back?previousRank:nextRank;
        const auto priority=ControlRank(type);
        if(!priority)return false;
        if(rank){
            RECT overlap{};
            if(!IntersectRect(&overlap,&target,&bounds)){
                ambiguous=true;
                return false;
            }
            if(rank>=priority)return false;
        }
        target=bounds;rank=priority;return true;
    }
    long MidY() const {return (previous.top+previous.bottom+next.top+next.bottom)/4;}
    long Px(int v) const {return MulDiv(v,dpi,96);}
    bool Valid() const {
        const long width=player.right-player.left,height=player.bottom-player.top;
        if(ambiguous||width<Px(380)||height<Px(190))return false;
        const long left=(previous.left+previous.right)/2,right=(next.left+next.right)/2;
        const long center=(left+right)/2;
        return previous.bottom>previous.top&&next.bottom>next.top&&previous.right>previous.left&&next.right>next.left&&
            previous.left>=player.left&&next.right<=player.right&&previous.right<next.left&&
            (right-left)>=Px(34)&&(right-left)<=Px(275)&&
            std::abs(center-(player.left+player.right)/2)<=width/5&&
            std::abs((previous.top+previous.bottom)-(next.top+next.bottom))<=Px(20)&&
            MidY()>=player.bottom-std::min(Px(100),height/4)&&MidY()<player.bottom;
    }
    bool Contains(RECT b) const {
        // Geometry is checked *before* reading any accessible name, so
        // recommendation cards, playlists and settings never supply metadata.
        if(!Valid()||b.bottom<=b.top||b.right<=b.left||b.left<player.left-Px(3)||b.right>player.right+Px(3))return false;
        return b.top>=MidY()-Px(49)&&b.bottom<=std::min(player.bottom+Px(3),MidY()+Px(49));
    }
};
enum class Activity { Unknown, Silent, Active };
enum class Capture { Stable, TitleOnly, Missing };
struct Sample {
    DWORD pid=0;
    Track track;
    Timeline time;
    bool canPause=false,canPlay=false;
    Activity audio=Activity::Unknown;
    HWND window=nullptr;
    bool canControl=false;
    int liked=-1;
    Capture capture=Capture::Stable;
};
struct PlayerBar {
    Anchor bar;
    Timeline pair;
    struct Label {RECT box{};int seconds=-1;};
    Label clocks[2]{};
    int clockCount=0,verbRank=0;
    bool ambiguous=false,canPause=false,canPlay=false;
    Range range;
    bool rangeConflict=false,seconds=false,milliseconds=false;
    int rangeClock=-1,totalClock=0;
    bool WideSlider(RECT bounds) const {
        return bar.Contains(bounds)&&bounds.right-bounds.left>=(bar.player.right-bar.player.left)/3;
    }
    void ObserveRange(RECT bounds,Range sample,View label,View valueText,View aria) {
        if(!WideSlider(bounds))return;
        if(Equal(label,L"Volume")||Equal(label,L"音量"))return;
        const View ariaTime=AriaValue(aria,L"valuetext");
        for(const auto text:{label,valueText,ariaTime}){
            AddPair(ParsePair(text));
            const auto clock=Clock(text);
            if(clock>=0){
                if(rangeClock>=0&&rangeClock!=clock)rangeConflict=true;
                else rangeClock=clock;
            }
        }
        if(!sample.Valid())return;
        if(range.Valid()&&(sample.maximum!=range.maximum||sample.value!=range.value))rangeConflict=true;
        range=sample;
        seconds=seconds||Equal(label,L"播放进度（秒）")||Equal(label,L"Playback position (seconds)");
        milliseconds=milliseconds||Equal(label,L"播放进度（毫秒）")||Equal(label,L"Playback position (milliseconds)");
    }
    Track named;
    bool conflictingTitle=false;
    void AddPair(Timeline t) {
        if(!t.Valid())return;
        if(pair.Valid()&&(pair.elapsed!=t.elapsed||pair.total!=t.total))ambiguous=true;
        else pair=t;
    }
    void Observe(RECT bounds,CONTROLTYPEID type,View name,View hint={}) {
        if(!bar.Contains(bounds))return;
        const auto center=(bounds.left+bounds.right)/2;
        name=Trim(name);
        if(type==UIA_ButtonControlTypeId||type==UIA_MenuItemControlTypeId||type==UIA_ImageControlTypeId){
            if(center<=bar.previous.right||center>=bar.next.left||
               std::abs((bounds.top+bounds.bottom)/2-bar.MidY())>bar.Px(18))return;
            const bool pause=Equal(name,L"pause")||Equal(name,L"暂停")||Equal(name,L"暂停播放")||
                Equal(name,L"pause music")||Equal(name,L"play_pause_pause")||Equal(name,L"pausefill");
            const bool play=Equal(name,L"play")||Equal(name,L"播放")||Equal(name,L"继续播放")||
                Equal(name,L"play music")||Equal(name,L"playfill");
            const auto rank=ControlRank(type);
            if(!pause&&!play)return;
            if(rank<verbRank)return;
            if(rank>verbRank){canPlay=canPause=false;verbRank=rank;}
            canPause|=pause;canPlay|=play;
            return;
        }
        if(type==UIA_SliderControlTypeId||type==UIA_ProgressBarControlTypeId){
            if(bounds.right-bounds.left<(bar.player.right-bar.player.left)/3)return;
            AddPair(ParsePair(name));
            AddPair(ParsePair(hint));
            return;
        }
        if(type!=UIA_TextControlTypeId)return;
        const auto tc=Clock(name);
        if(tc>=0){
            for(int i=0;i<std::min(clockCount,2);++i){
                RECT overlap{};
                if(clocks[i].seconds==tc&&IntersectRect(&overlap,&clocks[i].box,&bounds))return;
            }
            if(clockCount<2)clocks[clockCount]={bounds,tc};
            ++clockCount;
            return;
        }
        if(const auto duration=lens_player_duration(Wide(name));duration>=0){
            if(duration>0){
                if(totalClock&&totalClock!=duration)rangeConflict=true;
                totalClock=duration;
            }
            return;
        }
        auto t=ParsePair(name);
        if(t.Valid()){AddPair(t);return;}
        if(bounds.right<bar.previous.left&&std::abs((bounds.top+bounds.bottom)/2-bar.MidY())<=bar.Px(32)){
            auto title=ParseTitle(name);
            if(title.title.empty())return;
            if(!named.title.empty()&&(named.title!=title.title||named.artist!=title.artist))conflictingTitle=true;
            else named=std::move(title);
        }
    }
    Timeline Position() const {
        if(!bar.Valid()||ambiguous)return {};
        Timeline proven=pair;
        if(!proven.Valid()&&clockCount==2){
            auto a=clocks[0],b=clocks[1];
            if(b.box.left<a.box.left)std::swap(a,b);
            if(a.box.right>b.box.left||std::abs((a.box.top+a.box.bottom)-(b.box.top+b.box.bottom))>bar.Px(15))return {};
            proven={a.seconds,b.seconds};
        }
        if(!proven.Valid()&&rangeClock>=0&&totalClock>0)proven={rangeClock,totalClock};
        if(!rangeConflict&&range.Valid()){
            const auto position=range.Resolve(proven.Valid()?proven.total:totalClock,
                proven.Valid()?proven.elapsed:rangeClock,seconds,milliseconds);
            if(position.Valid())return position;
        }
        return proven.Valid()?proven:Timeline{};
    }
};

// Rust owns the sampled timeline and lease. Only window handles, strings and
// COM objects stay with their native owner.
struct ClockState{
    ULONGLONG changed=0,seen=0,lastClock=0,lastAudio=0;
    double frozen=0;
    bool missing=false,advanced=false;
};
struct Reading{
    double position,duration;
    bool available,playing,known,missing;
    void Apply(Media& media)const{
        media.position=position;media.duration=duration;
        media.positionKnown=known;media.playing=playing;
        if(missing){media.canControl=false;media.liked=-1;}
    }
};
struct Observation{
    Notes track;
    std::uint64_t session;
    Timeline time;
    Activity audio;Capture capture;
    bool canPause,canPlay,hasWindow,sameWindow;
};
struct Captured{Capture capture;bool fromBar,discardWindow;};
struct Record{double position,duration;bool available,control,known;};
struct Combination{double position;bool playing,replace,combine,control,copyArtist,copyTime;};
struct ActionSample{
    Notes requested,measured;
    ULONGLONG elapsed;
    dynamic_island::Action action;
    int liked,actual;
    bool identity,stable,control,playing,canPause,canPlay;
};
static_assert(sizeof(ClockState)==48&&sizeof(Reading)==24&&sizeof(Observation)==72&&sizeof(Captured)==8);
static_assert(sizeof(Record)==24&&sizeof(Combination)==16&&sizeof(ActionSample)==96);
static_assert(static_cast<int>(Activity::Active)==2&&static_cast<int>(Capture::Missing)==2);
static_assert(static_cast<int>(dynamic_island::Action::ToggleFavorite)==3);
extern "C" {
Captured lens_player_identity(Notes,Notes,bool,const Notes*,bool) noexcept;
Reading lens_player_read(const ClockState&,const island_playback::Track&,ULONGLONG) noexcept;
Reading lens_player_update(ClockState&,const island_playback::Track&,const Observation&,ULONGLONG) noexcept;
Record lens_player_record(const island_playback::Track&,bool) noexcept;
Combination lens_player_combine(const island_playback::Track&,const island_playback::Track&,bool,ULONGLONG) noexcept;
bool lens_player_supports(const island_playback::Track&,bool,int,dynamic_island::Action,std::uint64_t,island_settings::Bytes) noexcept;
bool lens_player_current(const ActionSample&) noexcept;
}
void ResolveTrack(Sample& s,const Track& after,bool primary,const PlayerBar* bar){
    const auto named=bar?Borrow(bar->named):Notes{};
    const auto plan=lens_player_identity(Borrow(s.track),Borrow(after),primary,bar?&named:nullptr,bar&&bar->conflictingTitle);
    s.capture=plan.capture;
    if(plan.fromBar)s.track=bar->named;
    if(plan.capture==Capture::TitleOnly)s.track=after;
    if(plan.discardWindow)s.window=nullptr;
}
void Identify(Media& media){
    media.app="LumaDesk:caption";
    media.id="caption:"+std::to_string(std::hash<std::wstring>{}(media.title+L"\n"+media.artist));
    media.available=true;
}
struct Tracker {
    OptionalMedia previous;
    ClockState clock;
    HWND window=nullptr;
    OptionalMedia Update(const Sample& s,ULONGLONG now) {
        const auto plan=lens_player_update(clock,island_playback::Read(previous),{Borrow(s.track),s.pid,s.time,
            s.audio,s.capture,s.canPause,s.canPlay,s.window!=nullptr,window==s.window},now);
        if(!plan.available){*this={};return {};}
        if(plan.missing){
            auto result=*previous;
            plan.Apply(result);
            return result;
        }
        Media media;
        media.session=s.pid;
        media.title=s.track.title;media.artist=s.track.artist;
        Identify(media);
        media.canControl=s.canControl;
        media.liked=s.liked;
        plan.Apply(media);
        window=s.window;
        previous=std::move(media);
        return previous;
    }
    OptionalMedia Get(ULONGLONG now) const {
        const auto plan=lens_player_read(clock,island_playback::Read(previous),now);
        if(!plan.available)return {};
        auto result=*previous;
        plan.Apply(result);
        return result;
    }
};

bool PlayerShape(View cls,bool iconic,long width,long height){
    if(Equal(cls,L"OrpheusBrowserHost"))return iconic||(width>=380&&height>=190);
    return !iconic&&width>=380&&height>=190;
}
struct Window {
    HWND hwnd=nullptr;
    DWORD pid=0;
    RECT rect{};
    bool primary=false;
    bool Valid() const {
        DWORD current=0;
        return hwnd&&IsWindow(hwnd)&&GetWindowThreadProcessId(hwnd,&current)&&current==pid;
    }
    Track Title() const {
        wchar_t buffer[580]{};
        const int count=GetWindowTextW(hwnd,buffer,ARRAYSIZE(buffer));
        return count>0&&count<static_cast<int>(ARRAYSIZE(buffer))-1?ParseTitle({buffer,static_cast<size_t>(count)}):Track{};
    }
};
std::wstring PlayerImage(DWORD pid) {
    DWORD ourSession=0,theirSession=0;
    if(!pid||!ProcessIdToSessionId(GetCurrentProcessId(),&ourSession)||
       !ProcessIdToSessionId(pid,&theirSession)||ourSession!=theirSession)return {};
    auto process=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,FALSE,pid);
    if(!process)return {};
    wchar_t filename[1024]{};
    DWORD length=ARRAYSIZE(filename);
    const bool valid=QueryFullProcessImageNameW(process,0,filename,&length)&&length<ARRAYSIZE(filename);
    CloseHandle(process);
    if(!valid)return {};
    const auto slash=wcsrchr(filename,L'\\');
    if(!slash||!Equal(slash+1,L"cloudmusic.exe"))return {};
    return std::wstring(filename,length);
}
bool SamePlayer(View image,View candidate){
    const auto slash=image.find_last_of(L"\\/");
    return slash!=image.npos&&Equal(image.substr(slash+1),L"cloudmusic.exe")&&Equal(image,candidate);
}
BOOL CALLBACK Consider(HWND h,LPARAM param) noexcept {
    try{
        auto& chosen=*reinterpret_cast<Window*>(param);
        RECT rect{};DWORD pid=0;
        if(!IsWindowVisible(h)||GetWindow(h,GW_OWNER)||(GetWindowLongPtrW(h,GWL_EXSTYLE)&WS_EX_TOOLWINDOW)||
           !GetWindowRect(h,&rect))return TRUE;
        wchar_t cls[128]{};
        if(!GetClassNameW(h,cls,ARRAYSIZE(cls))||
           !PlayerShape(cls,IsIconic(h)!=FALSE,rect.right-rect.left,rect.bottom-rect.top)||
           !GetWindowThreadProcessId(h,&pid)||PlayerImage(pid).empty())return TRUE;
        const bool primary=Equal(cls,L"OrpheusBrowserHost");
        const auto area=[](RECT r){return static_cast<long long>(r.right-r.left)*(r.bottom-r.top);};
        if(!chosen.hwnd||(!chosen.primary&&primary)||(chosen.primary==primary&&area(rect)>area(chosen.rect)))
            chosen={h,pid,rect,primary};
    }catch(...){}
    return TRUE;
}
// Core Audio metadata only. No capture client, samples or volume changes.
// A renderer can run in a sibling process. Require the same executable
// path, Windows session and a single-process render session.
struct RenderActivity {
    struct Session{
        ComPtr<IAudioSessionControl2> control;
        ComPtr<IAudioMeterInformation> meter;
    };
    ComPtr<IMMDeviceEnumerator> devices;
    std::vector<Session> sessions;
    DWORD selected=0;
    ULONGLONG refresh=0;
    void Discover(DWORD pid) {
        sessions.clear();selected=pid;
        const auto image=PlayerImage(pid);
        if(image.empty())return;
        if(!devices&&FAILED(CoCreateInstance(__uuidof(MMDeviceEnumerator),nullptr,CLSCTX_INPROC_SERVER,
                               IID_PPV_ARGS(devices.GetAddressOf()))))return;
        ComPtr<IMMDeviceCollection> outputs;
        UINT count=0;
        if(!devices||FAILED(devices->EnumAudioEndpoints(eRender,DEVICE_STATE_ACTIVE,&outputs))||!outputs||
           FAILED(outputs->GetCount(&count)))return;
        for(UINT i=0;i<count&&i<32;++i){
            ComPtr<IMMDevice> endpoint;
            ComPtr<IAudioSessionManager2> manager;
            ComPtr<IAudioSessionEnumerator> items;
            int total=0;
            if(FAILED(outputs->Item(i,&endpoint))||!endpoint||
               FAILED(endpoint->Activate(__uuidof(IAudioSessionManager2),CLSCTX_INPROC_SERVER,nullptr,
                    reinterpret_cast<void**>(manager.GetAddressOf())))||!manager||
               FAILED(manager->GetSessionEnumerator(&items))||!items||FAILED(items->GetCount(&total)))continue;
            for(int j=0;j<total&&j<256&&sessions.size()<24;++j){
                ComPtr<IAudioSessionControl> item;Session session;DWORD owner=0;
                if(FAILED(items->GetSession(j,&item))||!item||FAILED(item.As(&session.control))||!session.control||
                   session.control->GetProcessId(&owner)!=S_OK||!owner||
                   session.control->IsSystemSoundsSession()!=S_FALSE)continue;
                if(owner!=pid&&!SamePlayer(image,PlayerImage(owner)))continue;
                item.As(&session.meter);
                sessions.push_back(std::move(session));
            }
        }
    }
    Activity Read(DWORD pid){
        const auto now=GetTickCount64();
        if(pid!=selected||now>=refresh){
            Discover(pid);
            refresh=now+(sessions.empty()?2000:6500);
        }
        bool observed=false;
        for(const auto& session:sessions){
            AudioSessionState state{};
            if(FAILED(session.control->GetState(&state))||state==AudioSessionStateExpired){refresh=0;continue;}
            observed=true;
            if(state!=AudioSessionStateActive)continue;
            float level=0;
            if(!session.meter||FAILED(session.meter->GetPeakValue(&level)))return Activity::Active;
            if(std::isfinite(level)&&level>.00005f&&level<=1.f)return Activity::Active;
        }
        return observed?Activity::Silent:Activity::Unknown;
    }
};
struct BString {
    BSTR raw=nullptr;
    ~BString(){SysFreeString(raw);}
    View Value() const {return raw?View(raw,SysStringLen(raw)):View{};}
};
using Action=dynamic_island::Action;
struct Intent {
    Action action=Action::Toggle;
    std::uint64_t session=0;
    std::string id;
    Track track;
    HWND hwnd=nullptr;
    ULONGLONG started=0;
    bool playing=false;
    int liked=-1;
};
bool Supports(const Media& media,Action action,std::uint64_t session,std::string_view id){
    return lens_player_supports(island_playback::Read(media),media.canControl,media.liked,
        action,session,island_settings::Borrow(id));
}
bool Current(const Intent& request,const Sample& previous,ULONGLONG now){
    return lens_player_current({Borrow(request.track),Borrow(previous.track),now-request.started,
        request.action,request.liked,previous.liked,
        request.hwnd&&request.hwnd==previous.window&&request.session==previous.pid,
        previous.capture==Capture::Stable,previous.canControl,request.playing,previous.canPause,previous.canPlay});
}
int FavoriteFlag(View name,int toggle,View pressed){
    return lens_player_favorite(Wide(name),toggle,Wide(pressed)).value;
}
bool FavoriteName(View name){return lens_player_favorite(Wide(name),-1,{}).recognized;}
struct CommandButton {
    ComPtr<IUIAutomationElement> element;
    ComPtr<IUIAutomationInvokePattern> invoke;
    ComPtr<IUIAutomationTogglePattern> toggle;
    std::wstring label;
    RECT bounds{};
    int liked=-1;
    bool ambiguous=false;
    bool Valid()const{return !ambiguous&&element&&(invoke||toggle);}
    int FavoriteState()const{
        int state=-1;
        ToggleState value{};
        if(toggle){
            if(FAILED(toggle->get_CurrentToggleState(&value))||value==ToggleState_Indeterminate)return -1;
            state=value==ToggleState_On?1:0;
        }
        BString aria;
        element->get_CurrentAriaProperties(&aria.raw);
        return FavoriteFlag(label,state,AriaValue(aria.Value(),L"pressed"));
    }
    void Add(const ComPtr<IUIAutomationElement>& el,RECT rect,View name,bool favorite){
        if(name.empty()||name.size()>64||ambiguous)return;
        BOOL enabled=FALSE;
        if(FAILED(el->get_CurrentIsEnabled(&enabled))||!enabled)return;
        CommandButton next;
        if(favorite)el->GetCurrentPatternAs(UIA_TogglePatternId,IID_PPV_ARGS(&next.toggle));
        el->GetCurrentPatternAs(UIA_InvokePatternId,IID_PPV_ARGS(&next.invoke));
        if(!next.invoke&&!next.toggle)return;
        if(element){ambiguous=true;return;}
        next.element=el;next.label.assign(name);next.bounds=rect;
        if(favorite)next.liked=next.FavoriteState();
        *this=std::move(next);
    }
    bool SameButton()const{
        BOOL hidden=TRUE,enabled=FALSE,password=TRUE;
        BString now;RECT rect{};
        return Valid()&&SUCCEEDED(element->get_CurrentIsEnabled(&enabled))&&enabled&&
            SUCCEEDED(element->get_CurrentIsOffscreen(&hidden))&&!hidden&&
            SUCCEEDED(element->get_CurrentIsPassword(&password))&&!password&&
            SUCCEEDED(element->get_CurrentBoundingRectangle(&rect))&&EqualRect(&bounds,&rect)&&
            SUCCEEDED(element->get_CurrentName(&now.raw))&&Equal(label,Trim(now.Value()));
    }
};
struct Buttons {
    CommandButton previous,next,transport,heart;
    void Consider(const Anchor& anchor,RECT bounds,CONTROLTYPEID type,View raw,const ComPtr<IUIAutomationElement>& el){
        if((type!=UIA_ButtonControlTypeId&&type!=UIA_MenuItemControlTypeId&&type!=UIA_CheckBoxControlTypeId)||
           !anchor.Contains(bounds)||std::abs((bounds.top+bounds.bottom)/2-anchor.MidY())>anchor.Px(22))return;
        const auto name=Trim(raw);
        const auto x=(bounds.left+bounds.right)/2;
        if(x>=anchor.previous.left&&x<=anchor.previous.right&&
           (Equal(name,L"pre")||Equal(name,L"prev")||Equal(name,L"previous")||name==L"上一首"))
            previous.Add(el,bounds,name,false);
        else if(x>=anchor.next.left&&x<=anchor.next.right&&(Equal(name,L"next")||name==L"下一首"))
            next.Add(el,bounds,name,false);
        else if(x>anchor.previous.right&&x<anchor.next.left){
            PlayerBar candidate;candidate.bar=anchor;candidate.Observe(bounds,type,name);
            if(candidate.canPlay!=candidate.canPause)transport.Add(el,bounds,name,false);
        }else if(bounds.left>=anchor.player.left+anchor.Px(60)&&bounds.right<anchor.previous.left&&
                 bounds.right-bounds.left<=anchor.Px(95)&&FavoriteName(name))
            heart.Add(el,bounds,name,true);
    }
};
struct Accessible {
    ComPtr<IUIAutomation> api;
    ComPtr<IUIAutomationCondition> anchors,controls;
    ComPtr<IUIAutomationCacheRequest> geometry;
    Window target;
    RenderActivity activity;
    bool Ready(){
        if(api)return anchors&&controls&&geometry;
        if(FAILED(CoCreateInstance(__uuidof(CUIAutomation8),nullptr,CLSCTX_INPROC_SERVER,
            IID_PPV_ARGS(api.GetAddressOf())))||!api)return false;
        ComPtr<IUIAutomation2> timeouts;
        if(SUCCEEDED(api.As(&timeouts))&&timeouts){
            timeouts->put_ConnectionTimeout(180);
            timeouts->put_TransactionTimeout(220);
        }
        auto either=[&](ComPtr<IUIAutomationCondition>& result,PROPERTYID property,VARIANT variant){
            ComPtr<IUIAutomationCondition> item,joined;
            if(FAILED(api->CreatePropertyCondition(property,variant,&item))||!item)return false;
            if(!result)result=std::move(item);
            else {
                if(FAILED(api->CreateOrCondition(result.Get(),item.Get(),&joined))||!joined)return false;
                result=std::move(joined);
            }
            return true;
        };
        for(const auto* name:{L"pre",L"prev",L"next",L"previous",L"上一首",L"下一首",L"Previous",L"Next"}){
            BString value;value.raw=SysAllocString(name);
            VARIANT v{};v.vt=VT_BSTR;v.bstrVal=value.raw;
            if(!value.raw||!either(anchors,UIA_NamePropertyId,v))return false;
        }
        for(auto type:{UIA_TextControlTypeId,UIA_ImageControlTypeId,UIA_ButtonControlTypeId,UIA_MenuItemControlTypeId,
                       UIA_CheckBoxControlTypeId,UIA_ProgressBarControlTypeId,UIA_SliderControlTypeId}){
            VARIANT v{};v.vt=VT_I4;v.lVal=type;
            if(!either(controls,UIA_ControlTypePropertyId,v))return false;
        }
        if(FAILED(api->CreateCacheRequest(&geometry))||!geometry)return false;
        for(auto key:{UIA_ControlTypePropertyId,UIA_IsOffscreenPropertyId,UIA_IsPasswordPropertyId,UIA_BoundingRectanglePropertyId})
            if(FAILED(geometry->AddProperty(key))){geometry.Reset();return false;}
        return true;
    }
    static bool Box(IUIAutomationElement* el,RECT& rect,CONTROLTYPEID& type){
        BOOL hidden=TRUE,password=TRUE;
        return SUCCEEDED(el->get_CachedIsPassword(&password))&&!password&&
            SUCCEEDED(el->get_CachedIsOffscreen(&hidden))&&!hidden&&
            SUCCEEDED(el->get_CachedControlType(&type))&&SUCCEEDED(el->get_CachedBoundingRectangle(&rect))&&
            rect.right>rect.left&&rect.bottom>rect.top;
    }
    bool ReadBar(PlayerBar& result,Buttons& buttons) {
        if(!Ready())return false;
        ComPtr<IUIAutomationElement> root;
        if(FAILED(api->ElementFromHandle(target.hwnd,&root))||!root)return false;
        ComPtr<IUIAutomationElementArray> found;
        int n=0;
        if(FAILED(root->FindAllBuildCache(TreeScope_Descendants,anchors.Get(),geometry.Get(),&found))||!found||
           FAILED(found->get_Length(&n))||n<2||n>32)return false;
        Anchor positions{target.rect,{},{},static_cast<int>(std::max(96u,GetDpiForWindow(target.hwnd)))};
        ComPtr<IUIAutomationElement> previous;
        for(int i=0;i<n;++i){
            ComPtr<IUIAutomationElement> el;
            RECT bounds{};CONTROLTYPEID type=0;
            if(FAILED(found->GetElement(i,&el))||!el||!Box(el.Get(),bounds,type)||
               (type!=UIA_ButtonControlTypeId&&type!=UIA_ImageControlTypeId&&type!=UIA_MenuItemControlTypeId)||
               bounds.bottom<target.rect.bottom-positions.Px(110)||bounds.top>target.rect.bottom)continue;
            BString text;
            if(FAILED(el->get_CurrentName(&text.raw)))continue;
            const auto name=text.Value();
            if(Equal(name,L"pre")||Equal(name,L"prev")||Equal(name,L"previous")||name==L"上一首"){
                if(positions.Set(true,bounds,type))previous=el;
            }else if(Equal(name,L"next")||name==L"下一首")positions.Set(false,bounds,type);
        }
        if(!previous||!positions.Valid())return false;
        result.bar=positions;
        // Prefer the nearest full-width playback panel. Some Chromium
        // versions expose a flattened tree. There, collect geometry only
        // and request names solely for the verified bottom control strip.
        ComPtr<IUIAutomationTreeWalker> walker;
        auto scope=root;
        if(SUCCEEDED(api->get_RawViewWalker(&walker))&&walker){
            auto item=previous;
            for(int i=0;i<8;++i){
                ComPtr<IUIAutomationElement> parent;
                if(FAILED(walker->GetParentElement(item.Get(),&parent))||!parent)break;
                RECT box{};
                if(SUCCEEDED(parent->get_CurrentBoundingRectangle(&box))&&
                    box.right-box.left>(target.rect.right-target.rect.left)*8/10&&
                    box.top<=positions.previous.top&&box.bottom>=positions.next.bottom){
                    if(box.bottom-box.top<=positions.Px(135))scope=parent;
                    break;
                }
                item=std::move(parent);
            }
        }
        ComPtr<IUIAutomationElementArray> elements;
        if(FAILED(scope->FindAllBuildCache(TreeScope_Descendants,controls.Get(),geometry.Get(),&elements))||!elements||
           FAILED(elements->get_Length(&n))||n<=0||n>1250)return false;
        unsigned eligible=0;
        for(int i=0;i<n;++i){
            ComPtr<IUIAutomationElement> el;
            RECT bounds{};CONTROLTYPEID type=0;
            if(FAILED(elements->GetElement(i,&el))||!el||!Box(el.Get(),bounds,type)||!positions.Contains(bounds))continue;
            if(type!=UIA_TextControlTypeId&&type!=UIA_SliderControlTypeId&&type!=UIA_ProgressBarControlTypeId&&
               (bounds.left<positions.player.left+positions.Px(60)||bounds.right>positions.next.right))continue;
            if(++eligible>60)return false;
            BString name,help;
            if(FAILED(el->get_CurrentName(&name.raw)))continue;
            if((type==UIA_SliderControlTypeId||type==UIA_ProgressBarControlTypeId)&&result.WideSlider(bounds)){
                el->get_CurrentHelpText(&help.raw);
                BString value,aria;
                el->get_CurrentAriaProperties(&aria.raw);
                ComPtr<IUIAutomationValuePattern> pattern;
                if(SUCCEEDED(el->GetCurrentPatternAs(UIA_ValuePatternId,IID_PPV_ARGS(&pattern)))&&pattern)
                    pattern->get_CurrentValue(&value.raw);
                ComPtr<IUIAutomationRangeValuePattern> progress;
                Range range;
                if(SUCCEEDED(el->GetCurrentPatternAs(UIA_RangeValuePatternId,IID_PPV_ARGS(&progress)))&&progress){
                    Range r;
                    if(SUCCEEDED(progress->get_CurrentMinimum(&r.minimum))&&SUCCEEDED(progress->get_CurrentMaximum(&r.maximum))&&
                       SUCCEEDED(progress->get_CurrentValue(&r.value)))range=r;
                }
                result.ObserveRange(bounds,range,name.Value(),value.Value(),aria.Value());
            }
            buttons.Consider(positions,bounds,type,name.Value(),el);
            result.Observe(bounds,type,name.Value(),help.Value());
        }
        return true;
    }
    Sample Poll(Buttons& buttons){
        if(!target.Valid()||!IsWindowVisible(target.hwnd)||!GetWindowRect(target.hwnd,&target.rect)){
            target={};
            EnumWindows(Consider,reinterpret_cast<LPARAM>(&target));
        }
        if(!target.hwnd)return {};
        Sample s;
        s.pid=target.pid;s.window=target.hwnd;s.track=target.Title();
        PlayerBar bar;
        const bool hasBar=!IsIconic(target.hwnd)&&ReadBar(bar,buttons);
        if(!target.Valid())return {};
        const auto after=target.Title();
        if(!hasBar&&!target.primary)return {};
        ResolveTrack(s,after,target.primary,hasBar?&bar:nullptr);
        if(s.capture==Capture::Missing)return target.Valid()?s:Sample{};
        if(hasBar&&s.capture==Capture::Stable){
            s.time=bar.Position();s.canPause=bar.canPause;s.canPlay=bar.canPlay;
            if(target.primary&&!after.title.empty()&&!bar.conflictingTitle){
                s.canControl=buttons.previous.Valid()&&buttons.next.Valid()&&buttons.transport.Valid()&&
                             s.canPause!=s.canPlay;
                if(buttons.heart.Valid())s.liked=buttons.heart.liked;
            }
        }
        if(!s.track.title.empty()&&s.canPlay==s.canPause)s.audio=activity.Read(s.pid);
        return target.Valid()?s:Sample{};
    }
    bool Invoke(const Intent& request,const Sample& sample,const Buttons& buttons)const{
        if(!Current(request,sample,GetTickCount64())||target.hwnd!=request.hwnd||
           !target.Valid()||!target.primary||!IsWindowVisible(target.hwnd)||IsIconic(target.hwnd)||
           PlayerImage(target.pid).empty())return false;
        const auto& cmd=request.action==Action::ToggleFavorite?buttons.heart:
            request.action==Action::Previous?buttons.previous:
            request.action==Action::Next?buttons.next:buttons.transport;
        if(!cmd.SameButton())return false;
        if(request.action==Action::ToggleFavorite&&cmd.FavoriteState()!=request.liked)return false;
        const auto title=target.Title();
        if(title.title!=request.track.title||title.artist!=request.track.artist||!target.Valid()||
           GetTickCount64()-request.started>800)return false;
        if(cmd.toggle)return SUCCEEDED(cmd.toggle->Toggle());
        return cmd.invoke&&SUCCEEDED(cmd.invoke->Invoke());
    }
};
// The BrimDeck reader exposes a current playback record even when the
// player is minimized and Windows has no timeline. Keep UIA for controls.
OptionalMedia ReadBrimTrack() {
    auto record=platform::windows::InvokeBrim({{"op","track"}});
    if(record.empty())return {};
    Media media;
    media.session=record.value("pid",0u);
    media.title=text::Wide(record.value("title",""));
    media.artist=text::Wide(record.value("artist",""));
    media.neteaseSongId=record.value("songId","");
    auto input=island_playback::Read(media);
    input.duration=record.value("durationMs",0.0);
    input.position=record.value("positionMs",-1.0);
    const auto result=lens_player_record(input,record.value("controls",false));
    if(!result.available)return {};
    Identify(media);
    media.neteaseCover=record.value("artwork","");
    media.playing=record.value("playing",false);
    media.canPrevious=media.canNext=media.canToggle=media.canControl=result.control;
    media.duration=result.duration;
    media.position=result.position;
    media.positionKnown=media.estimatedPosition=result.known;
    media.canSeek=result.known&&result.control;
    return media;
}
OptionalMedia Combine(OptionalMedia current,OptionalMedia log,ULONGLONG elapsed){
    const auto plan=lens_player_combine(island_playback::Read(current),island_playback::Read(log),
        log&&log->canControl,elapsed);
    if(plan.replace){log->position=plan.position;return log;}
    if(!plan.combine)return current;
    current->neteaseSongId=std::move(log->neteaseSongId);
    current->neteaseCover=std::move(log->neteaseCover);
    if(plan.control){
        current->canPrevious=current->canNext=current->canToggle=current->canControl=true;
        current->canSeek=log->canSeek;
    }
    if(plan.copyArtist)current->artist=std::move(log->artist);
    if(plan.copyTime){
        current->position=plan.position;
        current->positionKnown=current->estimatedPosition=true;
        current->duration=log->duration;
    }
    current->playing=plan.playing;
    return current;
}
} // namespace local_playback

struct NeteaseLocalPlayback::State {
    std::mutex mutex;
    std::shared_ptr<platform::windows::PlaybackWake> changes;
    std::condition_variable wake;
    bool requested=false,release=false,stop=false,done=false;
    ULONGLONG due=0,generation=0;
    local_playback::Tracker tracker;
    local_playback::OptionalMedia logTrack;
    ULONGLONG logAt=0,recordUntil=0;
    bool recordDone=false,game=false;
    std::condition_variable recordWake;
    // A late worker completion must never reject a more recent opposite click.
    ULONGLONG revision=0;
    Delivery delivery=Delivery::Sent;
    struct Transport {nlohmann::json payload;ULONGLONG revision;};
    std::optional<Transport> transport;
    bool QueueTransport(const dynamic_island::Media& shown,const char* command,double seconds=-1){
        const auto now=GetTickCount64();
        if(stop||!shown.available||shown.app!="LumaDesk:caption"||!logTrack||!logTrack->canControl||
           logTrack->session!=shown.session||logTrack->id!=shown.id||logTrack->neteaseSongId!=shown.neteaseSongId||
           now-logAt>local_playback::Expiry||now>=recordUntil)return false;
        if(seconds>=0&&(!logTrack->canSeek||seconds>logTrack->duration))return false;
        const bool toggle=std::string_view(command)=="pause"||std::string_view(command)=="resume";
        if(transport&&toggle!=(transport->revision!=0))return false;
        // An explicit pause/resume replaces an unsent toggle with the final
        // direction. Never send a second generic media key as a fallback.
        transport=Transport{nlohmann::json{{"op","transport"},{"command",command},{"pid",shown.session},
            {"songId",shown.neteaseSongId},{"seconds",seconds}},toggle?++revision:0};
        if(toggle)delivery=Delivery::Queued;
        recordWake.notify_one();
        return true;
    }
    // UI Automation can block inside another application's accessibility
    // provider. Keep BrimDeck's independent record and clock alive throughout.
    void ReadRecords() noexcept {
        using namespace local_playback;
        std::unique_lock lock(mutex);
        while(!stop){
            recordWake.wait(lock,[this]{return stop||recordUntil;});
            const auto token=generation;
            while(!stop&&generation==token&&GetTickCount64()<recordUntil){
                const auto command=std::exchange(transport,std::nullopt);
                lock.unlock();
                bool sent=false;
                OptionalMedia next;
                try{
                    if(command)sent=platform::windows::InvokeBrim(command->payload).value("sent",false);
                    next=ReadBrimTrack();
                }catch(...){}
                lock.lock();
                if(stop||generation!=token)break;
                if(command&&command->revision&&command->revision==revision)
                    delivery=sent?Delivery::Sent:Delivery::Failed;
                const auto now=GetTickCount64();
                if(next){
                    const bool changed=logTrack&&logTrack->playing!=next->playing;
                    logTrack=std::move(next);logAt=now;
                    if(changed&&changes)changes->Changed();
                }else if(logTrack&&(now-logAt>Expiry||PlayerImage(static_cast<DWORD>(logTrack->session)).empty())){
                    logTrack.reset();
                }
                // The local clock extrapolates a playing record. During games,
                // sample it once a second and look for an absent player less often.
                const auto delay=command?120:game?(logTrack?1000:2500):
                    logTrack?(logTrack->playing?ActiveDelay:600):logAt?QuietDelay:240;
                if(!logAt)logAt=now;
                recordWake.wait_for(lock,std::chrono::milliseconds(delay),[&]{return stop||generation!=token||transport.has_value();});
            }
            if(generation==token){recordUntil=0;logTrack.reset();transport.reset();logAt=0;}
            lock.unlock();
            platform::windows::InvokeBrim({{"op","stop"}});
            lock.lock();
        }
        recordDone=true;
        wake.notify_all();
    }
    std::optional<local_playback::Intent> action;
    HWND lastWindow=nullptr;
    ULONGLONG inhibitUntil=0;
    bool lastToggle=false;
    void Run() noexcept {
        using namespace local_playback;
        const HRESULT init=CoInitializeEx(nullptr,COINIT_MULTITHREADED);
        std::unique_ptr<Accessible> reader;
        bool retry=false;
        for(;;){
            std::unique_lock lock(mutex);
            const bool followup=std::exchange(retry,false);
            const auto ready=[&]{return requested||release||stop;};
            if(followup){
                // One bounded re-read, independent of the slower UI timer.
                // Clear, shutdown and explicit controls still wake immediately.
                wake.wait_for(lock,std::chrono::milliseconds(RecheckDelay),ready);
            }else if(!wake.wait_for(lock,std::chrono::milliseconds(3500),ready)){
                tracker={};
                lock.unlock();reader.reset();lock.lock();
                wake.wait(lock,ready);
            }
            if(stop)break;
            if(release){release=false;lock.unlock();reader.reset();continue;}
            const auto token=generation;
            const auto intent=std::exchange(action,std::nullopt);
            const auto version=revision;
            const bool toggle=intent&&intent->action==Action::Toggle;
            bool sent=false,recheck=false;
            requested=false;
            lock.unlock();
            const auto before=GetTickCount64();
            Sample sample;
            try {
                if(SUCCEEDED(init)){
                    if(!reader)reader=std::make_unique<Accessible>();
                    Buttons buttons;
                    sample=reader->Poll(buttons);
                    if(intent){
                        lock.lock();
                        const bool valid=!stop&&token==generation&&(!toggle||version==revision);
                        lock.unlock();
                        if(valid&&toggle&&sample.canPause!=intent->playing){
                            // The previous click may still be taking effect.
                            // Re-read once without firing a toggle in reverse.
                            auto opposite=*intent;
                            opposite.playing=!opposite.playing;
                            const auto now=GetTickCount64();
                            recheck=Current(opposite,sample,now)&&now-intent->started<RecheckDelay;
                        }else if(valid&&reader->Invoke(*intent,sample,buttons)){
                            sent=true;
                        }
                        if(sent&&!toggle){
                            sample.canControl=false;sample.liked=-1;
                        }
                    }
                }
            } catch(...){reader.reset();}
            const auto now=GetTickCount64();
            if(!sample.pid||now-before>Expiry){reader.reset();sample={};}
            lock.lock();
            if(token!=generation||stop)continue;
            if(toggle&&version==revision){
                if(recheck)action=intent;
                else delivery=sent?Delivery::Sent:Delivery::Failed;
            }
            try{
                const bool wasPlaying=tracker.previous&&tracker.previous->playing;
                const bool hadReading=tracker.previous.has_value();
                const auto current=tracker.Update(sample,now);
                if(changes&&hadReading&&current&&wasPlaying!=current->playing&&
                   sample.capture==Capture::Stable&&sample.canPause!=sample.canPlay)
                    changes->Changed();
                lastWindow=sample.window;
                retry=(recheck&&version==revision)||(!followup&&(sample.capture==Capture::TitleOnly||
                       (sample.capture==Capture::Missing&&current.has_value())));
                due=retry?~ULONGLONG{}:now+(intent?160:
                    !sample.pid&&!logTrack?AbsentDelay:
                    (current&&current->playing)||(logTrack&&logTrack->playing)?ActiveDelay:QuietDelay);
            }catch(...){tracker={};due=now+AbsentDelay;}
        }
        reader.reset();
        if(SUCCEEDED(init))CoUninitialize();
        {std::lock_guard lock(mutex);done=true;}
        wake.notify_all();
    }
};
NeteaseLocalPlayback::NeteaseLocalPlayback():state_(std::make_shared<State>()){}
void NeteaseLocalPlayback::SetWake(std::shared_ptr<platform::windows::PlaybackWake> changes){
    std::lock_guard lock(state_->mutex);
    state_->changes=std::move(changes);
}
NeteaseLocalPlayback::~NeteaseLocalPlayback(){
    std::unique_lock lock(state_->mutex);
    state_->stop=true;state_->wake.notify_all();state_->recordWake.notify_all();
    state_->wake.wait_for(lock,std::chrono::milliseconds(180),[this]{
        return (!worker_.joinable()||state_->done)&&(!recordWorker_.joinable()||state_->recordDone);
    });
    const bool done=state_->done,recordDone=state_->recordDone;
    lock.unlock();
    if(worker_.joinable()){if(done)worker_.join();else worker_.detach();}
    if(recordWorker_.joinable()){if(recordDone)recordWorker_.join();else recordWorker_.detach();}
}
void NeteaseLocalPlayback::Clear(){
    std::lock_guard lock(state_->mutex);
    if(!state_->due&&!state_->requested&&!state_->tracker.previous&&!state_->recordUntil)return;
    ++state_->generation;
    state_->recordUntil=state_->logAt=0;state_->transport.reset();
    state_->delivery=Delivery::Failed;state_->lastToggle=false;
    state_->recordWake.notify_one();
    state_->tracker={};state_->logTrack.reset();state_->requested=false;state_->due=0;
    state_->lastWindow=nullptr;state_->action.reset();state_->inhibitUntil=0;
    if(worker_.joinable()){state_->release=true;state_->wake.notify_one();}
}
bool NeteaseLocalPlayback::Seek(const dynamic_island::Media& media,double seconds){
    if(!media.canSeek||!std::isfinite(seconds)||seconds<0||seconds>media.duration)return false;
    std::lock_guard lock(state_->mutex);
    return state_->QueueTransport(media,"seek",seconds);
}
bool NeteaseLocalPlayback::Control(dynamic_island::Action action,const dynamic_island::Media& shown){
    using dynamic_island::Action;
    std::lock_guard lock(state_->mutex);
    if(!shown.neteaseSongId.empty()&&shown.canToggle){
        if(action==Action::Toggle)return state_->QueueTransport(shown,shown.playing?"pause":"resume");
        if(action==Action::Previous)return state_->QueueTransport(shown,"previous");
        if(action==Action::Next)return state_->QueueTransport(shown,"next");
    }
    const auto session=shown.session;
    const auto& id=shown.id;
    const auto now=GetTickCount64();
    const bool toggle=action==Action::Toggle;
    if(state_->stop||state_->release||!state_->lastWindow||!worker_.joinable()||
       (state_->action&&(!toggle||state_->action->action!=Action::Toggle))||
       (now<state_->inhibitUntil&&(!toggle||!state_->lastToggle)))return false;
    const auto media=state_->tracker.Get(now);
    if(!media||!local_playback::Supports(*media,action,session,id))return false;
    state_->action=local_playback::Intent{action,session,std::string(id),{media->title,media->artist},state_->lastWindow,
        now,toggle?shown.playing:media->playing,media->liked};
    state_->lastToggle=toggle;
    if(toggle){++state_->revision;state_->delivery=Delivery::Queued;}
    state_->requested=true;state_->inhibitUntil=now+450;state_->wake.notify_one();
    return true;
}
std::optional<dynamic_island::Media> NeteaseLocalPlayback::Snapshot(bool game,Delivery* delivery){
    std::lock_guard lock(state_->mutex);
    if(delivery)*delivery=state_->delivery;
    state_->game=game;
    const auto now=GetTickCount64();
    if(!recordWorker_.joinable()){
        try{recordWorker_=std::thread([state=state_]{state->ReadRecords();});}catch(...){}
    }
    const bool starting=!state_->recordUntil;
    state_->recordUntil=now+3500;
    if(starting)state_->recordWake.notify_one();
    // A current playback record already supplies the lyric clock. Avoid
    // traversing a second application's UI tree while it is behind the game.
    if(game&&state_->logTrack&&state_->logTrack->playing&&state_->logTrack->positionKnown&&
       now-state_->logAt<=local_playback::Expiry)
        return local_playback::Combine({},state_->logTrack,now-state_->logAt);
    if(now>=state_->due){
        if(!worker_.joinable()){
            try{worker_=std::thread([state=state_]{state->Run();});}
            catch(...){state_->due=now+local_playback::AbsentDelay;return {};}
        }
        state_->requested=true;
        state_->due=~ULONGLONG{};
        state_->wake.notify_one();
    }
    return local_playback::Combine(state_->tracker.Get(now),state_->logTrack,now-state_->logAt);
}
} // namespace lume::shell
