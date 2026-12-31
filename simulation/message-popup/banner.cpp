// Disposable simulated notifications on a private non-input desktop.
// This process neither starts Lens nor subscribes to Windows notifications.
// No playback, clipboard, files, remote account, network or chat inputs.
#include "platform/windows/dynamic_island/island_window.h"
#include "platform/windows/dynamic_island/island_tools_data.h"
#include "platform/windows/dynamic_island/notification_icon.h"
#include "platform/windows/dynamic_island/notice_columns.h"
#include "platform/windows/dynamic_island/reset_radar.h"
#include "platform/windows/widget_ui/window_layer_policy.h"
#include <objbase.h>
#include <gdiplus.h>
#include <algorithm>
#include <chrono>
#include <cmath>
#include <filesystem>
#include <iostream>
#include <stdexcept>
#include <thread>
#include <utility>
#pragma comment(lib,"gdiplus")
using namespace lume;
using namespace lume::platform::windows;
namespace {
using Path=std::filesystem::path;
void Check(bool condition,const char* what){if(!condition)throw std::runtime_error(what);}
struct TestEnvironment {
    radar::Snapshot sample{};
    TestEnvironment(){
        radar::SetTestSnapshot(&sample);
        window_layer::contextReader=[](){return window_layer::Context{};};
        window_layer::Start();
    }
    ~TestEnvironment(){
        window_layer::Stop();window_layer::contextReader={};radar::SetTestSnapshot(nullptr);
    }
};
struct Harness {
    const Path& folder;
    unsigned activated=0,shown=0,presented=0,withdrawn=0,deleted=0,historyOpens=0;
    IslandWindow island{GetModuleHandleW(nullptr),{},[]{return true;}};
    explicit Harness(const Path& dest):folder(dest){
        auto tools=std::make_shared<IslandToolsData>();
        tools->clipboardEnabled=false;tools->stashEnabled=false;
        island.SetToolsData(tools);
        const RECT screen{0,0,1600,960};
        island.SetMonitor({L"Test monitor",screen,screen,true});
        widget::Preferences prefs;prefs.enabled=true;
        IslandDisplay display;display.size=IslandSize::Standard;
        display.autoPopupEnabled=false;display.autoHide=false;display.material=IslandMaterial::None;
        Check(island.Start(prefs,display),"create simulated island");
        island.Update({});island.Settle();
        Check(island.Shown()&&!island.Expanded(),"idle island");
    }
    HWND Window() const {return island.Handle();}
    int Pixel(float value)const{
        const auto dpi=std::lround(static_cast<float>(GetDpiForWindow(Window()))*1.2f);
        return static_cast<int>(std::lround(value*static_cast<float>(dpi)/96.f));
    }
    SIZE Dimensions()const{
        RECT r{};Check(GetWindowRect(Window(),&r)!=FALSE,"read island dimensions");
        return {r.right-r.left,r.bottom-r.top};
    }
    void Click(float x,float y){
        const auto pos=MAKELPARAM(Pixel(x),Pixel(y));
        SendMessageW(Window(),WM_LBUTTONDOWN,MK_LBUTTON,pos);
        SendMessageW(Window(),WM_LBUTTONUP,0,pos);
        island.Settle();
    }
    void Wheel(int delta){
        POINT p{Pixel(175),Pixel(125)};
        Check(ClientToScreen(Window(),&p)!=FALSE,"screen coordinates");
        SendMessageW(Window(),WM_MOUSEWHEEL,MAKEWPARAM(0,static_cast<WORD>(delta)),MAKELPARAM(p.x,p.y));
        island.Settle();
    }
    void SettleText(){
        island.Settle();
        std::this_thread::sleep_for(std::chrono::milliseconds(450));
        island.Settle();
    }
    void Save(const wchar_t* name)const{
        const auto frame=island.Frame();
        const auto size=Dimensions();
        const auto w=size.cx,h=size.cy;
        Check(w>0&&h>0&&static_cast<unsigned>(w)<=frame.width&&static_cast<unsigned>(h)<=frame.height,
              "frame crop");
        Check(frame.pixels.size()>=static_cast<std::size_t>(frame.width)*frame.height,"pixel count");
        const CLSID encoder{0x557cf406,0x1a04,0x11d3,{0x9a,0x73,0x00,0x00,0xf8,0x1e,0xf3,0x2e}};
        Gdiplus::Bitmap image(w,h,static_cast<INT>(frame.width*4),PixelFormat32bppPARGB,
            reinterpret_cast<BYTE*>(const_cast<std::uint32_t*>(frame.pixels.data())));
        Check(image.Save((folder/name).c_str(),&encoder,nullptr)==Gdiplus::Ok,"write local image");
    }
    IslandNotification Message(std::string id,const std::wstring& body){
        IslandNotification value;
        value.id=std::move(id);value.title=L"周末徒步小队";value.body=body;
        value.icon="wechat";value.coalesceKey="wechat";
        value.activate=[this]{++activated;};
        value.shown=[this]{++shown;};
        value.presented=[this](bool show){if(show)++presented;else ++withdrawn;};
        return value;
    }
    void FinishExit(){
        std::this_thread::sleep_for(std::chrono::milliseconds(215));
        SendMessageW(Window(),WM_TIMER,17,0);
        island.Settle();
    }
    void ExpectClosed(){
        Check(!island.Expanded()&&Dimensions().cy<Pixel(92),"notice has collapsed");
        Check(withdrawn==presented,"presentation released");
    }
    void Verify(){
        NotificationIconCache icons;
        Check(static_cast<bool>(icons.Load("wechat")),"local or fallback WeChat icon");
        const std::wstring brief=L"明天早上八点在南门集合，沿湖边走到观景台。\n记得带水和轻便的雨衣，山顶可能有风。";
        const auto first=Message("test:1",brief);
        Check(island.ShowNotification(first),"present test message");
        SettleText();Save(L"banner.png");
        const auto banner=Dimensions();
        std::cout<<"Banner size "<<banner.cx<<" x "<<banner.cy<<" pixels, expected "<<Pixel(384)<<" x "<<Pixel(112)<<".\n";
        Check(!island.Expanded()&&std::abs(banner.cx-Pixel(384))<=2&&std::abs(banner.cy-Pixel(112))<=2,
            "mobile banner dimensions");
        Check(shown==1&&presented==1&&!activated,"one visible silent banner");
        Click(192,58);
        Check(island.Expanded()&&!activated&&Dimensions().cy>banner.cy,"body opens details without app activation");
        SettleText();Save(L"detail.png");
        const auto detail=Dimensions();
        const float detailWidth=static_cast<float>(detail.cx)*100.f/static_cast<float>(Pixel(100));
        Click(detailWidth-29,31);ExpectClosed();
        Check(!activated,"close is not activation");
        Check(island.ShowNotification(Message("test:2",brief)),"second message");
        SettleText();Click(34,33);
        Check(activated==1,"app icon activates exactly once");ExpectClosed();
        const std::wstring longBody=brief+
            L"\n\n行程安排\n08:00　南门集合，确认人数。\n08:20　沿湖边小路出发。\n"
            L"09:00　到白桦林，短暂停留拍照。\n10:30　抵达观景台，在木栈道入口休整。\n"
            L"11:00　沿原路返回，经过桥边时注意路面湿滑。\n12:00　在湖边小屋集合用餐。\n\n"
            L"如果天气转雨，就改走南侧较短的路线。沿途留意路标，路过分岔口时记得等一下后面的队友。"
            L"\n\n这是最后一行模拟消息。";
        const auto rich=Message("test:3",longBody);
        Check(island.ShowNotification(rich),"long message");
        SettleText();Save(L"banner-long.png");Click(192,58);
        Check(island.Expanded()&&activated==1,"long details open");
        SettleText();Save(L"detail-long.png");
        SendMessageW(Window(),WM_TIMER,7,0);island.Settle();
        Check(island.Expanded(),"a pending deadline must not interrupt reading");
        const auto head=island.Frame();
        Wheel(-WHEEL_DELTA);
        Check(island.Expanded()&&island.Frame().pixels!=head.pixels,"detail scroll down");
        Wheel(-20*WHEEL_DELTA);Save(L"detail-bottom.png");
        const auto tail=island.Frame();
        Wheel(-WHEEL_DELTA);
        Check(island.Frame().pixels==tail.pixels,"detail scroll clamped at end");
        Wheel(20*WHEEL_DELTA);
        Check(island.Frame().pixels==head.pixels,"detail scroll returns to beginning");
        Click(detailWidth-29,31);ExpectClosed();
        Check(activated==1,"detail controls are local");
        auto timeout=Message("test:4",brief);
        const auto started=GetTickCount64();
        Check(island.ShowNotification(timeout),"timeout message");
        island.Settle();
        SendMessageW(Window(),WM_MOUSEMOVE,0,MAKELPARAM(Pixel(110),Pixel(58)));
        std::this_thread::sleep_for(std::chrono::milliseconds(2650));
        MSG early{};
        for(unsigned i=0;i<20&&PeekMessageW(&early,Window(),WM_TIMER,WM_TIMER,PM_REMOVE);++i)
            Check(early.wParam!=7,"message must stay up until the three-second timeout");
        while(GetTickCount64()-started<3075)Sleep(5);
        // Dispatch only the real timer belonging to the test island.
        MSG timer{};bool expired=false;
        for(unsigned round=0;round<24&&!expired;++round){
            if(PeekMessageW(&timer,Window(),WM_TIMER,WM_TIMER,PM_REMOVE)){
                if(timer.wParam==7){DispatchMessageW(&timer);expired=true;}
            }else Sleep(10);
        }
        Check(expired,"three-second expiry timer delivered while hovering");
        FinishExit();ExpectClosed();
        Check(activated==1&&shown==4,"timeout is silent");
        Check(island.ShowNotification(Message("test:5",brief)),"explicit dismiss message");
        SettleText();Click(360,23);FinishExit();ExpectClosed();
        Check(activated==1&&shown==5,"close button is silent");
        IslandNotification ai{"codex-local:demo",L"Codex",L"需要你选择，请在 Codex 中查看",{},"ai","ai"};
        ai.app=L"Codex";
        Check(island.ShowNotification(ai),"AI task popup");
        SettleText();Save(L"banner-ai.png");
        Check(Dimensions().cy==banner.cy,"same layout for AI and chat messages");
        island.ClearMessageNotifications(false,false,true);island.Settle();ExpectClosed();
        auto history=std::make_shared<std::vector<IslandHistoryEntry>>();
        const auto add=[&](std::uint64_t id,std::string app,const wchar_t* title,const std::wstring& body,const wchar_t* time){
            IslandHistoryEntry row;row.source=app=="qq"?L"QQ":app=="wechat"?L"微信":L"待办";
            row.icon=std::move(app);row.id=id;row.title=title;row.time=time;row.body=body;
            history->push_back(std::move(row));
        };
        add(201,"wechat",L"周末徒步小队",brief,L"2026-12-30 15:04");
        add(202,"qq",L"项目讨论组",L"初稿已经整理好，请大家看看。",L"2026-12-30 15:02");
        add(203,"wechat",L"周末徒步小队",L"车站出口在南门右侧，集合地点不变。",L"2026-12-30 14:59");
        add(204,"wechat",L"林南",longBody,L"2026-12-30 14:56");
        add(205,"qq",L"项目讨论组",L"我先整理一下上次记录。",L"2026-12-30 14:51");
        add(206,"qq",L"周末徒步小队",L"蓝色标识是这次的队旗。",L"2026-12-30 14:43");
        add(207,"todo",L"出行准备",L"确认集合地点",L"2026-12-30 14:39");
        add(208,"wechat",L"收到一条新消息",L"已关闭消息预览",L"2026-12-30 13:43");
        add(209,"wechat",L"收到一条新消息",L"上次会话的正文未保留",L"2026-12-29 20:43");
        add(210,"wechat",L"收到一条新消息",L"应用未提供消息正文",L"2026-12-29 19:41");
        notice_columns::Columns columns;
        Check(columns.Groups(*history).size()==8,"group by app and sender, never group generic private rows");
        Check(columns.HasUnread(*history)&&!columns.Unread(history->at(8)),"prior rows start read");
        Check(!notice_columns::HasText(history->at(7))&&!notice_columns::HasText(history->at(8))&&
              !notice_columns::HasText(history->at(9)),"hidden and missing bodies cannot be copied");
        columns.Select(*history,history->at(0));
        Check(!columns.Unread(history->at(2))&&columns.Unread(history->at(5)),"mark just the current conversation");
        columns.Choose(notice_columns::Kind::QQ,*history);
        Check(columns.Groups(*history).size()==2,"QQ scope");
        columns.Choose(notice_columns::Kind::ReadAll,*history);
        Check(columns.HasUnread(*history),"read all is scoped to the selected app");
        columns.Choose(notice_columns::Kind::All,*history);
        columns.Choose(notice_columns::Kind::ReadAll,*history);
        Check(!columns.HasUnread(*history),"read all");
        const auto read=std::make_shared<std::set<std::uint64_t>>();
        island.SetHistorySource(history,[this](std::uint64_t id){if(id==201)++historyOpens;return true;},
            [this](std::uint64_t id){if(id==201)++deleted;},read);
        island.Expand(true);island.Settle();
        Click(54,14);Check(island.Page()==IslandPage::History,"history tab");
        constexpr float width=notice_columns::Width,height=notice_columns::Height;
        const auto panel=Dimensions();
        Check(std::abs(panel.cx-Pixel(width))<3&&std::abs(panel.cy-Pixel(height))<3,"two-column view dimensions");
        constexpr float rowX=width-175,firstRow=99,footer=height-31;
        Click(rowX,firstRow);Check(island.Page()==IslandPage::History&&island.Expanded(),"history keeps inline details");
        Check(read->count(201)&&read->count(203)&&!read->count(202),"grouped WeChat conversation selected");
        SettleText();Save(L"history-detail.png");const auto list=island.Frame();
        Click(rowX,firstRow+2*notice_columns::RowStep);SettleText();Save(L"history-long.png");
        Check(read->count(204)&&!read->count(202),"long WeChat conversation selected");
        const auto view=island.Frame();Check(view.pixels!=list.pixels,"history detail opened");
        Wheel(-WHEEL_DELTA);
        Check(island.Frame().pixels!=view.pixels,"long history scrolls");
        Wheel(20*WHEEL_DELTA);
        Click(width-132,18);SettleText();Save(L"history-qq.png");
        Check(read->count(202)&&read->count(205)&&!read->count(206),"QQ filter selects only its first conversation");
        Check(island.Page()==IslandPage::History&&!deleted&&activated==1,"filter does not activate apps");
        Check(historyOpens==0,"reading history must not open a real app");
        Click(width-218,18);Click(rowX,firstRow);
        Click(36,footer);Check(deleted==1&&historyOpens==0,"delete invokes only the matching simulated action");
        Click(391,footer);Check(historyOpens==1&&!island.Expanded(),"explicit simulated app activation once");
        island.Expand(false);island.Settle();ExpectClosed();
        island.Stop();
    }
};
void Verify(const Path& out){
    TestEnvironment environment;
    Harness test(out);test.Verify();
}
}
int wmain(int argc,wchar_t** argv){
    if(argc!=2)return 2;
    const auto dir=Path(argv[1]);
    if(!dir.is_absolute()||dir.filename()!=L"message-popup"||!std::filesystem::is_directory(dir))return 3;
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    const auto name=L"Lens-TestBanner-"+std::to_wstring(GetCurrentProcessId())+L"-"+std::to_wstring(GetTickCount64());
    const auto desktop=CreateDesktopW(name.c_str(),nullptr,nullptr,0,GENERIC_ALL,nullptr);
    if(!desktop)return 4;
    std::string failure;
    std::thread thread([&]{
        try {
            Check(SetThreadDesktop(desktop)!=FALSE,"set private desktop");
            BOOL input=TRUE;DWORD bytes=0;
            Check(GetUserObjectInformationW(GetThreadDesktop(GetCurrentThreadId()),UOI_IO,&input,sizeof(input),&bytes)&&!input,
                "refuse input desktop");
            Check(SUCCEEDED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)),"COM");
            Gdiplus::GdiplusStartupInput startup;ULONG_PTR token=0;
            Check(Gdiplus::GdiplusStartup(&token,&startup,nullptr)==Gdiplus::Ok,"GDI+");
            Verify(dir);
            Gdiplus::GdiplusShutdown(token);CoUninitialize();
        } catch(const std::exception& e){failure=e.what();}
    });
    thread.join();CloseDesktop(desktop);
    if(!failure.empty()){std::cerr<<"FAIL: "<<failure<<'\n';return 1;}
    std::cout<<"PASS: private synthetic WeChat banner, body, icon, detail, scroll limits, close, expiry and history.\n";
    return 0;
}
