// No personal files, shell context menu or real user desktop. Only synthetic
// data is used; a non-input Win32 desktop is required before creating HWNDs.
#include "apps/shell/organizer_session.h"
#include "platform/windows/organizer/organizer_text.h"
#include "platform/windows/organizer/organizer_view.h"
#include <ole2.h>
#include <gdiplus.h>
#include <filesystem>
#pragma comment(lib,"gdiplus")
#include "core/organizer/desktop_organization.h"
#include "vendor/nlohmann/json.hpp"
#include <map>
#include <set>
#include <cstdio>
#include <thread>
#include <stdexcept>
namespace {
using namespace lume;
using namespace lume::platform::windows;
using Json=nlohmann::json;
using session=shell::OrganizerSession;
using op=organizer::WindowOperation;
constexpr auto id1="10000000-1111-4222-8333-abcdefabcdef";
constexpr auto id2="20000000-1111-4222-8333-abcdefabcdef";
void Check(bool ok,const char* what){if(!ok)throw std::runtime_error(what);}
struct Files:settings::IFileStore {
    std::map<std::string,std::string> data;
    bool fail=false;
    bool Read(const std::string& key,std::string& out)const override{
        auto i=data.find(key);if(i==data.end())return false;out=i->second;return true;
    }
    bool Exists(const std::string& p)const override{return data.count(p)!=0;}
    bool Write(const std::string& p,const std::string& v)override{if(fail)return false;data[p]=v;return true;}
    bool Rename(const std::string& a,const std::string& b)override{if(fail||!Exists(a))return false;data[b]=data[a];data.erase(a);return true;}
    bool Remove(const std::string& p)override{data.erase(p);return true;}
};
Json Decode(const std::wstring& msg){return Json::parse(OrganizerUtf8(msg));}
Json Command(session& s,std::string action,std::string v,bool success=true) {
    const Json cmd={{"version",1},{"scope","organizerWindows"},{"action",action},{action=="create"?"title":"id",v}};
    auto reply=s.HandleWindowMessage(OrganizerWide(cmd.dump()));Check(reply.has_value(),"unhandled command");
    auto obj=Decode(*reply);
    Check(obj["result"]=="applied"&&obj["saved"]==success,"operation result");
    Check((obj["error"]=="")==success,"operation error");
    return obj;
}
const std::vector<std::string> ids={
    id1,id2,"30000000-1111-4222-8333-abcdefabcdef","40000000-1111-4222-8333-abcdefabcdef"
};
const std::vector<std::string> titles={"AI",u8"游戏",u8"工作",u8"日常"};
organizer::State Four(){
    auto old=organizer::DesktopDefaults();
    for(auto& c:old.collections)c.transparent=true;
    for(std::size_t i=0;i<ids.size();++i){
        const int n=static_cast<int>(i)+1;
        Check(organizer::CreateCollection(old,ids[i],titles[i],organizer::Bounds{50*n,40*n,310+n,310+n})==organizer::Change::Changed,"setup");
        auto& c=*organizer::Find(old,ids[i]);c.transparent=true;c.glassSlot=n;c.iconScale=70+n;c.iconSpacing=n;c.showNames=i!=0;
        if(i==1)c.layout=organizer::Layout::List;
        if(i==2)c.locked=true;
    }
    return old;
}
void Model() {
    using namespace organizer;
    const auto key=[](std::string_view x){return std::string(x);};
    auto old=Four();
    for(std::size_t i=0;i<old.collections.size();++i){
        auto& c=old.collections[i];const auto file="report"+std::to_string(i)+".pdf";
        c.items.push_back({id2,std::string("C:\\Synthetic-Only\\")+file,file,ItemKind::File,i%2==0});
    }
    const auto before=old;
    UseCustomWindows(old);
    Check(WindowCount(old)==4&&CategoryCount(old)==4&&old.manualOnly,"remove automatic group only");
    Check(!old.newEntries.enabled&&!EnsureDesktopCollections(old)&&!RestoreDesktopCollections(old),"desktop auto-import disabled");
    DesktopSnapshot empty;empty.complete=true;
    Check(!SyncDesktop(old,empty,key,id1).changed,"no desktop rescan");
    std::string text;
    Check(Encode(old,text),"encode migrated profile");
    organizer::State restored;Check(Decode(text,restored,key),"decode migrated profile");
    UseCustomWindows(restored);
    std::string roundtrip;Check(Encode(restored,roundtrip)&&text==roundtrip,"idempotent migration");
    for(const auto& original:before.collections){
        const auto* c=Find(restored,original.id);
        Check(c&&c->items.size()==1&&c->items[0].path==original.items[0].path&&c->items[0].desktop==original.items[0].desktop,"stored references and metadata intact");
        if(IsArchived(restored,*c)){Check(!WindowVisible(*c),"archive cannot render");continue;}
        Check(c->bounds&&original.bounds&&c->bounds->x==original.bounds->x&&c->bounds->height==original.bounds->height&&
              c->title==original.title&&c->glassSlot==original.glassSlot&&c->iconScale==original.iconScale&&
              c->iconSpacing==original.iconSpacing&&c->locked==original.locked&&c->layout==original.layout,"manual geometry and appearance untouched");
    }
    auto grouped=Four();
    Check(MergeGroup(grouped,id1,"default")==Change::Changed&&MergeGroup(grouped,id2,"default")==Change::Changed,"two custom tabs inside old host");
    const auto toHost=grouped.collections.front().bounds;
    UseCustomWindows(grouped);
    Check(WindowCount(grouped)==3&&CategoryCount(grouped)==4&&Host(grouped,id2)->id==id1&&
        ActiveTab(grouped,id1)->id==id2&&Find(grouped,id1)->bounds->height==toHost->height,"promote only custom siblings");
    Check(Valid(grouped,key),"valid promoted structure");
    auto reversed=Four();
    Check(MergeGroup(reversed,"default",id2)==Change::Changed,"legacy group dragged into user window");
    Find(reversed,id1)->title=u8"桌面";Find(reversed,ids[2])->title=u8"文件";Find(reversed,ids[3])->title=u8"新增";
    UseCustomWindows(reversed);
    Check(WindowCount(reversed)==4&&CategoryCount(reversed)==4&&Tabs(reversed,id2).size()==1&&Valid(reversed,key),"classification never depends on title");
    std::string selected=id1;
    Check(EditWindow(restored,op::Remove,id1,"",{},selected)==Change::Changed&&!Find(restored,id1)&&Valid(restored,key),"remove references only");
    auto model=DesktopDefaults();UseCustomWindows(model);selected.clear();
    for(std::size_t i=0;i<MaxCollections;++i){
        char id[64];std::snprintf(id,sizeof(id),"50000000-1111-4222-8333-%012zu",i);
        if(i<MaxWindows)Check(EditWindow(model,op::Create,id,"Window",{},selected)==Change::Changed,"available slots");
        else{
            Check(EditWindow(model,op::Create,id,"Window",{},selected)==Change::Limit,"max independent windows");
            Check(CreateCollection(model,id,"Manual tab")==Change::Changed,"available categories");
            Find(model,id)->parent=selected;
        }
    }
    Check(Encode(model,text)&&Decode(text,restored,key)&&WindowCount(restored)==16&&CategoryCount(restored)==64,"full custom capacity with archived default records");
    Check(CreateCollection(model,id2,"Extra")==Change::Limit,"category limit");
    std::puts("PASS legacy 4-window preservation, archived references, both tab migration directions, same-name categories, 16 windows/64 categories");
}
void Empty(const Json& j){
    Check(j["collections"].empty()&&j["selectedCollectionId"]==""&&j["title"]==""&&j["count"]==0&&
          j["instance"]==0&&j["instances"]==0&&j["collectNew"]==false&&j["enabled"]==false&&j["running"]==false,"empty UI");
}
void Compact(){
    Gdiplus::GdiplusStartupInput input;
    ULONG_PTR token=0;
    Check(Gdiplus::GdiplusStartup(&token,&input,nullptr)==Gdiplus::Ok,"GDI+");
    const auto save=[](const WidgetBitmap& pixels,const wchar_t* filename){
        const CLSID png={0x557cf406,0x1a04,0x11d3,{0x9a,0x73,0x00,0x00,0xf8,0x1e,0xf3,0x2e}};
        Gdiplus::Bitmap bitmap(pixels.width,pixels.height,4*static_cast<INT>(pixels.width),PixelFormat32bppPARGB,
            reinterpret_cast<BYTE*>(const_cast<std::uint32_t*>(pixels.pixels.data())));
        Check(bitmap.Save(filename,&png,nullptr)==Gdiplus::Ok,"save simulated PNG");
    };
    const char* labels[]={u8"AI 助手","DeepSeek","ChatGPT","Reasonix","Reasonix Studio",
         "WorkBuddy","Antigravity","CC Switch","Magpie","Z-Library","MinerU","Visual Studio Code","Obsidian"};
    for(const unsigned dpi:{96u,144u,192u}){
        for(const bool narrow:{false,true}){
            organizer::Collection collection;
            collection.id=id1;collection.title=narrow?u8"日常":"AI";
            collection.iconScale=narrow?90:100;collection.showNames=true;
            const float width=narrow?230.f:330.f,height=405.f;
            const char* daily[]={u8"腾讯QQ",u8"微信",u8"哔哩哔哩",u8"未来文件夹名称示例","Minerado",u8"网易云音乐",u8"下载器","Clash Verge","Microsoft Edge","Lens",u8"抖音"};
            const auto count=narrow?std::size(daily):std::size(labels);
            for(std::size_t i=0;i<count;++i)
                collection.items.push_back({std::to_string(i),"demo",narrow?daily[i]:labels[i],organizer::ItemKind::File,false});
            OrganizerViewState view;
            auto layout=LayoutOrganizer(width,height,collection,view);
            Check(layout.header.height==36&&layout.title.x<=16&&layout.title.y<=10&&layout.search.width==0&&
                  layout.cells.front().bounds.y==36&&layout.cells.front().bounds.height<=87,"compact layout");
            Check(OrganizerSearchPanels(layout,view).empty(),"no search lens");
            Check(HitOrganizer(width,height,collection,width-35,28,view).kind!=OrganizerHit::Kind::Search,"no hidden search click");
            Check(HitOrganizer(width,height,collection,19,17,view).kind==OrganizerHit::Kind::Title,"title rename");
            const auto cell=layout.cells.front().bounds;
            Check(HitOrganizer(width,height,collection,cell.x+12,cell.y+12,view).kind==OrganizerHit::Kind::Item,"icon target");
            view.tabs={L"Alpha",L"Beta",L"Gamma"};view.activeTab=1;
            auto grouped=LayoutOrganizer(width,height,collection,view);
            Check(grouped.tabs[1].width>0&&!grouped.tabs[0].width&&!grouped.tabs[2].width,"only active category");
            Check(HitOrganizer(width,height,collection,18,20,view).index==1,"active title hit");
            view.liftedTab=1;
            Check(LayoutOrganizer(width,height,collection,view).tabs[0].width>0,"deliberate reorder can show categories");
            view={};view.searchOpen=true;
            Check(OrganizerSearchPanels(LayoutOrganizer(width,height,collection,view),view).size()==1,"keyboard search input only");
            view={};
            WidgetCanvas canvas;WidgetBitmap pixels;
            Check(canvas.Begin(width,height,dpi),"simulation screen");
            canvas.Rounded({0,0,width,height},21,0x767987);
            canvas.Rounded({1.5f,1.5f,width-3,height-3},20,0x101219);
            const auto clipped=OrganizerLabel(canvas,L"Microsoft Edge",45);
            Check(canvas.MeasureText(clipped.first,OrganizerLabelSize)<=45.01f&&
                  canvas.MeasureText(clipped.second,OrganizerLabelSize)<=45.01f,"width-limited label");
            for(const auto* name:{L"DeepSeek",L"ChatGPT",L"Reasonix",L"Studio",L"Obsidian",L"Antigravity"}){
                const auto line=OrganizerLabel(canvas,name,43);
                Check(line.second.empty()||line.second.size()>=3,"avoid orphan English tails");
            }
            const auto icon=[](const auto& item){
                WidgetCanvas brush;auto pixels=std::make_shared<WidgetBitmap>();
                const auto index=static_cast<unsigned>(std::stoi(item.id));
                constexpr unsigned colors[]={0x5982d7,0x437f9f,0x338477,0x3e64d4,0xbc8a40,0x4fa378,0x8a7cd4,0xd07750};
                brush.Begin(44,44,144);brush.Rounded({1,1,42,42},11,colors[index%8]);
                brush.Text(std::wstring(1,static_cast<wchar_t>(L'A'+index)),{0,0,44,44},21,0xffffff,1,true,WidgetTextAlign::Center);
                brush.Finish(*pixels);return pixels;
            };
            DrawOrganizer(canvas,width,height,collection,{},icon,view);
            Check(canvas.Finish(pixels),"render preview");
            if(dpi==96)save(pixels,narrow?L"..\\daily.png":L"..\\ai.png");
            if(dpi==192)save(pixels,narrow?L"..\\daily-2x.png":L"..\\ai-2x.png");
        }
    }
    Gdiplus::GdiplusShutdown(token);
    std::puts("PASS compact category title, no persistent search hit or lens, keyboard search, grouped title and reorder, 2-line labels at three DPIs");
}
void Run(){
    Compact();
    using CommandId=ui::PageCommand;
    Files f;
    const auto create=[&](){return session(GetModuleHandleW(nullptr),"test",[](const auto&,bool){},[]{},&f,
        [](auto,auto&){return false;},[](auto,auto&){return false;},true,{},[](auto,auto,auto&){return false;});};
    {
        auto s=create();
        Check(s.Restore()&&!s.Running()&&f.data.empty(),"fresh profile no writes, no windows");Empty(Decode(s.State()));
        s.HandlePage(CommandId::OrganizerEnable);Empty(Decode(s.State()));
        const auto v=Command(s,"create",u8"设计图");
        const auto id=v["selectedCollectionId"].get<std::string>();
        Check(s.Handle(id)&&!s.Handle("default")&&v["collections"].size()==1,"first custom window only");
        Command(s,"hide",id);Check(!s.Running()&&Decode(s.State())["enabled"]==false,"last hidden disables module");
        s.HandlePage(CommandId::OrganizerEnable);Check(s.Handle(id)!=nullptr,"master can restore hidden window");
        Empty(Command(s,"remove",id));Check(!s.Running(),"last removed stops runtime");
        s.Shutdown();
    }
    { auto s=create(); Check(s.Restore()&&!s.Running(),"empty profile stays empty");Empty(Decode(s.State())); }
    const auto initial=Four();std::string old;Check(organizer::Encode(initial,old),"seed old profile");f.data["test"]=old;
    std::string additional;
    {
        auto s=create();Check(s.Restore()&&s.Running()&&!s.Handle("default"),"legacy launch");
        const auto first=Decode(s.State());
        Check(first["collections"].size()==4&&first["instances"]==4&&first["selectedCollectionId"]==id1&&first["collectNew"]==false,"4 custom windows only");
        std::set<HWND> handles;
        std::set<uint32_t> scopes;
        for(std::size_t i=0;i<ids.size();++i){
            const auto current=Command(s,"select",ids[i]);
            Check(current["title"]==titles[i]&&s.Handle(ids[i])&&current["iconScale"]==70+i+1,"titles and styles");
            handles.insert(s.Handle(ids[i]));scopes.insert(s.SelectedGlassScope());
        }
        Check(handles.size()==4&&scopes.size()==4,"four real HWNDs with four independent glass scopes");
        for(const auto& row:first["collections"])Check(row["hostId"]==row["id"]&&row["running"]==true&&row["visible"]==true,"independent custom host");
        Check(!s.AddPaths("default",{}),"archive rejects mutations");
        Command(s,"show","default",false);Command(s,"select",initial.collections[1].id,false);Command(s,"remove","default",false);
        Check(!s.HandleWindowMessage(LR"({"version":1,"scope":"organizerWindows","action":"hide","id":"default","id":"default"})"),"reject duplicate keys");
        Command(s,"create","  ",false);
        const auto c=Command(s,"create",u8"新项目");additional=c["selectedCollectionId"].get<std::string>();
        Check(s.Handle(additional)&&c["collections"].size()==5&&scopes.insert(s.SelectedGlassScope()).second,"new category slot");
        Check(s.HandlePage(CommandId::OrganizerShowNamesOff).has_value(),"appearance");
        Check(s.RenameFromPage({additional,u8"项目"}).has_value(),"rename");
        Check(s.HandlePage(CommandId::OrganizerReset).has_value()&&organizer::Find(s.Snapshot(),additional)->title==u8"项目","reset retains classification");
        Command(s,"hide",additional);Check(!s.Handle(additional)&&s.Handle(id1),"custom hidden");
        Command(s,"select",additional);Check(!s.Handle(additional)&&Decode(s.State())["selectedCollectionId"]==additional,"edit hidden");
        f.fail=true;Command(s,"remove",id1,false);f.fail=false;
        Check(s.Handle(id1)&&organizer::Find(s.Snapshot(),id1),"rollback");
        s.Shutdown();Check(!s.Running(),"shutdown");
    }
    {
        auto s=create();Check(s.Restore()&&!s.Handle("default")&&s.Handle(id1)&&!s.Handle(additional),"restart only visible custom windows");
        Check(organizer::Find(s.Snapshot(),additional)->title==u8"项目","name persisted");
        Command(s,"show",additional);Command(s,"remove",additional);
        s.HandlePage(CommandId::OrganizerDisable);Check(!s.Running(),"master off");
        s.HandlePage(CommandId::OrganizerEnable);Check(s.Handle(id1)&&s.Handle(id2)&&!s.Handle("default"),"re-enable custom only");
        SendMessageW(s.Handle(id1),WM_COMMAND,1,0);
        Check(!s.Handle(id1)&&s.Handle(id2)&&organizer::Find(s.Snapshot(),id1),"native close hides one");
        s.Shutdown();
    }
    auto grouped=Four();organizer::MergeGroup(grouped,id2,id1);
    Check(organizer::Encode(grouped,f.data["test"]),"grouped profile");
    {
        auto s=create();Check(s.Restore()&&s.Handle(id1)&&!s.Handle(id2),"custom grouping preserved");
        Command(s,"detach",id2);Check(s.Handle(id1)&&s.Handle(id2)&&!s.Handle("default"),"detach retained");
        s.Shutdown();
    }
    std::puts("PASS private HWNDs, empty profile, 4 names, appearance, final-window hide/remove, restore, master enable, rollback, manual tabs and detach");
}
}
int main(){
    int status=2;HDESK desk=nullptr;
    std::thread t([&]{
        try{
            Model();
            const std::wstring name=L"OrganizerVerify-"+std::to_wstring(GetCurrentProcessId())+L"-"+std::to_wstring(GetTickCount64());
            desk=CreateDesktopW(name.c_str(),nullptr,nullptr,0,DESKTOP_CREATEWINDOW|DESKTOP_READOBJECTS|DESKTOP_WRITEOBJECTS,nullptr);
            Check(desk&&SetThreadDesktop(desk),"cannot set private desktop");
            BOOL input=TRUE;DWORD length=0;
            const auto cur=GetThreadDesktop(GetCurrentThreadId());wchar_t current[160]{};
            Check(cur&&GetUserObjectInformationW(cur,UOI_IO,&input,sizeof(input),&length)&&!input&&
                GetUserObjectInformationW(cur,UOI_NAME,current,sizeof(current),&length)&&name==current,"refuse interactive desktop");
            Check(SUCCEEDED(OleInitialize(nullptr)),"OLE");Run();OleUninitialize();status=0;
        }catch(const std::exception& ex){std::fprintf(stderr,"FAIL: %s\n",ex.what());}
    });
    t.join();if(desk)CloseDesktop(desk);return status;
}
