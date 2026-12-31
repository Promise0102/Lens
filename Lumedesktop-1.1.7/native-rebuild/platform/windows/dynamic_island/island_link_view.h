#pragma once
#include "platform/windows/dynamic_island/island_hover.h"
#include "platform/windows/dynamic_island/island_link.h"
#include "platform/windows/widget_ui/text_fit.h"
#include <array>
#include <cmath>

namespace lume::platform::windows::island_link {
// The same geometry drives rendering and pointer tests. No file icons or
// shell launchers are consulted for an installer coming from an external drag.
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
    // A shared neutral gutter avoids accidental staging over the divider.
    // The target dimensions do not move when a phone connects mid-drag.
    Zone ZoneAt(float x,float y,float w,float h)const{
        if(mode!=Mode::Drag||problem==Problem::Count||w<260||h<135||
           x<0||x>=w||y<0||y>=h||std::abs(x-w*.5f)<6)return Zone::None;
        if(x<w*.5f)return stash?Zone::Tray:Zone::None;
        return Zone::Phones;
    }
    float Highlight(Zone target,ULONGLONG now)const{
        float t=zoneTick&&now>=zoneTick?std::min(1.f,static_cast<float>(now-zoneTick)/145.f):1.f;
        t=t*t*(3-2*t);
        const float from=target==Zone::Tray?fromTray:fromPhones;
        return from+(float(zone==target)-from)*t;
    }
    bool Transition(ULONGLONG now)const{return mode==Mode::Drag&&zoneTick&&now-zoneTick<145;}
    bool Aim(Zone next,ULONGLONG now) {
        if(mode!=Mode::Drag||zone==next)return false;
        fromTray=Highlight(Zone::Tray,now);fromPhones=Highlight(Zone::Phones,now);
        zone=next;zoneTick=now;return true;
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
    static WidgetRect LocalRect(float w){return {14,55,w*.5f-23,105};}
    static WidgetRect PhonesRect(float w){return {w*.5f+9,55,w*.5f-23,105};}
    WidgetRect PhoneRect(float w,int i)const {
        const auto box=PhonesRect(w);
        return {box.x+5,devices.size()==1?91.f:82+37.f*i,box.width-10,devices.size()==1?53.f:33.f};
    }
    static WidgetRect CancelRect(float w,float h){return {w*.5f-46,h-35,92,26};}
    int Hit(float x,float y,float w,float h)const{
        if(mode!=Mode::Pick)return Blank;
        const auto inside=[&](WidgetRect r){return x>=r.x&&y>=r.y&&x<r.x+r.width&&y<r.y+r.height;};
        if(inside(CancelRect(w,h)))return Cancel;
        if(CanStage()&&inside(LocalRect(w)))return Local;
        for(int i=0;i<static_cast<int>(devices.size());++i)
            if(CanSend()&&devices[static_cast<std::size_t>(i)].online&&inside(PhoneRect(w,i)))return FirstPhone+i;
        return Blank;
    }
    void Draw(WidgetCanvas& c,float w,float h,float fade,bool english,const IslandHover& hover,int pressed,bool glass)const{
        if(!Active()||fade<.01f||w<140||h<38)return;
        constexpr auto medium=WidgetTextWeight::Medium;
        constexpr auto bold=WidgetTextWeight::Semibold;
        constexpr auto center=WidgetTextAlign::Center;
        constexpr unsigned mint=0x61e3c2,light=0xf4f6ff,blue=0x8dbaff;
        const auto tr=[&](const wchar_t* zh,const wchar_t* en){return std::wstring(english?en:zh);};
        const auto label=[&](const std::wstring& s,WidgetRect r,float size,unsigned color,float opacity,
                             WidgetTextWeight weight=WidgetTextWeight::Normal,WidgetTextAlign align=WidgetTextAlign::Left){
            if(opacity>.005f&&r.width>0)c.Text(FitWeightedText(c,s,r.width,size,weight),r,size,color,opacity*fade,weight,align);
        };
        const auto fileCount=std::to_wstring(count)+(english?(count==1?L" file":L" files"):L" 个文件");
        if(glass)c.Rounded({2,2,w-4,h-4},std::min(h*.45f,22.f),0x080a10,.43f*fade);
        if(mode==Mode::Queued){
            const float cy=h*.5f;
            c.Ellipse({20,cy-17,34,34},mint,.16f*fade);
            c.Line(30,cy,35,cy+5,mint,fade,1.9f);
            c.Line(35,cy+5,45,cy-5,mint,fade,1.9f);
            label(tr(L"已加入发送队列",L"Queued for transfer"),{66,cy-21,w-82,23},14,light,1,bold);
            label(fileCount+L"  ·  "+recipient,{66,cy+2,w-82,19},11,light,.64f);
            return;
        }
        const bool dragging=mode==Mode::Drag;
        const bool app=extension==L"APK"||extension==L"EXE"||extension==L"MSI"||extension==L"MSIX"||extension==L"AAB"||extension==L"XAPK";
        const unsigned tint=app?mint:blue;
        c.Rounded({18,13,37,32},9,tint,.18f*fade);
        if(!extension.empty())label(extension,{19,13,35,32},extension.size()>3?9.5f:11.5f,tint,1,bold,center);
        else{
            c.Rounded({29,21,12,15},2,tint,.60f*fade);c.Rounded({32,24,12,15},2,tint,fade);
            c.Line(35,29,41,29,0x0d172a,fade,1.1f);c.Line(35,33,40,33,0x0d172a,fade,1.1f);
        }
        label(dragging?tr(L"选择放置位置",L"Choose a destination"):tr(L"文件去向",L"Choose a destination"),
            {65,9,w-85,21},14.5f,light,1,bold);
        const bool err=problem!=Problem::None;
        const auto sub=problem==Problem::Send?tr(L"未能加入队列，请检查设备后重试",L"Could not queue. Check the phone and retry."):
            problem==Problem::Stash?tr(L"暂存空间不足，请清理后重试",L"File tray full. Clear some items first."):
            problem==Problem::File?tr(L"仅支持普通文件，文件夹请先压缩",L"Send files only. Zip folders first."):
            problem==Problem::Count?tr(L"请每次拖入 1 至 32 个文件",L"Drop 1 to 32 files at a time."):
            dragging?fileCount:count==1?filename:fileCount+L"  ·  "+filename;
        label(sub,{65,29,w-83,18},11,err?0xffb86b:light,err?1.f:.66f);
        if(w<228||h<100)return;
        const auto tick=GetTickCount64();
        const bool localAllowed=dragging?stash&&!err:CanStage();
        const bool phoneAllowed=dragging?!err:CanSend();
        const float trayInk=localAllowed?(dragging?Highlight(Zone::Tray,tick):
            hover(Local)*(pressed==Local?1.f:.72f)):0.f;
        const float phoneInk=phoneAllowed?(dragging?Highlight(Zone::Phones,tick):
            .20f+.57f*std::max(hover(FirstPhone),hover(FirstPhone+1))):0.f;
        const auto panel=[&](WidgetRect r,unsigned rgb,float amount){
            c.Rounded(r,14,0xffffff,.054f*fade);
            if(amount<.004f)return;
            c.Rounded(r,14,rgb,.48f*amount*fade);
            c.Rounded({r.x+1,r.y+1,r.width-2,r.height-2},13,0x101317,.80f*amount*fade);
        };
        const auto tray=LocalRect(w),phones=PhonesRect(w);
        const float split=w*.5f,cx=tray.x+tray.width*.5f,cy=94-2.5f*trayInk;
        c.Line(split,62,split,153,0xffffff,.20f*fade,1);
        panel(tray,mint,trayInk);panel(phones,blue,phoneInk);
        const unsigned trayColor=localAllowed?mint:0xa8aeba;
        const float ink=fade*(localAllowed?1.f:.48f);
        // Native tray / arrow glyph, with a slight lift as it becomes active.
        c.Line(cx,cy-15,cx,cy-2,trayColor,ink,1.9f);
        c.Line(cx-5,cy-7,cx,cy-2,trayColor,ink,1.9f);
        c.Line(cx+5,cy-7,cx,cy-2,trayColor,ink,1.9f);
        c.Line(cx-12,cy-1,cx-12,cy+7,trayColor,ink,1.8f);
        c.Line(cx-12,cy+7,cx+12,cy+7,trayColor,ink,1.8f);
        c.Line(cx+12,cy+7,cx+12,cy-1,trayColor,ink,1.8f);
        label(tr(L"本机暂存",L"File tray"),{tray.x,108,tray.width,22},14,
              trayInk>.5f?mint:light,localAllowed?1.f:.54f,bold,center);
        const auto localHint=!stash?tr(L"暂存未开启",L"Tray disabled"):
            dragging?tr(L"松开即可暂存",L"Drop to keep"):tr(L"点击暂存到本机",L"Keep on this PC");
        label(localHint,{tray.x+3,132,tray.width-6,16},10.6f,light,localAllowed?.67f:.44f,medium,center);
        const float titleX=phones.x+14,ty=69;
        c.Rounded({titleX,ty-6,8,13},2,blue,.97f*fade);
        c.Rounded({titleX+1.2f,ty-4.8f,5.6f,10.6f},1,0x14161a,fade);
        c.Line(titleX+3,ty+4.2f,titleX+5,ty+4.2f,blue,fade,1.f);
        label(tr(L"配对设备",L"Devices"),{titleX+15,59,phones.width-30,20},12,
            phoneInk>.5f?blue:light,.96f,bold);
        if(devices.empty()){
            const auto hint=tr(L"请在手机打开棱光互联",L"Open LumaLink on your phone");
            const float textWidth=phones.width-14;
            const float y=english||textWidth<115?96.f:104.f;
            c.WrappedText(hint,{phones.x+7,y,textWidth,43},11.1f,light,.76f*fade,medium,center);
        }
        for(int i=0;i<static_cast<int>(devices.size());++i){
            const auto& d=devices[static_cast<std::size_t>(i)];
            auto r=PhoneRect(w,i);
            const int hit=FirstPhone+i;
            const bool enabled=phoneAllowed&&d.online;
            const float active=!dragging&&enabled?hover(hit):0.f;
            const float reveal=std::clamp((fade-i*.14f)/(1.f-i*.14f),0.f,1.f);
            r.y+=5.f*(1-reveal);
            const auto color=enabled?blue:0xb7bdca;
            c.Rounded(r,10,0xffffff,(enabled?.088f:.036f)*(1-active)*reveal);
            if(active>0)c.Rounded(r,10,color,(pressed==hit?.31f:.19f)*active*reveal);
            const auto phone=d.name.empty()?tr(L"安卓手机",L"Android phone"):d.name;
            const auto status=d.online?tr(L"在线",L"Online"):tr(L"离线",L"Offline");
            const float statusWidth=english?34.f:22.f;
            const float mid=r.y+r.height*.5f;
            const auto stateColor=d.online?mint:0x9ea2ac;
            c.Ellipse({r.x+8,mid-2.5f,5,5},stateColor,.9f*reveal);
            label(phone,{r.x+18,r.y,r.width-27-statusWidth,r.height},r.width<135?11.2f:12.1f,
                light,enabled?.98f:.56f,medium);
            label(status,{r.x+r.width-statusWidth-8,r.y,statusWidth+1,r.height},10,stateColor,d.online?.98f:.78f,
                  medium,WidgetTextAlign::Right);
        }
        if(h<192)return;
        if(dragging){
            const auto hint=zone==Zone::Tray&&localAllowed?tr(L"松开暂存到本机",L"Release to keep on this PC"):
                zone==Zone::Phones?tr(L"松开后选择接收设备",L"Release to choose a phone"):
                tr(L"移出灵动岛取消",L"Drag away to cancel");
            label(hint,{12,h-35,w-24,26},11,light,.73f,medium,center);
        }else{
            const auto r=CancelRect(w,h);
            c.Rounded(r,13,0xffffff,(.078f+(pressed==Cancel?.142f:.082f)*hover(Cancel))*fade);
            label(tr(L"取消",L"Cancel"),r,11.8f,light,.82f+.18f*hover(Cancel),medium,center);
        }
    }
};
} // namespace lume::platform::windows::island_link
