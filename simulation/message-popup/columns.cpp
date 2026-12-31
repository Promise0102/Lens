// Memory-only Lens notification renderer. No HWND, desktop, listener,
// clipboard, application launch, network, player, real message or disk storage.
#define LENS_SYNTHETIC_PLAYER_ICON
#include "platform/windows/dynamic_island/island_window.cpp"
#include <filesystem>
#include <iostream>
#include <stdexcept>
#pragma comment(lib,"gdiplus")
namespace lume::platform::windows::player_icon {
Bitmap SyntheticBadge(const std::wstring&){return {};}
}
namespace lume::platform::windows {
IslandBatteries ReadIslandBatteries(){return {};}
}
using namespace lume::platform::windows;
namespace {
using Frame=IslandWindow::Impl;
using namespace notice_columns;
using Path=std::filesystem::path;
void Check(bool condition,const char* why){if(!condition)throw std::runtime_error(why);}
void Save(WidgetBitmap& out,const Path& name){
    const CLSID png{0x557cf406,0x1a04,0x11d3,{0x9a,0x73,0,0,0xf8,0x1e,0xf3,0x2e}};
    Gdiplus::Bitmap image(out.width,out.height,static_cast<INT>(out.width*4),PixelFormat32bppPARGB,
        reinterpret_cast<BYTE*>(out.pixels.data()));
    Check(image.Save(name.c_str(),&png,nullptr)==Gdiplus::Ok,"save fixture");
}
void Test(const Path& output){
    Frame p(GetModuleHandleW(nullptr),{});
    p.sampleRendering=true;p.dpi=192;p.expanded=true;p.page=IslandPage::History;p.view.time=L"15:04";
    p.canvas=std::make_unique<WidgetCanvas>();
    p.tools->clipboardEnabled=false;p.tools->stashEnabled=true;
    auto rows=std::make_shared<Rows>();p.history=rows;
    p.deleteHistoryEntry=[](Id){throw std::runtime_error("unexpected delete");};
    p.openHistoryEntry=[](Id)->bool{throw std::runtime_error("unexpected activation");};
    const auto append=[&](Id id,const char* kind,const wchar_t* sender,const wchar_t* body,const wchar_t* stamp){
        rows->push_back({std::string(kind)=="wechat"?L"微信":std::string(kind)=="qq"?L"QQ":std::string(kind)=="ai"?L"AI 消息":L"待办",
                         sender,body,stamp,false,id,kind});
    };
    append(1,"wechat",L"周末徒步小队",L"明早八点在南门集合，沿湖边走到观景台。\n记得带水和轻便的雨衣，山顶可能有风。",L"2026-12-30 15:04");
    append(2,"qq",L"设计讨论组",L"新的图标方案已上传，欢迎大家试用。",L"2026-12-30 15:01");
    append(3,"wechat",L"林南",L"相机和三脚架我来带。",L"2026-12-30 14:58");
    append(4,"wechat",L"周末徒步小队",L"车站出口在南门右侧，集合位置不变。",L"2026-12-30 14:53");
    append(5,"qq",L"周末徒步小队",L"行程路线已更新。",L"2026-12-30 14:39");
    append(6,"qq",L"设计讨论组",L"可以把新版预览发到群里吗？",L"2026-12-30 14:38");
    append(7,"todo",L"整理出行清单",L"检查雨具和随身物品。",L"2026-12-30 14:30");
    append(8,"wechat",L"收到一条新消息",L"已关闭消息预览",L"2026-12-30 13:15");
    append(9,"wechat",L"收到一条新消息",L"上次会话的正文未保留",L"2026-12-29 21:34");
    const auto now=std::chrono::duration_cast<std::chrono::seconds>(std::chrono::system_clock::now().time_since_epoch()).count();
    for(std::size_t i=0;i<rows->size();++i)(*rows)[i].displayedAt=now-(1+static_cast<long long>(i)*2)*60;
    p.inbox.Update(rows.get());p.inbox.Select(*rows,rows->front());
    Check(p.inbox.Groups(*rows).size()==7,"group by sender and app, excluding privacy notices");
    Check(!p.inbox.Unread(rows->at(3))&&p.inbox.Unread(rows->at(4))&&!p.inbox.Unread(rows->at(8)),"memory read state");
    auto draw=[&](float w,const wchar_t* file){
        constexpr float h=notice_columns::Height;
        p.width.Snap(w);p.height.Snap(h);p.hoverHit=-1;
        auto& c=*p.canvas;Check(c.Begin(w,h,192),"memory canvas");
        c.Rounded({0,0,w,h},26,0x35383e);c.Rounded({.8f,.8f,w-1.6f,h-1.6f},25.3f,0x010204);
        p.HistoryView(w,h,1);p.Navigation(w,1);
        for(const auto& a:p.inbox.actions)Check(a.box.x>=0&&a.box.y>=0&&a.box.x+a.box.width<=w&&a.box.y+a.box.height<=h,"bounded action");
        WidgetBitmap out;Check(c.Finish(out),"pixels");Save(out,output/file);
    };
    draw(760,L"columns.png");
    Check(p.inbox.listLimit>0,"list scroll");
    p.inbox.Scroll(600,40000);Check(p.inbox.listScroll==p.inbox.listLimit,"list end");
    p.inbox.Choose(Kind::QQ,*rows);Check(p.inbox.Groups(*rows).size()==2,"QQ filter");
    draw(760,L"columns-qq.png");
    p.inbox.Choose(Kind::WeChat,*rows);draw(340,L"columns-compact.png");
    p.inbox.Select(*rows,rows->front());draw(340,L"columns-compact-detail.png");
    p.inbox.Select(*rows,rows->at(8));draw(760,L"columns-hidden.png");
    for(const auto& a:p.inbox.actions)Check(a.kind!=Kind::Copy,"no copying hidden text");
    notice_columns::Columns second;second.read=p.inbox.read;
    p.inbox.Choose(Kind::ReadAll,*rows);
    Check(second.Unread(rows->at(4))&&!second.Unread(rows->at(2)),"filtered read state shared across monitors");
    p.inbox.Choose(Kind::All,*rows);
    p.inbox.Choose(Kind::ReadAll,*rows);Check(!p.inbox.HasUnread(*rows),"read all");
    p.inbox.Choose(Kind::Unread,*rows);draw(760,L"columns-empty.png");
    Check(p.inbox.Groups(*rows).empty(),"unread only");
    p.inbox.Choose(Kind::All,*rows);p.inbox.Select(*rows,rows->at(2));
    rows->at(2).body.assign(800,L'测');p.inbox.Update(rows.get());draw(760,L"columns-long.png");
    p.inbox.Scroll(170,90000);Check(p.inbox.detailLimit>0&&p.inbox.detailScroll==p.inbox.detailLimit,"detail end");
    append(10,"ai",L"Codex",L"任务已完成",L"2026-12-30 15:10");
    append(11,"ai",L"Claude",L"等待确认",L"2026-12-30 15:11");
    rows->at(9).app=L"Codex";rows->at(10).app=L"Claude";
    p.inbox.Update(rows.get());p.inbox.Choose(Kind::AI,*rows);
    Check(p.inbox.Groups(*rows).size()==2,"only AI in the AI filter");
    p.inbox.Select(*rows,rows->at(9));draw(760,L"columns-ai.png");
    for(const auto& a:p.inbox.actions)Check(a.kind!=Kind::Open,"AI never opens an unverified app");
    rows->at(9).conversation=L"thread-a";
    rows->at(10).conversation=L"thread-a";
    rows->insert(rows->begin(),{L"AI 消息",L"设置页已更新",L"通知设置已分栏，支持独立设置微信、QQ 和 AI 的条数。\n已通过界面测试。",
        L"2026-12-30 15:12",false,12,"ai",L"thread-a",now-60,L"Codex"});
    p.inbox.Update(rows.get());draw(760,L"columns-session.png");
    auto groups=p.inbox.Groups(*rows);
    Check(p.inbox.selected==12&&groups.size()==2&&groups.front().items.size()==2,"latest selected, stable AI thread per app");
    Check(p.inbox.heights.size()==1&&groups.front().DetailCount()==1,"only latest AI detail");
    p.inbox.Search(L"coDEX  测试");draw(760,L"columns-search.png");
    Check(p.inbox.Groups(*rows).size()==1&&p.inbox.Groups(*rows)[0].items.size()==1,"case insensitive AND across fields");
    p.inbox.Search({});p.inbox.Select(*rows,rows->back());
    const auto previous=*rows;
    rows->front().body=L"补齐的正文。";p.inbox.Update(rows.get(),&previous);
    p.inbox.folded=true;draw(760,L"columns-folded.png");
    Check(p.inbox.selected==12,"refresh selected when replacing a shell alert");
    p.inbox.folded=false;p.inbox.Resize(760,10);draw(760,L"columns-resized.png");
    Check(p.inbox.share==.6f,"clamp resize");
    Columns capacity;Rows many;
    for(int n=0;n<18;++n)for(const auto src:{"wechat","qq","ai"}){
        many.push_back({L"来源",L"项目 "+std::to_wstring(n),L"正文",L"15:04",false,many.size()+1,src});
    }
    many.push_back({L"待办",L"整理材料",L"会议记录",L"15:03",false,56,"todo"});
    for(const auto kind:{Kind::WeChat,Kind::QQ,Kind::AI}){
        capacity.Choose(kind,many);Check(capacity.Groups(many).size()==5,"default five per source");
    }
    capacity.limits={0,10,50};
    capacity.Choose(Kind::WeChat,many);Check(capacity.Groups(many).size()==1,"minimum one");
    capacity.Choose(Kind::QQ,many);Check(capacity.Groups(many).size()==10,"QQ independent");
    capacity.Choose(Kind::AI,many);Check(capacity.Groups(many).size()==15,"upper limit");
    capacity.Choose(Kind::All,many);Check(capacity.Groups(many).size()==55,"all has no extra cap");
    for(const auto source:{"wechat","qq","ai"}){
        rows->clear();p.inbox.Choose(Kind::All,*rows);
        for(int i=0;i<5;++i){
            append(51-i,source,"ai"==std::string(source)?L"Codex":L"项目讨论组",
                i==0?L"最新消息":i==1?L"第二条":i==2?L"第三条":L"更早的消息",L"15:04");
            if(rows->back().icon=="ai")rows->back().app=L"Codex";
        }
        p.inbox.Update(rows.get());
        draw(760,std::string(source)=="ai"?L"columns-latest.png":L"columns-three.png");
        const auto list=p.inbox.Groups(*rows);
        Check(list.size()==1&&list.front().items.size()==5,"detail does not change retention");
        Check(p.inbox.heights.size()==(std::string(source)=="ai"?1u:3u),"one AI or three chat details");
        Check(p.inbox.selected==51,"newest row action target");
        Check(p.inbox.detailLimit==0,"all short details fit without scrolling");
    }
    rows->clear();p.inbox.Choose(Kind::AI,*rows);
    std::set<const WidgetBitmap*> brands;
    for(const auto app:{L"Codex",L"Claude",L"ChatGPT",L"Cursor",L"Gemini"}){
        auto logo=p.notificationIcons.Load("ai",app);
        Check(logo&&logo->width<=256&&logo->height<=256&&brands.insert(logo.get()).second,"unique bounded AI icons");
        Check(p.notificationIcons.Load("ai",app)==logo,"cached icon");
        auto num=static_cast<Id>(rows->size());
        rows->push_back({L"AI 消息",std::wstring(app)+L" · "+(num==1?L"需要你选择":L"任务已完成"),
            num==1?L"请确认导出格式。":L"已完成界面检查，当前没有待处理的问题。",L"15:04",false,20+num,"ai",{},
            now-static_cast<std::int64_t>(num)*120,app});
    }
    Check(!p.notificationIcons.Load("ai",L"")&&!p.notificationIcons.Load("ai",L"Codex.exe")&&
          !p.notificationIcons.Load("ai",L"../qq")&&!p.notificationIcons.Load("ai",L"ChatGPT · 标题"),"no guess from text or path");
    p.inbox.share=Columns::DefaultShare;p.inbox.Update(rows.get());draw(760,L"columns-apps.png");
    p.notice.emplace();p.notice->transient=true;p.notice->coalesceKey="ai";
    p.notice->time=rows->front().title;p.notice->title=rows->front().body;
    p.notice->icon=p.notificationIcons.Load("ai",rows->front().app);
    const auto popup=[&](bool detail,const wchar_t* name){
        auto& c=*p.canvas;
        const float w=detail?404.f:384.f,h=detail?208.f:112.f;
        Check(c.Begin(w,h,192),"popup canvas");c.Rounded({0,0,w,h},26,0x000000);
        if(detail)p.NotificationDetailView(w,h,1);else p.MessageView(w,h,1);
        WidgetBitmap out;Check(c.Finish(out),"popup pixels");Save(out,output/name);
    };
    popup(false,L"columns-popup.png");popup(true,L"columns-popup-detail.png");
    p.notice.reset();
    p.inbox.Update(nullptr);Check(!p.inbox.selected&&p.inbox.read->empty()&&p.inbox.actions.empty(),"purge transient state");
}
}
int wmain(int argc,wchar_t**argv){
    if(argc!=2||FAILED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)))return 2;
    Gdiplus::GdiplusStartupInput input;ULONG_PTR token=0;
    if(Gdiplus::GdiplusStartup(&token,&input,nullptr)!=Gdiplus::Ok)return 3;
    int code=0;try{Test(argv[1]);std::cout<<"PASS: memory-only inbox layout, independent filters, marks, scroll, privacy, 2x and compact.\n";}
    catch(const std::exception& e){std::cerr<<"FAIL: "<<e.what()<<'\n';code=4;}
    Gdiplus::GdiplusShutdown(token);CoUninitialize();return code;
}
