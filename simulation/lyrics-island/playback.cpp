// Synthetic geometry, titles and clocks only. No windows are enumerated.
#include <windows.h>
#include <atomic>
#include <cassert>
#include <cstdio>
#include <thread>
namespace {
std::atomic<unsigned> lookups{0};
std::atomic<bool> blocked{false};
BOOL WINAPI EmptyPlaybackWindows(WNDENUMPROC,LPARAM){
    ++lookups;
    while(blocked.load())Sleep(1);
    return TRUE;
}
}
#include "platform/windows/brim_bridge.h"
namespace lume::platform::windows {
std::atomic<int> recordMs{-1};
nlohmann::json FixtureRecord(const nlohmann::json& request){
    const int ms=recordMs.load();
    if(ms<0||request.at("op")!="track")return nlohmann::json::object();
    return {{"pid",82},{"title","Test"},{"artist","Sample"},{"songId","netease:100"},
            {"playing",ms<59500},{"durationMs",302100},{"positionMs",ms}};
}
}
#define InvokeBrim FixtureRecord
#define EnumWindows EmptyPlaybackWindows
#include "apps/shell/netease_local_playback.cpp"
#undef EnumWindows
#undef InvokeBrim
using namespace lume::shell::local_playback;
int main(){
    auto track=ParseTitle(L"  单元测试 - 艺人甲 - 网易云音乐 ");
    assert(track.title==L"单元测试"&&track.artist==L"艺人甲");
    assert(ParseTitle(L"制作 - 版本 - 艺人 | 网易云音乐").title==L"制作 - 版本");
    assert(ParseTitle(L"推荐 - 网易云音乐").title.empty());
    assert(ParseTitle(L"这不是歌名").title.empty());
    assert(ParseTitle(L"播放列表 - 艺人").title.empty());
    assert(ParseTitle(L"甲\n乙 - 作者").title.empty());
    assert(Clock(L" 00:01 ")==1&&Clock(L"1:02:03")==3723&&Clock(L"1:64")==-1);
    assert(Clock(L"25:00:00")==-1&&Clock(L"1:2")==-1&&Clock(L"1:2:00")==-1);
    assert(ParsePair(L"播放进度： 01:23 / 04:56").elapsed==83);
    assert(ParsePair(L"01:23 04:56").total==296);
    assert(!ParsePair(L"00:00 / 00:00").Valid()&&!ParsePair(L"01:23/01:22").Valid());
    assert(!ParsePair(L"定时关闭 01:32/02:42").Valid());
    Anchor anchor{{0,0,1058,752},{461,692,492,725},{562,692,596,725},96};
    assert(anchor.Valid());
    PlayerBar outside;
    outside.Observe({74,680,210,708},UIA_TextControlTypeId,L"甲 - 乙");
    assert(outside.named.title.empty());
    outside.bar=anchor;
    outside.Observe({680,224,780,250},UIA_TextControlTypeId,L"02:03 / 04:05");
    outside.Observe({68,305,258,331},UIA_TextControlTypeId,L"列表项目 - 艺人");
    outside.Observe({704,703,755,718},UIA_SliderControlTypeId,L"03:00 / 04:00");
    assert(!outside.Position().Valid()&&outside.named.title.empty());
    outside.Observe({522,120,541,143},UIA_ButtonControlTypeId,L"暂停");
    assert(!outside.canPause);
    PlayerBar bar;bar.bar=anchor;
    bar.Observe({504,690,545,731},UIA_ButtonControlTypeId,L"暂停");
    bar.Observe({60,690,340,704},UIA_TextControlTypeId,L"测试 - 模拟");
    bar.Observe({270,682,307,696},UIA_TextControlTypeId,L"00:09");
    bar.Observe({311,682,348,696},UIA_TextControlTypeId,L"03:10");
    assert(bar.Position().elapsed==9&&bar.Position().total==190&&bar.canPause&&bar.named.title==L"测试");
    bar.Observe({320,697,357,715},UIA_TextControlTypeId,L"01:10");
    assert(!bar.Position().Valid());
    PlayerBar slider;slider.bar=anchor;
    slider.Observe({5,666,1050,673},UIA_SliderControlTypeId,L"播放进度",L"00:01 / 03:11");
    assert(slider.Position().elapsed==1&&slider.Position().total==191);
    slider.Observe({5,666,1050,673},UIA_SliderControlTypeId,L"00:02 / 03:11");
    assert(!slider.Position().Valid());
    assert(PlayerShape(L"OrpheusBrowserHost",true,160,28));
    assert(!PlayerShape(L"OtherApp",true,160,28)&&!PlayerShape(L"OrpheusBrowserHost",false,160,28));
    assert(SamePlayer(L"X:\\Fake\\CloudMusic.exe",L"x:\\fake\\cloudmusic.exe"));
    assert(!SamePlayer(L"X:\\Fake\\CloudMusic.exe",L"Y:\\fake\\cloudmusic.exe"));
    assert(!SamePlayer(L"X:\\Fake\\Other.exe",L"X:\\Fake\\Other.exe"));
    Anchor repeated{{0,0,1058,752},{},{},96};
    assert(repeated.Set(true,{461,692,492,725},UIA_ButtonControlTypeId));
    assert(!repeated.Set(true,{468,700,484,717},UIA_ImageControlTypeId));
    assert(repeated.Set(false,{568,698,588,721},UIA_ImageControlTypeId));
    assert(repeated.Set(false,{562,692,596,725},UIA_ButtonControlTypeId));
    assert(repeated.Valid()&&repeated.next.left==562);
    PlayerBar menu;menu.bar=repeated;
    menu.Observe({509,690,550,731},UIA_MenuItemControlTypeId,L"pause");
    menu.Observe({516,702,540,720},UIA_ImageControlTypeId,L"play");
    assert(menu.canPause&&!menu.canPlay);
    assert(!repeated.Set(false,{741,692,763,725},UIA_ButtonControlTypeId)&&!repeated.Valid());
    PlayerBar normalized;normalized.bar=anchor;
    const RECT progress{5,666,1050,673};
    normalized.ObserveRange(progress,{25,0,100},L"进度",L"",L"");
    assert(!normalized.Position().Valid());
    normalized.Observe({223,682,340,697},UIA_TextControlTypeId,L"总时长 04:00");
    assert(normalized.Position().Seconds()==60);
    PlayerBar aria;aria.bar=anchor;
    aria.ObserveRange(progress,{31750,0,200000},L"Playback position",L"",L"live=off;valuetext=00:31 / 03:20;foo=bar");
    assert(aria.Position().Seconds()==31.75);
    PlayerBar ms;ms.bar=anchor;
    ms.ObserveRange(progress,{12345,0,230000},L"播放进度（毫秒）",L"",L"");
    assert(ms.Position().Valid()&&ms.Position().elapsed==12&&ms.Position().total==230);
    PlayerBar volume;volume.bar=anchor;
    volume.ObserveRange({710,690,775,704},{66,0,100},L"Volume",L"00:12 / 03:02",L"");
    assert(!volume.Position().Valid());
    Tracker opaque;
    Sample app{122,track};
    auto caption=opaque.Update(app,3000);
    assert(caption&&caption->available&&!caption->positionKnown&&!caption->playing);
    app.audio=Activity::Active;
    assert(opaque.Update(app,3200)->playing&&!opaque.Get(3400)->positionKnown);
    app.audio=Activity::Silent;
    assert(opaque.Update(app,3500)->playing&&!opaque.Update(app,4400)->playing);
    app.audio=Activity::Active;app.canPlay=true;
    assert(!opaque.Update(app,4600)->playing);
    app.canPlay=false;app.time={5,140};
    assert(opaque.Update(app,4800)->positionKnown);
    app.time={};
    assert(opaque.Update(app,5200)->positionKnown&&!opaque.Update(app,5700)->positionKnown);
    app.time={10,140};opaque.Update(app,5900);app.track.title=L"新曲";app.time={};
    assert(!opaque.Update(app,5960)->positionKnown);
    Tracker stalled;
    Sample held{82,track,{50,150},true,false};
    assert(stalled.Update(held,4000)->positionKnown);
    assert(!stalled.Update(held,5800)->positionKnown);
    assert(!stalled.Update(held,6200)->positionKnown);
    held.time.elapsed=51;
    assert(stalled.Update(held,6600)->positionKnown);
    Tracker ticker;
    Sample sample{82,track,{31,201},true,false};
    auto playing=ticker.Update(sample,10000);
    assert(playing&&playing->available&&playing->app=="LumaDesk:caption"&&playing->session&&playing->playing&&playing->positionKnown);
    assert(ticker.Get(10450)->position>31&&ticker.Get(10450)->position<32);
    sample.canPause=false;sample.canPlay=true;
    auto paused=ticker.Update(sample,10460);
    assert(!paused->playing&&ticker.Get(11000)->position==31);
    // BrimDeck events keep running even when the optional UIA bar freezes.
    auto record=*playing;
    record.neteaseSongId="netease:100";
    record.position=41.5;
    record.estimatedPosition=true;
    auto resumed=Combine(paused,record,500);
    assert(resumed&&resumed->playing&&resumed->position==42&&resumed->estimatedPosition);
    auto noBar=Combine({},record,1000);
    assert(noBar&&noBar->available&&noBar->playing&&noBar->position==42.5);
    assert(!Combine({},record,Expiry+1));
    record.playing=false;record.position=59.5;
    auto frozen=Combine({},record,1500);
    assert(frozen&&!frozen->playing&&frozen->position==59.5);
    sample.canPlay=false;sample.time={32,201};
    assert(ticker.Update(sample,11300)->playing);
    assert(!ticker.Update(sample,13200)->playing);
    sample.track.artist=L"另一个人";sample.time={};
    auto idle=ticker.Update(sample,13600);
    assert(idle&&idle->available&&!idle->playing&&!idle->positionKnown&&idle->session==82);
    assert(idle->id!=playing->id&&idle->title==track.title&&idle->artist==sample.track.artist);
    sample.canPlay=true;
    auto switched=ticker.Update(sample,13700);
    assert(switched->id!=playing->id&&!switched->positionKnown&&!switched->playing);
    assert(!ticker.Get(18000));
    assert(!ticker.Update({},19000));
    // Caption and playback-bar samples can straddle a track change.
    const auto handle=reinterpret_cast<HWND>(0x4242u);
    const Track nextTrack{L"示例乙",L"模拟歌手乙"};
    PlayerBar oldBar;oldBar.named=track;
    Sample original{77,track,{35,215},true,false};
    original.window=handle;original.canControl=true;original.liked=1;
    Tracker switching;
    const auto originalMedia=switching.Update(original,10000);
    assert(originalMedia&&originalMedia->canControl&&originalMedia->liked==1);
    Sample during{77,track};during.window=handle;
    ResolveTrack(during,nextTrack,true,&oldBar);
    assert(during.capture==Capture::TitleOnly&&during.track.title==nextTrack.title);
    auto fresh=switching.Update(during,10300);
    assert(fresh&&fresh->id!=originalMedia->id&&fresh->artist==nextTrack.artist);
    assert(!fresh->canControl&&fresh->liked==-1&&!fresh->positionKnown&&!fresh->duration);
    Sample behind{77,nextTrack};behind.window=handle;
    ResolveTrack(behind,nextTrack,true,&oldBar);
    assert(behind.capture==Capture::TitleOnly);
    assert(switching.Update(behind,10500)->title==nextTrack.title);
    PlayerBar aligned;aligned.named=nextTrack;
    Sample ready{77,nextTrack,{1,231},true,false};ready.window=handle;
    ResolveTrack(ready,nextTrack,true,&aligned);
    assert(ready.capture==Capture::Stable);
    assert(switching.Update(ready,10700)->positionKnown);
    Sample mismatch{77,nextTrack};mismatch.window=handle;
    aligned.named.artist=L"同名的另一位歌手";
    ResolveTrack(mismatch,nextTrack,true,&aligned);
    assert(mismatch.capture==Capture::TitleOnly);
    mismatch.audio=Activity::Active;
    auto mismatched=switching.Update(mismatch,11000);
    assert(mismatched&&mismatched->duration==231&&!mismatched->positionKnown);
    Sample minimized{77,nextTrack};minimized.window=handle;
    ResolveTrack(minimized,nextTrack,true,nullptr);
    assert(minimized.capture==Capture::Stable);
    assert(switching.Update(minimized,12000)->duration==231);
    Tracker dropout;
    dropout.Update(original,15000);
    Sample missing{77,track};missing.window=handle;
    ResolveTrack(missing,{},true,&oldBar);
    assert(missing.capture==Capture::Missing);
    auto bridged=dropout.Update(missing,15400);
    assert(bridged&&bridged->id==originalMedia->id&&bridged->duration==215);
    assert(!bridged->canControl&&bridged->liked==-1&&!bridged->positionKnown);
    assert(dropout.Update(original,15640)->canControl);
    Sample blank;blank.pid=77;blank.window=handle;
    ResolveTrack(blank,{},true,nullptr);
    assert(dropout.Update(blank,15900)&&dropout.Update(blank,16400));
    assert(!dropout.Get(15640+TitleGrace)&&!dropout.Update(blank,15640+TitleGrace));
    dropout.Update(original,18000);
    assert(!dropout.Update({},18040)); // Actual process exit.
    dropout.Update(original,19000);
    auto other=blank;other.pid=78;
    assert(!dropout.Update(other,19050));
    dropout.Update(original,20000);
    other=blank;other.window=reinterpret_cast<HWND>(0x4343u);
    assert(!dropout.Update(other,20050));
    dropout.Update(original,21000);
    other=blank;other.track=nextTrack;
    assert(!dropout.Update(other,21050));
    dropout.Update(original,22000);
    assert(dropout.Update(blank,22100));
    auto stopped=original;stopped.canPlay=true;stopped.canPause=false;
    assert(!dropout.Update(stopped,22200)->playing);
    // Only static fixtures below. No Invoke, Toggle, application or meter.
    assert(FavoriteFlag(L"like",-1,{})==-1);
    assert(FavoriteFlag(L"like",1,{})==1&&FavoriteFlag(L"like",0,{})==0);
    assert(FavoriteFlag(L"heart",-1,L"true")==1);
    assert(FavoriteFlag(L"取消喜欢",-1,{})==1);
    assert(FavoriteFlag(L"喜欢这首歌",-1,{})==0);
    assert(FavoriteFlag(L"取消喜欢",0,L"true")==-1);
    assert(FavoriteFlag(L"like_number",1,{})==-1&&FavoriteFlag(L"收藏歌单",1,{})==-1);
    assert(!Supports(*playing,Action::Toggle,playing->session,playing->id));
    assert(!Supports(*playing,Action::ToggleFavorite,playing->session,playing->id));
    playing->canControl=true;playing->liked=0;
    assert(Supports(*playing,Action::Toggle,playing->session,playing->id));
    assert(Supports(*playing,Action::ToggleFavorite,playing->session,playing->id));
    assert(!Supports(*playing,Action::ToggleFavorite,232,playing->id));
    assert(!Supports(*playing,Action::ToggleFavorite,playing->session,"old-id"));
    assert(!Supports(*playing,Action::Settings,playing->session,playing->id));
    Sample actionTarget{82,track,{31,201},true,false};
    actionTarget.window=reinterpret_cast<HWND>(0x188u);
    actionTarget.liked=0;actionTarget.canControl=true;
    Intent intent{Action::ToggleFavorite,82,playing->id,track,actionTarget.window,20000,true,0};
    assert(Current(intent,actionTarget,20100));
    auto unverified=actionTarget;unverified.capture=Capture::TitleOnly;
    assert(!Current(intent,unverified,20100));
    actionTarget.liked=1;assert(!Current(intent,actionTarget,20100));
    actionTarget.liked=0;assert(!Current(intent,actionTarget,21000));
    actionTarget.track.artist=L"新作者";assert(!Current(intent,actionTarget,20100));
    actionTarget.track=track;actionTarget.pid=27;assert(!Current(intent,actionTarget,20100));
    actionTarget.pid=82;intent.action=Action::Toggle;assert(Current(intent,actionTarget,20100));
    actionTarget.canPause=false;actionTarget.canPlay=true;assert(!Current(intent,actionTarget,20100));
    actionTarget.canControl=false;intent.action=Action::Next;assert(!Current(intent,actionTarget,20100));
    blocked=true;
    {
        lume::shell::NeteaseLocalPlayback service;
        for(int i=0;i<10;++i)assert(!service.Snapshot());
        for(int i=0;i<100&&lookups.load()==0;++i)Sleep(10);
        assert(lookups.load()==1);
        // Keep the UIA worker blocked while the log resumes and pauses.
        lume::platform::windows::recordMs=41500;
        OptionalMedia live;
        for(int i=0;i<180&&!(live=service.Snapshot());++i)Sleep(10);
        assert(live&&live->playing&&live->position>=41.5&&live->positionKnown);
        lume::platform::windows::recordMs=59500;
        for(int i=0;i<180;++i){
            live=service.Snapshot();
            if(live&&!live->playing)break;
            Sleep(10);
        }
        assert(live&&!live->playing&&live->position==59.5&&lookups.load()==1);
        lume::platform::windows::recordMs=-1;
        const auto at=GetTickCount64();service.Clear();assert(!service.Snapshot());
        assert(GetTickCount64()-at<100);
        blocked=false;
        for(int i=0;i<100&&lookups.load()<2;++i)Sleep(10);
        assert(lookups.load()==2);
        for(int i=0;i<50;++i)assert(!service.Snapshot());
        Sleep(30);assert(lookups.load()==2);
        service.Clear();
    }
    {
        // While a valid clock is advancing, a fullscreen game should not
        // trigger another UI Automation walk when the old absent delay expires.
        lume::platform::windows::recordMs=42000;
        lume::shell::NeteaseLocalPlayback service;
        const auto first=lookups.load();
        OptionalMedia live;
        for(int i=0;i<100;++i) {
            live=service.Snapshot(true);
            if(live&&live->playing&&lookups.load()>first)break;
            Sleep(10);
        }
        assert(live&&live->playing&&live->positionKnown);
        const auto scans=lookups.load();
        lume::platform::windows::recordMs=44000;
        for(int i=0;i<30;++i){Sleep(100);live=service.Snapshot(true);}
        assert(live&&live->position>=44&&lookups.load()==scans);
        service.Snapshot(false);
        for(int i=0;i<100&&lookups.load()==scans;++i)Sleep(10);
        assert(lookups.load()>scans);
        service.Clear();
    }
    std::puts("PASS: changing title, delayed bar, bounded title gap, paused, process/window change, exit, duration cache, minimized metadata, range/ARIA/clock, no guessed progress, same-image audio, verified favorite and stale intent rejection. Synthetic only.");
}
