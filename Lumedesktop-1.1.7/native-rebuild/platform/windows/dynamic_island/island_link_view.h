#pragma once
#include "platform/windows/dynamic_island/island_hover.h"
#include "platform/windows/dynamic_island/island_link.h"
#include "platform/windows/dynamic_island/island_paint.h"
#include <array>
#include <cmath>

namespace lume::platform::windows::island_link {
struct Targets {
    ULONGLONG tick;
    float from[2];
    unsigned zone,mode,problem,files,phones;
    bool stash,online[2];
};
struct Destination {
    Targets targets;
    ULONGLONG now;
    island_paint::Text filename,extension,recipient,names[2];
    IslandHover hover;
    int pressed;
    float w,h,fade;
    bool english,glass;
};
static_assert(sizeof(Targets)==40&&sizeof(Destination)==168&&offsetof(Destination,hover)==128);
extern "C" {
unsigned lens_island_destination_zone(const Targets*,float,float,float,float) noexcept;
bool lens_island_destination_aim(Targets*,unsigned,ULONGLONG) noexcept;
int lens_island_destination_hit(const Targets*,float,float,float,float) noexcept;
void lens_island_destination(island_paint::Canvas,const Destination*) noexcept;
}
struct Sheet final {
    static constexpr int FirstPhone=8100, Local=8102, Cancel=8103, Blank=299;
    enum class Mode { Hidden, Drag, Pick, Queued };
    enum class Zone { None, Tray, Phones };
    enum class Problem { None, Send, Stash, File, Count };
    Mode mode=Mode::Hidden;
    Problem problem=Problem::None;
    bool stash=false,paired=false;
    Zone zone=Zone::None;
    float fromTray=0,fromPhones=0;
    ULONGLONG zoneTick=0;
    unsigned count=0;
    std::vector<std::wstring> paths;
    std::vector<LinkPhone> devices;
    std::wstring filename,extension,recipient;
    bool TracksDevices() const {return mode==Mode::Drag||mode==Mode::Pick;}
    float Width() const { return TracksDevices()?392.f:296.f; }
    float Height() const {
        return TracksDevices()?202.f:76.f;
    }
    Targets State()const{
        return {zoneTick,{fromTray,fromPhones},static_cast<unsigned>(zone),static_cast<unsigned>(mode),
            static_cast<unsigned>(problem),count,static_cast<unsigned>(devices.size()),stash,
            {!devices.empty()&&devices[0].online,devices.size()>1&&devices[1].online}};
    }
    Zone ZoneAt(float x,float y,float w,float h)const{
        const auto s=State();
        return static_cast<Zone>(lens_island_destination_zone(&s,x,y,w,h));
    }
    bool Transition(ULONGLONG now)const{return mode==Mode::Drag&&zoneTick&&now-zoneTick<145;}
    bool Aim(Zone next,ULONGLONG now){
        auto s=State();
        if(!lens_island_destination_aim(&s,static_cast<unsigned>(next),now))return false;
        fromTray=s.from[0];fromPhones=s.from[1];zone=next;zoneTick=s.tick;return true;
    }
    bool Active() const { return mode!=Mode::Hidden; }
    bool CanSend() const {return mode==Mode::Pick&&!paths.empty()&&problem!=Problem::File&&problem!=Problem::Count;}
    bool CanStage() const {return mode==Mode::Pick&&stash&&!paths.empty()&&problem!=Problem::Count;}
    static std::wstring Tag(const std::wstring& name) {
        const auto dot=name.find_last_of(L'.');
        if(dot==name.npos||dot+1==name.size()||name.size()-dot>6)return {};
        auto tag=name.substr(dot+1);
        for(auto& ch:tag){
            if(ch>=L'a'&&ch<=L'z')ch=static_cast<wchar_t>(ch-32);
            if((ch<L'A'||ch>L'Z')&&(ch<L'0'||ch>L'9'))return {};
        }
        return tag;
    }
    static std::wstring Label(const std::wstring& path) {
        const auto slash=path.find_last_of(L"\\/");
        auto text=path.substr(slash==path.npos?0:slash+1);
        for(auto& ch:text)if(ch<32||(ch>=0x7f&&ch<=0x9f)||(ch>=0x2028&&ch<=0x202e)||(ch>=0x2066&&ch<=0x2069))ch=L' ';
        return text;
    }
    void Clear(){ *this=Sheet{}; }
    void Drag(unsigned size,bool local){
        Clear();mode=Mode::Drag;count=size;stash=local;
        if(count>32)problem=Problem::Count;
        Refresh();
    }
    void Pick(const std::vector<std::wstring>& drop,bool local,Problem blocked=Problem::None) {
        Clear();mode=Mode::Pick;problem=blocked;stash=local;
        count=static_cast<unsigned>(drop.size());
        if(count>32)problem=Problem::Count;
        if(problem!=Problem::Count)paths=drop;
        if(!drop.empty()&&problem!=Problem::Count){
            filename=Label(drop.front());
            extension=Tag(filename);
            for(std::size_t i=1;i<drop.size()&&!extension.empty();++i)
                if(Tag(Label(drop[i]))!=extension)extension.clear();
        }
        Refresh();
    }
    bool Refresh() {
        if(!TracksDevices())return false;
        auto next=LinkTargets();
        const bool hasPair=!next.empty();
        if(paired==hasPair&&next.size()==devices.size()&&std::equal(devices.begin(),devices.end(),next.begin(),
            [](const LinkPhone& a,const LinkPhone& b){return a.id==b.id&&a.name==b.name&&a.online==b.online;}))return false;
        paired=hasPair;devices=std::move(next);return true;
    }
    std::string DeviceAt(int action) const {
        if(!CanSend()||action<FirstPhone||action>=FirstPhone+static_cast<int>(devices.size()))return {};
        const auto& d=devices[static_cast<std::size_t>(action-FirstPhone)];
        return d.online?d.id:std::string{};
    }
    static bool Action(int hit){return hit>=FirstPhone&&hit<=Cancel;}
    void Queued(std::wstring name) {
        const auto sent=count;Clear();count=sent;recipient=std::move(name);mode=Mode::Queued;
    }
    int Hit(float x,float y,float w,float h)const{
        const auto s=State();
        return lens_island_destination_hit(&s,x,y,w,h);
    }
    void Draw(WidgetCanvas& c,float w,float h,float fade,bool english,const IslandHover& hover,int pressed,bool glass)const{
        using island_paint::View;
        Destination data{State(),GetTickCount64(),View(filename),View(extension),View(recipient),{},
            hover,pressed,w,h,fade,english,glass};
        for(std::size_t i=0;i<devices.size()&&i<2;++i)data.names[i]=View(devices[i].name);
        lens_island_destination(island_paint::Paint(c),&data);
    }
};
} // namespace lume::platform::windows::island_link
