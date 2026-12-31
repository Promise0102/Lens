#pragma once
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
    enum class Problem { None, Send, Stash, File, Count };
    Mode mode=Mode::Hidden;
    Problem problem=Problem::None;
    bool stash=false,paired=false;
    unsigned count=0;
    std::vector<std::wstring> paths;
    std::vector<LinkPhone> devices;
    std::wstring filename,extension,recipient;
    bool TracksDevices() const {return mode==Mode::Drag||mode==Mode::Pick;}
    float Width() const { return TracksDevices()?360.f:296.f; }
    float Height() const {
        if(!TracksDevices())return 76;
        return (mode==Mode::Drag?112.f:157.f)+(devices.size()>1?49.f:0.f);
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
        next.erase(std::remove_if(next.begin(),next.end(),[](const LinkPhone& d){return !d.online;}),next.end());
        if(paired==hasPair&&next.size()==devices.size()&&std::equal(devices.begin(),devices.end(),next.begin(),
            [](const LinkPhone& a,const LinkPhone& b){return a.id==b.id&&a.name==b.name;}))return false;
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
    static WidgetRect PhoneRect(float w,int i){return {14,57+49.f*i,w-28,43};}
    static WidgetRect LocalRect(float w,float h){return {16,h-42,(w-42)*.5f,30};}
    static WidgetRect CancelRect(float w,float h,bool local){
        return local?WidgetRect{w*.5f+5,h-42,(w-42)*.5f,30}:WidgetRect{16,h-42,w-32,30};
    }
    int Hit(float x,float y,float w,float h)const{
        if(mode!=Mode::Pick)return Blank;
        const auto inside=[&](WidgetRect r){return x>=r.x&&y>=r.y&&x<r.x+r.width&&y<r.y+r.height;};
        if(inside(CancelRect(w,h,CanStage())))return Cancel;
        if(CanStage()&&inside(LocalRect(w,h)))return Local;
        for(int i=0;i<static_cast<int>(devices.size());++i)
            if(CanSend()&&devices[static_cast<std::size_t>(i)].online&&inside(PhoneRect(w,i)))return FirstPhone+i;
        return Blank;
    }
    void Draw(WidgetCanvas& c,float w,float h,float fade,bool english,int hover,int pressed,bool glass)const{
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
        label(dragging?tr(L"在线设备",L"Online devices"):tr(L"发送到手机",L"Send to phone"),
            {65,9,w-85,21},14.5f,light,1,bold);
        const bool err=problem!=Problem::None;
        const auto sub=problem==Problem::Send?tr(L"未能加入队列，请检查设备后重试",L"Could not queue. Check the phone and retry."):
            problem==Problem::Stash?tr(L"暂存空间不足，请清理后重试",L"File tray full. Clear some items first."):
            problem==Problem::File?tr(L"仅支持普通文件，文件夹请先压缩",L"Send files only. Zip folders first."):
            problem==Problem::Count?tr(L"请每次拖入 1 至 32 个文件",L"Drop 1 to 32 files at a time."):
            dragging?fileCount+(!devices.empty()?tr(L"  ·  松开后选择接收设备",L"  ·  Drop to choose a device"):
                stash?tr(L"  ·  松开可暂存到本机",L"  ·  Drop to keep in tray"):L""):
            count==1?filename:fileCount+L"  ·  "+filename;
        label(sub,{65,29,w-83,18},11,err?0xffb86b:light,err?1.f:.66f);
        if(devices.empty()){
            c.Rounded(PhoneRect(w,0),12,0xffffff,.065f*fade);
            const auto hint=paired?tr(L"暂无在线设备，请在手机上开启互联",L"No phones online. Open Link on your phone."):
                tr(L"请在「互联」中配对手机",L"Pair a phone in Link first.");
            label(hint,PhoneRect(w,0),12,light,.74f,medium,center);
        }
        for(int i=0;i<static_cast<int>(devices.size());++i){
            const auto& d=devices[static_cast<std::size_t>(i)];
            auto r=PhoneRect(w,i);
            const int hit=FirstPhone+i;
            const bool enabled=dragging?problem==Problem::None:CanSend();
            const bool active=!dragging&&enabled&&hover==hit;
            const float reveal=std::clamp((fade-i*.14f)/(1.f-i*.14f),0.f,1.f);
            r.y+=9.f*(1-reveal);
            const auto color=enabled?(i?0xb8a4ff:blue):0xb7bdca;
            c.Rounded(r,12,active?color:0xffffff,(active?(pressed==hit?.32f:.19f):enabled?.095f:.055f)*reveal);
            const float x=27,cy=r.y+21.5f;
            c.Rounded({x,cy-10,13,20},3.5f,color,(enabled?1.f:.55f)*reveal);
            c.Rounded({x+1.5f,cy-8.5f,10,17},2.5f,0x16181e,reveal);
            c.Line(x+5,cy+6,x+8,cy+6,color,reveal,1.15f);
            const auto phone=d.name.empty()?tr(L"安卓手机",L"Android phone"):d.name;
            label(phone,{53,r.y,w-161,r.height},13,light,enabled?.98f:.49f,medium);
            c.Ellipse({w-88,cy-2.5f,5,5},mint,reveal);
            label(tr(L"在线",L"Online"),{w-77,r.y,49,r.height},10.5f,mint,.97f);
            if(!dragging&&enabled){
                const float arrow=w-33+(active?2.f:0.f);
                c.Line(arrow-3,cy-4,arrow+1,cy,light,.68f*reveal,1.4f);
                c.Line(arrow+1,cy,arrow-3,cy+4,light,.68f*reveal,1.4f);
            }
        }
        if(dragging)return;
        const auto button=[&](WidgetRect r,int action,const std::wstring& title){
            c.Rounded(r,14,0xffffff,(hover==action?(pressed==action?.22f:.16f):.075f)*fade);
            label(title,r,11.8f,light,hover==action?1.f:.78f,medium,center);
        };
        if(CanStage())button(LocalRect(w,h),Local,tr(L"本机暂存",L"Keep in tray"));
        button(CancelRect(w,h,CanStage()),Cancel,tr(L"取消",L"Cancel"));
    }
};
} // namespace lume::platform::windows::island_link
