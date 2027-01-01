// The fixture uses the native drawing methods only. It never calls Start,
// Update, Preview or any desktop/monitor, media, Shell or network service.
#define LENS_SYNTHETIC_PLAYER_ICON
#include "platform/windows/dynamic_island/album_palette.h"
#include "platform/windows/dynamic_island/island_window.cpp"
#include <filesystem>
#include <iostream>
#include <stdexcept>
#include <thread>
#include <type_traits>
#pragma comment(lib,"gdiplus")

namespace lume::platform::windows::player_icon {
Bitmap SyntheticBadge(const std::wstring&){
    // Original geometric placeholder. Never read or launch an installed player.
    auto b=std::make_shared<WidgetBitmap>();b->width=b->height=80;
    b->pixels.assign(80*80,0);
    for(int y=0;y<80;++y)for(int x=0;x<80;++x){
        const auto dx=x-40,dy=y-40;
        auto& pixel=b->pixels[static_cast<std::size_t>(y)*80+x];
        if(dx*dx+dy*dy<39*39)pixel=(x>=30&&x<55&&std::abs(dy)<(56-x)*.7)?0xffffffffu:0xffed3555u;
    }
    return b;
}
}

using namespace lume;
using namespace lume::platform::windows;
namespace {
using Frame=IslandWindow::Impl;
void Require(bool ok,const char* why){if(!ok)throw std::runtime_error(why);}
std::shared_ptr<const WidgetBitmap> Art(){
    // Synthetic geometric sleeve. The only source is an in-memory test canvas.
    WidgetCanvas paint;Require(paint.Begin(156,156,96),"art canvas");
    paint.Rounded({0,0,156,156},0,0x361c52);
    paint.Ellipse({-42,-55,210,198},0x85449d);
    paint.Ellipse({4,-21,156,149},0xe377b9);
    paint.Ellipse({27,5,104,104},0xffcbdd);
    paint.Ellipse({43,21,72,72},0xc04992);
    paint.Ellipse({53,31,52,52},0xf39acb);
    for(int i=0;i<9;++i){
        const float y=static_cast<float>(i)*7;
        paint.Polygon({0,70+y,46,97+y,101,68+y,156,89+y,156,156,0,156},
            i%2?0x493064:0x743878,.76f);
    }
    paint.Text(L"01 / DEMO",{11,126,130,20},10,0xffffff,.86f,WidgetTextWeight::Semibold);
    auto b=std::make_shared<WidgetBitmap>();Require(paint.Finish(*b),"geometric sleeve");return b;
}
dynamic_island::LyricCues Cues(){
    using C=dynamic_island::LyricCue;
    return std::make_shared<const std::vector<C>>(std::vector<C>{
        {16,20,L"第一行用来检查边缘淡出"},
        {20,24,L"上一行已经播放"},
        {24,28,L"当前行正在逐字高亮",{{24,25,L"当前行"},{25,26,L"正在"},{26,27,L"逐字"},{27,28,L"高亮"}}},
        {28,32,L"下一行将平滑升起"},
        {32,36,L"下方文字逐渐淡出"}});
}
void Save(const WidgetBitmap& pixels,const std::filesystem::path& file){
    const CLSID png{0x557cf406,0x1a04,0x11d3,{0x9a,0x73,0x00,0x00,0xf8,0x1e,0xf3,0x2e}};
    Gdiplus::Bitmap image(pixels.width,pixels.height,static_cast<INT>(pixels.width*4),PixelFormat32bppPARGB,
        reinterpret_cast<BYTE*>(const_cast<std::uint32_t*>(pixels.pixels.data())));
    Require(image.Save(file.c_str(),&png,nullptr)==Gdiplus::Ok,"PNG preview");
}
enum class Layout { Expanded, SingleLine, ClockAndCaption };
WidgetBitmap Render(float width,unsigned dpi,bool timed,bool hasCover,bool english=false,Layout layout=Layout::Expanded){
    constexpr float height=236;
    Frame p(GetModuleHandleW(nullptr),{});
    p.canvas=std::make_unique<WidgetCanvas>();
    p.sampleRendering=true;p.dpi=dpi;p.previewScale.Snap(1.f);p.display.size=IslandSize::Standard;
    p.expanded=true;p.visible=false;p.page=IslandPage::Music;
    p.pageFade.Snap(1);p.tuck.Snap(0);p.shape.Snap(0);p.presence.Snap(1);
    p.width.Snap(width);p.height.Snap(height);
    p.view.english=english;p.view.time=L"10:26";
    p.history=std::make_shared<const std::vector<IslandHistoryEntry>>();
    p.tools->clipboardEnabled=false;p.tools->stashEnabled=true;
    auto& m=p.view.media;
    m.id="fixture";m.session=71;m.available=true;m.playing=timed;m.app=timed?"cloudmusic.exe":"LumaDesk:caption";
    m.title=english?L"Playback layout preview":L"播放界面预览";
    m.artist=english?L"Sample artist":L"示例歌手";
    m.positionKnown=timed;m.position=timed?26.1:0;m.duration=timed?178.:0;
    m.canPrevious=m.canNext=m.canToggle=m.canControl=timed;
    m.canSeek=m.canRepeat=timed;m.repeatMode=2;m.liked=timed?1:-1;
    p.seekHandler=[](const dynamic_island::Media&,double){throw std::runtime_error("draw must not send playback commands");};
    if(timed)m.lyrics=Cues();else if(hasCover)m.untimedPreview=Cues();
    else m.localLyricsMissing=true;
    m.lyricFontSize=15;
    if(hasCover)p.cover=Art();
    p.accent=AlbumAccent(p.cover);
    const auto r=(p.accent>>16)&255,g=(p.accent>>8)&255,b=p.accent&255;
    if(hasCover)Require(r>g&&b>g,"accent follows the synthetic pink sleeve");
    // This token is never passed to Windows. The macro replaces the icon
    // reader and prevents PostMessage; only synthetic pixels are returned.
    p.playerIcon.Select(reinterpret_cast<HWND>(static_cast<UINT_PTR>(1)),0,m.app);
    for(int i=0;i<250&&!p.playerIcon.Complete();++i)std::this_thread::sleep_for(std::chrono::milliseconds(2));
    Require(p.playerIcon.Image()!=nullptr,"synthetic player icon");
    p.mediaAt=GetTickCount64();p.animationChecked=p.mediaAt;p.lyricMotion=false;
    if(layout!=Layout::Expanded){
        const bool clock=layout==Layout::ClockAndCaption;
        const float h=clock?64.f:36.f;
        p.expanded=false;p.height.Snap(h);
        if(!clock)p.display.compactTimeEnabled=false;
        p.compactLyricRow=clock;
        Require(p.display.compactTimeEnabled==clock&&p.SingleLine()!=clock&&p.ShowingRow()==clock,
                "clock setting selects one or two rows");
        Require(p.canvas->Begin(width,h,dpi),"compact canvas");
        p.canvas->Rounded({0,0,width,h},h/2,0x000000);
        p.Compact(width,h,1.f);
        Require(!p.lyricText.empty(),"compact media uses the timed synthetic caption");
        WidgetBitmap out;
        Require(p.canvas->Finish(out),"compact finish");
        return out;
    }
    Require(p.canvas->Begin(width,height,dpi),"music canvas");
    Require(p.MusicHit(width-23,14,width)==Frame::MusicSettings,"header settings hit");
    Require(p.MusicHit(width/2,164,width)==(timed?Frame::MusicSeek:299),"seek limited to measured timeline");
    for(int id:{1,2,3,Frame::MusicRepeat,Frame::MusicLike}){
        Require(p.MusicHit(Frame::MusicX(width,id),205,width)==(timed?id:299),"transport hit area and enabled state");
    }
    if(timed){
        const auto old=m.app;
        m.estimatedPosition=true;
        Require(!p.MusicEnabled(Frame::MusicSeek),"no seek for an unrelated estimated clock");
        m.app="LumaDesk:caption";
        Require(!p.MusicEnabled(Frame::MusicSeek),"unknown recording must not seek");
        m.neteaseSongId="netease:100";
        Require(p.MusicHit(width/2,164,width)==Frame::MusicSeek,"Orpheus accepts log-backed seek");
        for(int id:{1,2,3})Require(p.MusicHit(Frame::MusicX(width,id),205,width)==id,"Orpheus transport hit");
        p.scrubUntil=GetTickCount64()+1500;
        Require(p.ShowScrub(),"retain seek feedback before the player acknowledges");
        p.scrubUntil=0;m.app=old;m.estimatedPosition=false;m.neteaseSongId.clear();
    }
    p.canvas->Rounded({0,0,width,height},30,0x333438);
    p.canvas->Rounded({.8f,.8f,width-1.6f,height-1.6f},29.2f,0x000000);
    p.DrawMusicPage(width,1.f);
    p.Navigation(width,1.f);
    WidgetBitmap result;
    Require(p.canvas->Finish(result),"music canvas finish");
    Require(!p.hwnd&&!p.animating,"rendering must not start an island window");
    Require(result.width>0&&result.height>0&&result.pixels.size()==static_cast<std::size_t>(result.width)*result.height,"image bounds");
    Require(!result.pixels.front()&&!result.pixels.back(),"transparent corners");
    unsigned colorful=0;
    for(unsigned y=result.height/5;y<result.height*2/5;++y)for(unsigned x=0;x<result.width/3;++x){
        const auto pixel=result.pixels[y*result.width+x];
        if(((pixel>>16)&255u)>((pixel>>8)&255u)+36u)++colorful;
    }
    Require(colorful>120,"synthetic cover or fallback player badge must actually render");
    return result;
}

void TintRegression(const std::filesystem::path& dir){
    Frame p(GetModuleHandleW(nullptr),{});
    p.canvas=std::make_unique<WidgetCanvas>();
    p.sampleRendering=true;p.dpi=144;p.expanded=true;p.page=IslandPage::Music;
    p.view.time=L"10:26";
    auto& m=p.view.media;
    m.id="palette";m.session=7;m.available=true;m.playing=true;m.app="LumaDesk:caption";
    m.title=L"界面预览";m.artist=L"模拟数据";m.lyricFontSize=15;
    m.positionKnown=true;m.position=26.1;m.duration=150;m.lyrics=Cues();
    for(const bool mono:{true,false,true}){
        auto art=std::make_shared<WidgetBitmap>(*Art());
        for(std::size_t i=0;i<art->pixels.size();++i){
            auto& pixel=art->pixels[i];
            const auto detail=(pixel>>16)&255u;
            if(mono)pixel=0xff000000u|static_cast<unsigned>(detail*.37)*0x010101u;
            else pixel=i<art->pixels.size()/16?0xffff2712u:
                0xff000000u | ((12+detail/3)<<16) | ((48+detail/2)<<8) | (72+detail/2);
        }
        p.cover=art;
        p.accent=AlbumAccent(p.cover);
        const auto red=p.accent>>16,green=(p.accent>>8)&255u,blue=p.accent&255u;
        Require(mono?(red==green&&green==blue&&blue>=190):(blue>green&&green>red+30),
                "the largest area wins even with a bright red label");
        for(const bool card:{false,true}){
            p.mediaAt=GetTickCount64();p.animationChecked=p.mediaAt;p.lyricMotion=false;
            const float w=card?256.f:540.f,h=card?166.f:236.f;
            p.width.Snap(w);p.height.Snap(h);
            p.display.expandedWidgets={dynamic_island::ExpandedWidget::Music};
            if(card)p.display.expandedWidgets.push_back(dynamic_island::ExpandedWidget::Clock);
            Require(p.canvas->Begin(w,h,144),"dual layout canvas");
            p.canvas->Rounded({0,0,w,h},22,0x000000);
            if(card)p.CaptionCard({12,11,232,144},1);
            else{p.DrawMusicPage(w,1);p.Navigation(w,1);}
            WidgetBitmap frame;
            Require(p.canvas->Finish(frame),"dual layout render");
            auto count=[&](int x0,int x1,int y0,int y1){
                int hits=0;
                for(int y=y0;y<y1;++y)for(int x=x0;x<x1;++x){
                    const auto c=frame.pixels[static_cast<std::size_t>(y)*frame.width+x];
                    if(std::abs(static_cast<int>((c>>16)&255u)-static_cast<int>(red))<=4&&
                       std::abs(static_cast<int>((c>>8)&255u)-static_cast<int>(green))<=4&&
                       std::abs(static_cast<int>(c&255u)-static_cast<int>(blue))<=4)++hits;
                }
                return hits;
            };
            Require((card?count(12,371,88,128):count(365,775,123,159))>20,"current lyric uses cover tint");
            if(!card)Require(count(26,175,241,251)>50,"seek bar uses cover tint");
            const auto name=std::wstring(mono?L"neutral":L"ocean")+(card?L"-card.png":L"-music.png");
            Save(frame,dir/name);
        }
    }
}
}
int wmain(int argc,wchar_t** argv){
    if(argc!=2)return 1;
    if(FAILED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)))return 2;
    Gdiplus::GdiplusStartupInput input;ULONG_PTR token=0;
    if(Gdiplus::GdiplusStartup(&token,&input,nullptr)!=Gdiplus::Ok)return 3;
    int code=0;
    try{
        const std::filesystem::path dir=argv[1];
        TintRegression(dir);
        auto thumbnail=Render(256,160,true,true,false,Layout::SingleLine);
        auto fallback=Render(256,160,true,false,false,Layout::SingleLine);
        unsigned changed=0;
        for(unsigned y=11;y<48;++y)for(unsigned x=14;x<52;++x)
            if(thumbnail.pixels[y*thumbnail.width+x]!=fallback.pixels[y*fallback.width+x])++changed;
        Require(changed>800,"compact mode prefers the cover over the application badge");
        Save(thumbnail,dir/L"music-compact.png");
        const auto pair=Render(304,160,true,true,false,Layout::ClockAndCaption);
        unsigned top=0,bottom=0;
        for(unsigned y=8;y<99;++y)for(unsigned x=120;x<477;++x){
            const auto rgb=pair.pixels[y*pair.width+x]&0x00ffffff;
            if(rgb>0x242424){
                if(y<50)++top;
                if(y>58)++bottom;
            }
        }
        Require(top>90&&bottom>90,"default clock and lower caption are both drawn");
        Save(pair,dir/L"music-clock-and-caption.png");
        Save(Render(540,144,true,true),dir/L"music-standard.png");
        Save(Render(350,144,true,true),dir/L"music-narrow.png");
        Save(Render(540,120,true,true,true),dir/L"music-large.png");
        Save(Render(540,144,false,false),dir/L"music-no-progress.png");
        Save(Render(540,144,false,true),dir/L"music-untimed.png");
        Save(Render(540,144,true,false),dir/L"music-no-cover.png");
        std::cout<<"PASS: memory-only music renderer, synthetic metadata, 3 sizes, no live state.\n";
    }catch(const std::exception& e){std::cerr<<"FAIL: "<<e.what()<<'\n';code=4;}
    Gdiplus::GdiplusShutdown(token);CoUninitialize();return code;
}
