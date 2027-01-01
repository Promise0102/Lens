#define LENS_SYNTHETIC_PLAYER_ICON
#include "platform/windows/dynamic_island/player_app_icon.h"
#include "platform/windows/dynamic_island/album_palette.h"
#include "platform/windows/dynamic_island/island_media_paint.h"
#include "core/dynamic_island/island_model.h"
#include <objbase.h>
#include <gdiplus.h>
#include <chrono>
#include <filesystem>
#include <iostream>
#include <stdexcept>
#include <thread>
using namespace lume;
using namespace lume::platform::windows;
namespace {
std::atomic_int lookups{0};
void Expect(bool ok,const char* why){if(!ok)throw std::runtime_error(why);}
std::shared_ptr<WidgetBitmap> Solid(std::uint32_t color){
    auto b=std::make_shared<WidgetBitmap>();b->width=b->height=80;
    b->pixels.assign(80*80,color);return b;
}
}
namespace lume::platform::windows::player_icon {
// A test pattern, never a third-party icon or a network resource.
Bitmap SyntheticBadge(const std::wstring& identity){
    ++lookups;
    if(identity==L"qqmusic.exe")std::this_thread::sleep_for(std::chrono::milliseconds(25));
    auto b=Solid(identity==L"cloudmusic.exe"?0xffec3553u:0xff3396ffu);
    for(int y=0;y<80;++y)for(int x=0;x<80;++x){
        const auto dx=x-40,dy=y-40;
        auto& pixel=b->pixels[static_cast<std::size_t>(y)*80+x];
        if(dx*dx+dy*dy>39*39)pixel=0;
        else if(x>=30&&x<55&&std::abs(dy)<(56-x)*.7)pixel=0xffffffff;
    }
    return b;
}
}
namespace {
void Palette(){
    const auto fallback=AlbumAccent(nullptr);
    const auto neutral=[](unsigned c){return (c>>16)==((c>>8)&255u)&&(c>>16)==(c&255u);};
    auto black=AlbumAccent(Solid(0xff010101)),white=AlbumAccent(Solid(0xfffefefe)),grey=AlbumAccent(Solid(0xff7f7f7f));
    Expect(neutral(fallback)&&neutral(black)&&neutral(white)&&neutral(grey)&&black>=0xc0c0c0&&black<grey&&grey<white,"neutral artwork, readable luminance");
    auto dark=Solid(0xff0b090e);
    for(int i=0;i<150;++i)dark->pixels[3000+i]=0xffff0050;
    Expect(neutral(AlbumAccent(dark)),"small coloured logo stays secondary");
    auto mint=Solid(0xff71b196);
    for(int y=0;y<80;++y)for(int x=0;x<25;++x)mint->pixels[y*80+x]=0xffff1100;
    const auto green=AlbumAccent(mint);
    Expect(((green>>8)&255u)>(green&255u)&&(green&255u)>(green>>16),"large muted surface beats small saturated surface");
    auto light=Solid(0xfffcf0e4);
    const auto pastel=AlbumAccent(light);
    Expect((pastel>>16)>(pastel&255u)&&(pastel>>16)-(pastel&255u)<=28,"light cream retains tint");
    Expect(AlbumAccent(Solid(0x80000e2a))==AlbumAccent(Solid(0xff001c54))||((AlbumAccent(Solid(0x80000e2a))&255u)>200),"premultiplied pixels");
    auto pink=Solid(0xffffffff);
    for(int y=7;y<73;++y)for(int x=7;x<73;++x)pink->pixels[y*80+x]=x<26?0xff171717:0xffc844b7;
    const auto color=AlbumAccent(pink);
    const auto r=color>>16,g=(color>>8)&255,b=color&255;
    Expect(r>b&&b>g+30&&g>=119,"pink hue resists neutral border, black backdrop");
    auto dim=Solid(0xff001c54);const auto blue=AlbumAccent(dim);
    Expect((blue&255)>((blue>>8)&255)&&(blue>>16)>=119,"dark blue lightened while preserving hue");
    Expect(AlbumAccent(Solid(0x403a0028))==fallback,"low alpha ignored");
    dim->pixels.clear();Expect(AlbumAccent(dim)==fallback,"malformed pixel size");
    std::cout<<"Simulated pink cover accent: "<<std::hex<<color<<std::dec<<"\n";
}
struct Renderer{
    std::unique_ptr<WidgetCanvas> canvas=std::make_unique<WidgetCanvas>();
    player_icon::Cache playerIcon;
    player_icon::Bitmap cover;
    struct View { dynamic_island::Media media; } view;
    void Draw(const std::filesystem::path& file){
        Expect(canvas->Begin(264,36,192),"begin simulation");
        canvas->Rounded({0,0,264,36},18,0x000000);
        island_paint::Media m{};
        m.title=island_paint::View(view.media.title);
        m.artist=island_paint::View(view.media.artist);
        m.icon=island_paint::Image(playerIcon.Image());
        m.cover=island_paint::Image(cover);
        m.available=m.playing=true;
        m.track=1.f;
        m.accent=AlbumAccent(cover);
        m.spectrum={.3f,.7f,.55f,.8f,.4f,.3f,.55f};
        island_paint::Compact style{};
        style.w=264; style.h=36; style.media=style.alpha=1; style.mediaLane=true;
        const auto paint=island_paint::Paint(*canvas);
        const auto lane=island_paint::lens_island_compact(paint,&m,style);
        Expect(lane.alpha>0&&lane.single&&lane.area.width>0,"production badge and single line");
        const island_paint::Lyrics lyrics{};
        island_paint::lens_island_lane(paint,&m,&lyrics,lane,1);
        WidgetBitmap pixels;Expect(canvas->Finish(pixels),"native render");
        const CLSID png{0x557cf406,0x1a04,0x11d3,{0x9a,0x73,0x00,0x00,0xf8,0x1e,0xf3,0x2e}};
        Gdiplus::Bitmap image(pixels.width,pixels.height,static_cast<INT>(pixels.width*4),PixelFormat32bppPARGB,
            reinterpret_cast<BYTE*>(pixels.pixels.data()));
        Expect(image.Save(file.c_str(),&png,nullptr)==Gdiplus::Ok,"PNG preview");
    }
};
void Verify(const std::filesystem::path& folder){
    using namespace player_icon;
    Expect(Identity("LumaDesk:caption")==L"cloudmusic.exe"&&Identity("CloudMusic.exe")==L"cloudmusic.exe"&&
        Identity("com.netease.cloudmusic")==L"cloudmusic.exe","NetEase identities");
    Expect(Identity("QQMusic.exe")==L"qqmusic.exe"&&Identity("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify")==L"spotify.exe","other media identities");
    Expect(Identity("LumaDesk:preview").empty()&&Identity("https://not-a-player.invalid").empty()&&
        Identity("\\\\remote\\player.exe").empty()&&Identity("some:identifier").empty(),"never treat metadata as paths or URLs");
    Renderer render;
    auto& cache=render.playerIcon;
    // The synthetic callback never invokes PostMessage or queries this token.
    auto select=[&](const char* source){cache.Select(reinterpret_cast<HWND>(static_cast<UINT_PTR>(1)),0,source);};
    auto wait=[&]{
        for(int i=0;i<300&&!cache.Image();++i){cache.Complete();std::this_thread::sleep_for(std::chrono::milliseconds(2));}
        Expect(cache.Image()!=nullptr,"finite synthetic lookup");
    };
    select("LumaDesk:caption");wait();
    const auto first=cache.Image();Expect(cache.NetEase()&&lookups==1,"first player icon");
    render.view.media.title=L"本地曲目预览";render.view.media.artist=L"示例歌手";
    render.Draw(folder/L"compact-mock.png");
    for(int i=0;i<60;++i)select("LumaDesk:caption");
    select("cloudmusic.exe");Expect(cache.Image()==first&&lookups==1,"identity cache reuse");
    select("QQMusic.exe");select("LumaDesk:caption");
    std::this_thread::sleep_for(std::chrono::milliseconds(45));
    cache.Complete();Expect(cache.Image()==first&&cache.NetEase(),"stale player result ignored");
    select("QQMusic.exe");wait();Expect(cache.Image()!=first&&!cache.NetEase(),"player switch");
    render.Draw(folder/L"alternate-mock.png");
    select("");Expect(!cache.Image(),"no stale image after closing player");
    cache.Clear();
}
}
int wmain(int argc,wchar_t** argv){
    if(argc!=2)return 1;
    if(FAILED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)))return 2;
    Gdiplus::GdiplusStartupInput input;ULONG_PTR token=0;
    if(Gdiplus::GdiplusStartup(&token,&input,nullptr)!=Gdiplus::Ok)return 3;
    int code=0;
    try{Palette();Verify(argv[1]);}
    catch(const std::exception& e){std::cerr<<"FAIL: "<<e.what()<<'\n';code=4;}
    Gdiplus::GdiplusShutdown(token);CoUninitialize();
    if(!code)std::cout<<"PASS: fixture-only icon, stale lookup cancellation, cache, application isolation, cover palette and native compact frame.\n";
    return code;
}
