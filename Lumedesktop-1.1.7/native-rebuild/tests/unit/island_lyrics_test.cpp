// Synthetic captions rendered on an isolated, non-input desktop.
#include "platform/windows/dynamic_island/island_window.h"
#include "platform/windows/widget_ui/native_widget_window.h"
#include "platform/windows/dynamic_island/island_hover.h"
#include "platform/windows/dynamic_island/island_tools_data.h"
#include "platform/windows/widget_ui/window_layer_policy.h"
#include <gdiplus.h>
#include <objbase.h>
#include <iostream>
#include <vector>
#include <stdexcept>
#include <thread>

using namespace lume;
using namespace lume::platform::windows;
namespace {
void Check(bool ok,const char* name){if(!ok)throw std::runtime_error(name);}
void ModelChecks(){
    IslandHover hover;
    hover.Move(2);hover.progress=.5f;
    Check(hover(2)==.5f&&hover(-1)==0,"hover fades in without lighting empty space");
    hover.Move(3);hover.progress=.5f;
    Check(hover(2)==.25f&&hover(3)==.5f,"hover interpolates both controls");
    hover.Move(2);
    Check(hover(2)==.25f&&hover(3)==.5f,"rapid reversal resumes from current feedback");
    hover.Move(-1);hover.progress=1;
    Check(hover(2)==0&&hover(3)==0&&hover(-1)==0,"hover leaves without a stale highlight");
    using dynamic_island::TimedWordRanges;
    dynamic_island::LyricCue words{2.,5.,L"测试 片段 A",{{2.,3.,L"测试"},{3.,4.,L"片段"},{4.,5.,L"A"}}};
    const auto edges=TimedWordRanges(words,5.);
    Check(edges.size()==3&&edges[1].begin==3&&edges.back().end==7,"preserve explicit word boundaries and spaces");
    words.words[1].start=2.2;
    Check(TimedWordRanges(words,5.).empty(),"overlap disables highlighting");
    words.words[1].start=3.;words.words.back().text=L"B";
    Check(TimedWordRanges(words,5.).empty(),"different text disables highlighting");
    words.words.clear();
    Check(TimedWordRanges(words,5.).empty(),"line-only cues never extrapolate word times");
    dynamic_island::Model model;
    dynamic_island::Media m;
    m.session=12;m.id="synthetic";m.available=m.playing=true;m.app="test";
    m.lyrics=std::make_shared<const std::vector<dynamic_island::LyricCue>>(
        std::vector<dynamic_island::LyricCue>{{2,0,L"First"},{4,6,L"Second"},{14,16,L"Third"}});
    m.lyricOffsetMs=9000;m.lyricFontSize=22;
    Check(model.Update(m),"new track needs a frame");
    Check(!model.Update(m),"same normalized playback avoids a frame");
    m.artwork="sample cover";
    Check(model.Update(m)&&!model.Update(m),"cover-only change paints once");
    Check(!model.Playback().lyrics&&model.Playback().lyricFontSize==17&&model.Playback().lyricOffsetMs==3000,
          "unknown timing must not invent a clock");
    m.liveLyric=L"Current\ncaption";m.liveLyricNext=L"Next";model.Update(m);
    auto line=CurrentLyric(model.Playback(),0);
    Check(line.live&&line.text==L"Current caption"&&line.next==L"Next","non-timed captions");
    m.liveLyric.clear();m.positionKnown=true;m.lyricOffsetMs=500;m.lyricFontSize=5;
    model.Update(m);
    Check(model.Playback().liveLyricNext.empty()&&model.Playback().lyricFontSize==11,"clear old next line");
    Check(CurrentLyric(model.Playback(),1.4).text.empty(),"no text before first cue");
    line=CurrentLyric(model.Playback(),1.5);
    Check(line.text==L"First"&&line.end==4&&line.next==L"Second","offset and implicit cue end");
    Check(CurrentLyric(model.Playback(),3.5).text==L"Second","exact cue change");
    Check(CurrentLyric(model.Playback(),11).text.empty(),"instrumental gap");
    Check(CurrentLyric(model.Playback(),14).next.empty(),"last cue");
    m.playing=false;model.Update(m);
    Check(CurrentLyric(model.Playback(),2).text==L"First","paused cue");
    m.available=false;model.Update(m);Check(!HasLyrics(model.Playback()),"stopped player");
}
void Save(const IslandWindow& island,const wchar_t* file,bool enabled){
    if(!enabled)return;
    const auto frame=island.Frame();RECT rect{};GetWindowRect(island.Handle(),&rect);
    const int w=rect.right-rect.left,h=rect.bottom-rect.top;
    Check(w>0&&h>0&&static_cast<unsigned>(w)<=frame.width&&static_cast<unsigned>(h)<=frame.height,"frame size");
    const CLSID png{0x557cf406,0x1a04,0x11d3,{0x9a,0x73,0x00,0x00,0xf8,0x1e,0xf3,0x2e}};
    Gdiplus::Bitmap image(w,h,static_cast<INT>(frame.width*4),PixelFormat32bppPARGB,
                          reinterpret_cast<BYTE*>(const_cast<std::uint32_t*>(frame.pixels.data())));
    Check(image.Save(file,&png,nullptr)==Gdiplus::Ok,"save frame");
}
void WidgetRecovery(window_layer::Context& context) {
    for (bool split : {false,true}) {
        unsigned draws=0,starts=0,idles=0;
        std::uint64_t generation=0;
        WidgetWindowPorts ports{};
        ports.glass=false;
        ports.shelf=!split;
        ports.draw=[&](WidgetCanvas& c,float width,float height){
            ++draws;generation=c.SurfaceGeneration();c.Rounded({0,0,width,height},10,0x114488);
        };
        if(split)ports.hitShape=[](float w,float h){return std::vector<WidgetRect>{{0,0,w,h}};};
        ports.contentVisibilityChanged=[&](bool visible){if(visible)++starts;else ++idles;};
        NativeWidgetWindow panel(GetModuleHandleW(nullptr),L"Lens isolated resume",{},std::move(ports));
        auto p=widget::Defaults({});p.enabled=true;p.transparent=true;
        Check(panel.Configure(p)&&panel.Start()&&panel.ContentVisible()&&draws,"start private static widget");
        const auto submitted=draws;
        const auto original=panel.Handle();
        const auto firstSurface=generation;
        context.fullscreen={{-16000,-16000,16000,16000}};
        window_layer::balancedIdle=true;window_layer::Update(context);
        Check(!panel.ContentVisible()&&idles>0,"hidden widget pauses its sampling callback");
        // No timer, data push or explicit Paint() is allowed between hide
        // and restore: the owner must request the first new frame itself.
        context={};window_layer::balancedIdle=false;window_layer::Update(context);
        Check(panel.ContentVisible()&&draws>submitted&&starts>=2,"resume redraws dormant surfaces and re-arms sampling");
        Check(panel.Handle()==original&&firstSurface!=0&&generation==firstSurface,
              "immersive pause reuses the same window and Direct2D surface");

        // A rule may hold the last frame in place without hiding the window.
        // Model and placement updates are legal, but do not paint until release.
        auto& plan=window_layer::renderPlan;
        const auto previous=plan;
        const auto parked=draws;
        plan.active=true;plan.all=true;
        window_layer::Update(context);
        SendMessageW(original,window_layer::ContentVisibilityMessage(),0,0);
        Check(window_layer::RenderPaused(original)&&IsWindowVisible(original)&&!panel.ContentVisible(),
              "visible rule pause holds the last frame");
        p.locked=!p.locked;
        Check(panel.Paint()&&panel.Configure(p)&&panel.Paint()&&draws==parked&&panel.Handle()==original,
              "queued updates and configuration cannot repaint or recreate a paused widget");
        plan=previous;
        window_layer::Update(context);
        SendMessageW(original,window_layer::ContentVisibilityMessage(),0,0);
        Check(panel.ContentVisible()&&draws>parked&&generation==firstSurface&&panel.Handle()==original,
              "one resumed frame consumes pending changes on the retained surface");

        plan.active=true;plan.all=true;
        window_layer::Update(context);
        SendMessageW(original,window_layer::ContentVisibilityMessage(),0,0);
        panel.Stop();
        Check(!panel.Handle()&&!IsWindow(original),"an explicit stop destroys even a paused widget");
        plan=previous;
        window_layer::Update(context);
    }
}
void NativeChecks(bool save){
    window_layer::Context context;
    window_layer::contextReader=[&]{return context;};
    window_layer::Start();
    WidgetRecovery(context);
    IslandWindow island(GetModuleHandleW(nullptr),{});
    const auto tools=std::make_shared<IslandToolsData>();
    tools->clipboardEnabled=tools->stashEnabled=false;island.SetToolsData(tools);
    const RECT screen{0,0,1600,960};
    island.SetMonitor({L"Test display",screen,screen,true});
    widget::Preferences p;p.enabled=true;
    IslandDisplay display;display.autoPopupEnabled=false;
    Check(island.Start(p,display),"start island");
    IslandPresentation view;auto& m=view.media;
    m.session=1;m.id="test-1";m.available=m.playing=true;m.app="LumaDesk:preview";
    m.title=L"灵动岛 · 歌词预览";m.artist=L"本地模拟";
    const auto width=[&](){RECT r{};GetWindowRect(island.Handle(),&r);return r.right-r.left;};
    const auto height=[&](){RECT r{};GetWindowRect(island.Handle(),&r);return r.bottom-r.top;};
    island.Update(view);island.Settle();const int normal=width(),normalHeight=height();
    m.liveLyric=L"当前行 · 正在播放";m.liveLyricNext=L"下一行 · 即将显示";
    island.Update(view);island.Settle();
    Check(width()>normal,"caption lane width");
    Check((GetWindowLongPtrW(island.Handle(),GWL_EXSTYLE)&WS_EX_TOPMOST)!=0,"captions above applications");
    Save(island,L"compact.png",save);
    const int tall=height();
    Check(tall>normalHeight,"captions extend below the clock");
    const auto live=m;
    m.playing=false;island.Update(view);island.Settle();
    // The native player keeps a paused recording actionable for two seconds.
    // Repeated snapshots inside this interval must neither close nor prolong it.
    const auto expirePause = [&]() {
        Sleep(2040);
        island.Update(view);island.Settle();
    };
    Check(height()==tall,"pause preserves the current line during resume grace");
    island.Update(view);island.Settle();
    Check(height()==tall,"poll during grace keeps the caption");
    expirePause();
    Check(height()==normalHeight&&width()==normal,"pause retracts compact captions after grace");
    display.compactTimeEnabled=false;
    Check(island.SetDisplay(display),"disable compact clock");
    island.Settle();
    const int plainWidth=width(),plainHeight=height();
    Check(plainWidth<normal&&plainHeight<normalHeight&&std::abs(plainWidth-4*plainHeight)<5,"paused plain bar");
    const auto paused=island.Frame().pixels;
    island.Update({});island.Settle();
    Check(width()==plainWidth&&height()==plainHeight&&island.Frame().pixels==paused,"empty and paused bars match");
    const LPARAM center=MAKELPARAM(plainWidth/2,plainHeight/2);
    SendMessageW(island.Handle(),WM_LBUTTONDOWN,MK_LBUTTON,center);
    SendMessageW(island.Handle(),WM_LBUTTONUP,0,center);
    island.Settle();Check(island.Expanded(),"plain bar still opens the island");
    island.Expand(false);island.Update(view);island.Settle();
    m.playing=true;island.Update(view);island.Settle();
    const int lineWidth=width();
    Check(lineWidth>normal&&height()<tall,"compact clock off keeps captions in one row");
    m.liveLyric.clear();m.liveLyricNext.clear();island.Update(view);island.Settle();
    Check(width()>plainWidth&&width()<lineWidth&&height()==normalHeight,"song title fits in a shorter row");
    m=live;m.playing=false;island.Update(view);island.Settle();
    expirePause();
    Check(width()==plainWidth&&height()==plainHeight,"pause restores the plain bar");
    display.compactTimeEnabled=true;
    Check(island.SetDisplay(display),"restore compact clock");
    island.Settle();Check(width()==normal&&height()==normalHeight,"clock and face restore together");
    m.playing=true;m.liveLyric.clear();m.liveLyricNext.clear();
    m.positionKnown=true;m.duration=22.;
    m.lyrics=std::make_shared<const std::vector<dynamic_island::LyricCue>>(
        std::vector<dynamic_island::LyricCue>{{3,5,L"同步测试"},{15,19,L"第二段"}});
    island.Update(view);island.Settle();
    Check(height()==normalHeight,"no empty row during intro");
    m.position=4.;island.Update(view);island.Settle();
    Check(height()==tall,"timed caption opens row");
    m.position=10.;island.Update(view);island.Settle();
    Check(height()==normalHeight,"instrumental gap retracts row");
    m.position=4.;island.Update(view);island.Settle();
    Check(height()==tall,"seek restores compact row");

    // An identified player keeps its cover during an intro; unrelated video does not.
    m.lyrics.reset();m.neteaseSongId="synthetic";
    island.Update(view);island.Settle();
    Check(height()==tall,"known track during intro");
    const auto coverPixel=[&](){
        const auto frame=island.Frame();
        const auto x=static_cast<unsigned>(width()/8),y=static_cast<unsigned>(height()/2);
        Check(x<frame.width&&y<frame.height,"compact cover bounds");
        return frame.pixels[static_cast<std::size_t>(y)*frame.width+x];
    };
    const auto fallback=coverPixel();
    m.artwork="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAYAAADED76LAAAAAXNSR0IArs4c6QAAAARnQU1BAACxjwv8YQUAAAAJcEhZcwAAEnQAABJ0Ad5mH3gAAAAiSURBVChThcihEQAACAAh919aOx88GjP7SCihhBJKKKEEDoMXf4GjQpJVAAAAAElFTkSuQmCC";
    island.Update(view);island.Settle();
    Check(coverPixel()!=fallback,"compact cover replaces fallback");
    Save(island,L"cover-intro.png",save);
    m.artwork.clear();island.Update(view);island.Settle();
    Check(coverPixel()==fallback,"expired artwork clears");
    m.playing=false;island.Update(view);island.Settle();
    expirePause();
    Check(height()==normalHeight,"paused identified track retracts");
    m.neteaseSongId.clear();m.app="browser.exe";m.playing=true;
    island.Update(view);island.Settle();
    Check(height()==normalHeight,"no cover strip for unrelated media");

    m.app=live.app;m.id="follow-test";m.duration=35.;
    m.lyrics=std::make_shared<const std::vector<dynamic_island::LyricCue>>(
        std::vector<dynamic_island::LyricCue>{
            {0,10,L"逐字时标高亮测试",{{0,1,L"逐字时标高亮"},{9,10,L"测试"}}},
            {10,20,L"逐行进度高亮测试"},
            {20,30,L"这是一段用于检查超长字幕横向跟随并完整显示最后几个字的本地测试文本"}});
    const auto bright=[&](double pos){
        m.position=pos;island.Update(view);island.Settle();
        const auto frame=island.Frame();
        const auto w=static_cast<unsigned>(width()),h=static_cast<unsigned>(height());
        Check(w<=frame.width&&h<=frame.height,"compact lyric bounds");
        unsigned count=0;
        for(unsigned y=h*59/100;y<h;++y)for(unsigned x=w/4;x<w;++x){
            const auto px=frame.pixels[static_cast<std::size_t>(y)*frame.width+x];
            if(((px>>8)&255u)>180)++count;
        }
        return count;
    };
    const auto afterWord=bright(2.);
    Check(afterWord>0&&bright(8.)==afterWord,"explicit word gap does not use line interpolation");
    Save(island,L"compact-word.png",save);
    BOOL animations=TRUE;
    SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION,0,&animations,0);
    const auto beginning=bright(11.);
    const auto late=bright(19.);
    if(animations)Check(late>beginning&&bright(11.)<late,"line sweep follows playback and seeks");
    bright(20.1);Save(island,L"compact-start.png",save);
    bright(25.);Save(island,L"compact-middle.png",save);
    bright(29.9);Save(island,L"compact-end.png",save);
    m=live;island.Update(view);island.Settle();
    island.Expand(true);island.Settle();Save(island,L"expanded.png",save);
    const auto original=m;
    m.id="timed-test";m.positionKnown=true;m.duration=10;m.lyricFontSize=17;
    m.liveLyric.clear();m.liveLyricNext.clear();m.playing=false;
    m.lyrics=std::make_shared<const std::vector<dynamic_island::LyricCue>>(
        std::vector<dynamic_island::LyricCue>{
            {0,4,L"正在检查逐字显示效果",{{0,.8,L"正在"},{.8,1.6,L"检查"},{1.6,2.4,L"逐字"},{2.4,3.2,L"显示"},{3.2,4,L"效果"}}},
            {4,7,L"下一行将平滑进入"},
            {7,10,L"播放进度已更新"}});
    // Compare the lyric lane only. The elapsed label and progress bar below
    // it must change even for a line that has no per-word timestamps.
    const auto lyricPixels=[&](){
        const auto frame=island.Frame();
        RECT rect{};Check(GetWindowRect(island.Handle(),&rect)!=FALSE,"frame bounds");
        const auto w=static_cast<unsigned>(rect.right-rect.left),h=static_cast<unsigned>(rect.bottom-rect.top);
        Check(w>0&&h>0&&w<=frame.width&&h<=frame.height,"lyric area bounds");
        std::vector<std::uint32_t> pixels;
        for(unsigned y=h*37/236;y<h*150/236;++y){
            const auto* row=frame.pixels.data()+static_cast<std::size_t>(y)*frame.width;
            pixels.insert(pixels.end(),row+w*43/100,row+w);
        }
        return pixels;
    };
    m.position=.4;
    island.Update(view);island.Settle();
    const auto early=lyricPixels();
    m.position=2.25;island.Update(view);island.Settle();
    const auto half=lyricPixels();
    Check(half!=early,"explicit word times change the highlight");
    island.Settle();Check(half==lyricPixels(),"pause freezes the highlight");
    Save(island,L"words.png",save);
    island.Expand(false);island.Settle();Save(island,L"words-compact.png",save);
    island.Expand(true);island.Settle();
    m.position=5.1;island.Update(view);island.Settle();
    const auto whole=lyricPixels();
    const auto beforeSeek=island.Frame().pixels;
    m.position=6.1;island.Update(view);island.Settle();
    Check(beforeSeek!=island.Frame().pixels,"playback progress updates for an untimed line");
    Check(whole==lyricPixels(),"line-only cue does not paint synthetic character progress");
    m.position=.4;island.Update(view);island.Settle();
    Check(early==lyricPixels(),"seeking back restores word highlight immediately");
    m.playing=true;m.position=3.95;island.Update(view);island.Settle();
    m.position=4.05;island.Update(view);island.Settle();
    if(save){
        Sleep(120);island.Settle();Save(island,L"transition.png",true);
        Sleep(495);island.Settle();Save(island,L"settled.png",true);
    }
    m=original;island.Update(view);island.Settle();
    m.playing=false;island.Update(view);island.Settle();
    const auto first=island.Frame().pixels;m.liveLyricNext=L"下一行 · 预览已更新";island.Update(view);island.Settle();
    Check(island.Frame().pixels!=first,"next line refresh");
    m.playing=true;island.Update(view);island.Expand(false);island.Settle();
    display.leftWidget=dynamic_island::CompactWidget::Clock;
    display.rightWidget=dynamic_island::CompactWidget::Weekday;
    Check(island.SetDisplay(display),"side widgets");
    island.Settle();Save(island,L"widgets.png",save);
    const auto savedPlan=window_layer::renderPlan;
    const auto retained=island.Handle();
    // The compact clock/weekday layout is intentionally independent of the
    // current song. Verify pause against a genuinely visible music card.
    island.Expand(true);island.Settle();
    Check(island.Expanded()&&island.Page()==IslandPage::Music,"music card is visible before pausing");
    const auto beforePause=island.Frame().pixels;
    window_layer::renderPlan.active=true;
    window_layer::renderPlan.all=true;
    window_layer::Update(context);
    SendMessageW(retained,window_layer::ContentVisibilityMessage(),0,0);
    m.liveLyric=L"暂停期间的新内容";m.title=L"新曲目";island.Update(view);island.Settle();
    Check(window_layer::RenderPaused(retained)&&!window_layer::Suppressed(retained)&&
          island.Handle()==retained&&IsWindowVisible(retained)&&island.Frame().pixels==beforePause,
          "soft pause retains last frame and HWND without rendering incoming media");
    window_layer::renderPlan=savedPlan;
    window_layer::Update(context);
    SendMessageW(retained,window_layer::ContentVisibilityMessage(),0,0);
    island.Settle();
    Check(island.Expanded()&&island.Handle()==retained&&island.Frame().pixels!=beforePause,
          "island resumes latest media on the same window");
    island.Expand(false);island.Settle();
    window_layer::renderPlan.active=true;window_layer::renderPlan.all=true;
    window_layer::Update(context);
    SendMessageW(retained,window_layer::ContentVisibilityMessage(),0,0);
    const auto mid=MAKELPARAM(width()/2,height()/2);
    SendMessageW(retained,WM_LBUTTONDOWN,MK_LBUTTON,mid);
    SendMessageW(retained,WM_LBUTTONUP,0,mid);
    Check(island.Expanded()&&window_layer::RenderPaused(retained),"an explicit click while paused expands the island");
    window_layer::renderPlan=savedPlan;
    window_layer::Update(context);
    SendMessageW(retained,window_layer::ContentVisibilityMessage(),0,0);
    island.Expand(false);island.Settle();
    context.fullscreen={screen};window_layer::balancedIdle=true;window_layer::Update(context);
    Check(!window_layer::Suppressed(island.Handle()),"ordinary fullscreen");
    m.lyricsFullscreen=false;island.Update(view);island.Settle();
    Check(window_layer::Suppressed(island.Handle()),"fullscreen opt out");
    m.lyricsFullscreen=true;island.Update(view);island.Settle();
    Check(!window_layer::Suppressed(island.Handle()),"fullscreen opt in");
    MSG msg{};
    const auto restack=window_layer::RestackMessage();
    const auto wake=[&]{
        while(PeekMessageW(&msg,island.Handle(),restack,restack,PM_REMOVE)) DispatchMessageW(&msg);
    };
    wake();
    const auto beforeExclusive=island.Frame().pixels;
    context.exclusive=true;window_layer::Update(context);
    Check(window_layer::Suppressed(island.Handle()),"exclusive display mode");
    island.Settle();
    Check(!island.Shown()&&island.Handle()==retained&&island.Frame().pixels==beforeExclusive,
          "fullscreen suppression hides the island but retains its frame");
    context={};window_layer::balancedIdle=false;window_layer::Update(context);
    wake();
    Check(island.Shown()&&IsWindowVisible(island.Handle()),"policy release wakes the island before the next tick");
    island.SetDisplay(display);island.Settle();
    m.id="test-2";m.liveLyric.clear();m.liveLyricNext.clear();island.Update(view);island.Settle();
    Check((GetWindowLongPtrW(island.Handle(),GWL_EXSTYLE)&WS_EX_TOPMOST)==0,"restored original layer");
    island.Stop();window_layer::Stop();window_layer::contextReader={};
}
}
int main(int argc,char** argv){
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    const auto desktop=CreateDesktopW((L"Island-captions-"+std::to_wstring(GetCurrentProcessId())).c_str(),
                                      nullptr,nullptr,0,GENERIC_ALL,nullptr);
    if(!desktop)return 2;
    std::string failure;
    std::thread thread([&]{
        try{
            Check(SetThreadDesktop(desktop)!=FALSE,"isolated test desktop");
            BOOL input=TRUE;DWORD len=0;
            Check(GetUserObjectInformationW(desktop,UOI_IO,&input,sizeof(input),&len)&&!input,"must be a non-input desktop");
            Check(SUCCEEDED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)),"COM");
            Gdiplus::GdiplusStartupInput startup;ULONG_PTR token=0;
            Check(Gdiplus::GdiplusStartup(&token,&startup,nullptr)==Gdiplus::Ok,"GDI+");
            ModelChecks();NativeChecks(argc==2&&std::string_view(argv[1])=="--save");
            Gdiplus::GdiplusShutdown(token);CoUninitialize();
        }catch(const std::exception& e){failure=e.what();}
    });
    thread.join();CloseDesktop(desktop);
    if(!failure.empty()){std::cerr<<failure<<'\n';return 1;}
    std::cout<<"PASS: timelines, live captions, compact and expanded island, dual widgets, fullscreen and track change.\n";
}
