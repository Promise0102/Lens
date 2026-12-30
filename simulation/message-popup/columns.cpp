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
        rows->push_back({std::string(kind)=="wechat"?L"微信":std::string(kind)=="qq"?L"QQ":L"待办",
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
    draw(720,L"columns.png");
    Check(p.inbox.listLimit>0,"list scroll");
    p.inbox.Scroll(600,40000);Check(p.inbox.listScroll==p.inbox.listLimit,"list end");
    p.inbox.Choose(Kind::QQ,*rows);Check(p.inbox.Groups(*rows).size()==2,"QQ filter");
    draw(720,L"columns-qq.png");
    p.inbox.Choose(Kind::WeChat,*rows);draw(340,L"columns-compact.png");
    p.inbox.Select(*rows,rows->front());draw(340,L"columns-compact-detail.png");
    p.inbox.Select(*rows,rows->at(8));draw(720,L"columns-hidden.png");
    for(const auto& a:p.inbox.actions)Check(a.kind!=Kind::Copy,"no copying hidden text");
    notice_columns::Columns second;second.read=p.inbox.read;
    p.inbox.Choose(Kind::ReadAll,*rows);
    Check(second.Unread(rows->at(1))&&!second.Unread(rows->at(2)),"filtered read state shared across monitors");
    p.inbox.Choose(Kind::All,*rows);
    p.inbox.Choose(Kind::ReadAll,*rows);Check(!p.inbox.HasUnread(*rows),"read all");
    p.inbox.Choose(Kind::Unread,*rows);draw(720,L"columns-empty.png");
    Check(p.inbox.Groups(*rows).empty(),"unread only");
    p.inbox.Choose(Kind::All,*rows);p.inbox.Select(*rows,rows->at(2));
    rows->at(2).body.assign(800,L'测');p.inbox.Update(rows.get());draw(720,L"columns-long.png");
    p.inbox.Scroll(170,90000);Check(p.inbox.detailLimit>0&&p.inbox.detailScroll==p.inbox.detailLimit,"detail end");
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
