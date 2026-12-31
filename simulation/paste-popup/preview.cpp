// Offline fixture. Includes the actual painter and placement rules. Does not
// construct a popup, inspect the desktop, register input or open the clipboard.
#include "platform/windows/paste_popup.cpp"
#include <objidl.h>
#include <gdiplus.h>
#include <cstdio>
#include <filesystem>
#include <stdexcept>

namespace {
using namespace lume::platform::windows;
using namespace lume::platform::windows::paste_view;
void Require(bool pass,const char* what){if(!pass)throw std::runtime_error(what);}
void Save(const WidgetBitmap& pixels,const std::filesystem::path& path){
    const CLSID png{0x557cf406,0x1a04,0x11d3,{0x9a,0x73,0x00,0x00,0xf8,0x1e,0xf3,0x2e}};
    Gdiplus::Bitmap bmp(pixels.width,pixels.height,static_cast<INT>(pixels.width*4),PixelFormat32bppPARGB,
        reinterpret_cast<BYTE*>(const_cast<std::uint32_t*>(pixels.pixels.data())));
    Require(bmp.Save(path.c_str(),&png,nullptr)==Gdiplus::Ok,"save PNG");
}
void Test(const std::filesystem::path& path){
    Require(Preview(L"  abc\r\n \t中文  ")==L"abc 中文","single-line whitespace");
    Require(Preview(L" \t ")==L"（空白）","empty preview");
    Require(Preview(L"ab\u202ecd\u2066ef")==L"abcdef","unsafe direction overrides");
    const auto cap=Preview(std::wstring(255,L'x')+L"\U0001f334");
    Require(cap==std::wstring(255,L'x')+L"…","UTF-16 preview cap");
    constexpr RECT work{-1920,-130,0,910};
    Require(ValidCaret({-123,0,-123,15},work),"accept zero-width caret");
    Require(!ValidCaret({0,0,0,0},work)&&!ValidCaret({-140,0,-30,30},work),"discard stale and non-caret bounds");
    Require(Place(work,{-1822,0,-1821,25},{316,235},96).y==33,"prefer below");
    Require(Place(work,{-6,887,-4,906},{316,235},96).y==644,"flip above bottom edge");
    const auto primary=reinterpret_cast<HMONITOR>(UINT_PTR{1});
    const auto secondary=reinterpret_cast<HMONITOR>(UINT_PTR{2});
    Require(CenterFallback(0,primary,secondary)&&!CenterFallback(0,primary,primary)&&
            !CenterFallback(1,primary,secondary),"cross-monitor pointer is opt-in");
    const auto mid=Place(work,{},{316,235},96,{2});
    Require(mid.x==-1118&&mid.y==272,"centered on a monitor with negative origin");
    const auto low=Place(work,{},{316,235},96,{3});
    const auto right=Place(work,{},{316,235},96,{4});
    Require(low.x==mid.x&&low.y==655&&right.x==-336&&right.y==low.y,"bottom presets");
    const auto delta=Place(work,{},{316,235},144,{2,1,30,-40});
    Require(delta.x==mid.x+45&&delta.y==mid.y-60,"convert DIP offsets at 150%");
    const auto sane=Normalize({7,75,999,-3000});
    Require(Same(sane,{0,0,400,-400}),"invalid choices reset and offsets bounded");
    for(int look:{1,2}){
        const auto params=GlassParameters(look,nullptr);
        Require(params.cornerRadius==Radius&&params.studioScope==glass_scope::DynamicIsland&&
            params.frosted==(look==2?1u:0u)&&params.contentPixels==nullptr,"glass carries no clipboard pixels");
        Require(VisibleMaterial(look,false)==0&&VisibleMaterial(look,true)==look,"safe initial glass fallback");
    }
    Rows rows{L"会议纪要已整理好，请查收。",L"准备安装 Lens 1.1.7.24",
        L"下午三点在会议室讨论本周进度，随后同步项目安排。",L"D:\\Projects\\Lens\\docs",L"周末一起去骑行吧！"};
    WidgetCanvas canvas;
    for(const auto count:{1u,3u,5u})for(const auto dpi:{96u,120u,144u,192u}){
        const std::size_t selected=count/2;
        Require(canvas.Begin(Width,Height(count),dpi),"create offline canvas");
        Draw(canvas,rows,count,selected);
        WidgetBitmap frame;
        Require(canvas.Finish(frame),"read offline canvas");
        Require(!frame.pixels.empty()&&!frame.pixels.front()&&!frame.pixels.back(),"transparent corners");
        const auto scale=[dpi](float n){return static_cast<unsigned>(std::lround(n*static_cast<float>(dpi)/96));};
        Require(frame.width==scale(Width)&&frame.height==scale(Height(count)),"matching dimensions");
        const auto px=frame.pixels[scale(Top+Stride*static_cast<float>(selected)+15)*frame.width+scale(14)];
        Require((px&255)>((px>>16)&255)+40,"blue-violet selected row");
        for(const RECT a: {RECT{-1915,-109,-1915,-86},RECT{-12,870,-12,890},RECT{-2030,-300,-2020,-285}}){
            const SIZE size{static_cast<LONG>(frame.width),static_cast<LONG>(frame.height)};
            for(int position=0;position<=4;++position)for(int off:{-400,0,400}){
                const POINT p=Place(work,a,size,dpi,{position,0,off,off});
                Require(p.x>=work.left&&p.x+size.cx<=work.right&&p.y>=work.top&&p.y+size.cy<=work.bottom,"stay inside work area");
            }
        }
        if(dpi==144)Save(frame,path/(L"paste-"+std::to_wstring(count)+L".png"));
    }
    for(std::size_t count:{0u,5u}){
        Require(canvas.Begin(Width,Height(count),144),"unselected canvas");
        Draw(canvas,rows,count,count);
        WidgetBitmap frame;
        Require(canvas.Finish(frame),"unselected render");
        Save(frame,path/(count?L"paste-browse.png":L"paste-empty.png"));
    }
    Require(Height(50)==Height(5)&&Height(6)==Height(5)&&Height(0)==Height(1),"bounded five-row viewport");
    Require(First(50,0)==0&&First(50,2)==0&&First(50,3)==1&&First(50,25)==23&&
            First(50,49)==45&&First(50,50)==0,"global row placement and pending choice");
    for(std::size_t n=1;n<=50;++n){
        for(std::size_t i=0;i<n;++i){
            const auto base=First(n,i);
            Require(base<=i&&i<base+MaxRows&&base+std::min(n,MaxRows)<=n,"selection is visible");
        }
    }
    Motion motion;
    motion.Set(0,2,false);motion.Set(1,10,true);
    Require(motion.At(10)==0&&motion.At(55)>0&&motion.At(55)<1&&motion.Moving(55),"interpolated scroll");
    motion.Set(2,55,true);
    Require(motion.Base()==1&&motion.At(55)==1&&motion.At(200)==2&&!motion.Moving(200),"rapid scroll catches up");
    motion.Set(1,200,true);
    Require(motion.Base()==1&&motion.At(200)==2&&motion.At(225)>1,"reverse motion");
    motion.Set(45,230,true);
    Require(!motion.Moving(230)&&motion.At(230)==45,"wrap jumps without passing unrelated rows");
    motion.Set(44,250,false);
    Require(motion.At(250)==44&&!motion.Moving(250),"reduced motion");
    const auto bounded=Normalize({0,0,0,0,50,21,500,-5,0x1ffffff});
    Require(Same(bounded,{0,0,0,0,28,18,480,20,0x6769ee}),"clamp extreme look");
    Require(!Same({},{0,0,0,0,10})&&!Same({},{0,0,0,0,15,15})&&!Same({},{0,0,0,0,15,13,420})&&
            !Same({},{0,0,0,0,15,13,316,50})&&!Same({},{0,0,0,0,15,13,316,85,0x779911}),"every option invalidates an old frame");
    for(unsigned rgb:{0x000000u,0x111112u,0x787878u,0xffff00u,0xffffffu,0xff66b2u,0x2563ebu}){
        const auto light=Luminance(Highlight(rgb)),text=Luminance(Foreground(Highlight(rgb)));
        Require((std::max(light,text)+.05)/(std::min(light,text)+.05)>4.5,"contrast of selected text");
    }
    Require(GlassParameters(1,nullptr,27.f).cornerRadius==27.f,"propagate radius to glass runtime");
    const Rows sampleRows{L"合并会议纪要，确认本周进度",L"设计评审 · 周四 15:00",L"项目清单，含新版交互细节",
        L"下载文件到共享目录",L"更新桌面快捷方式",L"图标素材已确认"};
    auto render=[&](PasteAppearance look,std::size_t selected,std::size_t first,float scroll){
        const auto w=static_cast<float>(look.width),h=Height(50,look);
        Require(canvas.Begin(w,h,144),"styled body");
        Draw(canvas,sampleRows,50,selected,look.material,look,first,scroll);
        WidgetBitmap frame;
        Require(canvas.Finish(frame),"styled render");
        Require(frame.width==static_cast<unsigned>(std::lround(w*1.5f))&&
                frame.height==static_cast<unsigned>(std::lround(h*1.5f)),"styled dimensions");
        return frame;
    };
    for(auto appearance:{PasteAppearance{},PasteAppearance{2,0,0,0,27,16,376,98,0x1f908e},
                         PasteAppearance{2,0,0,0,0,18,260,20,0xffd494},PasteAppearance{2,0,0,0,28,11,480,100,0x151625}}){
        auto frame=render(appearance,47,45,45);
        const auto alpha=frame.pixels[frame.width*18+frame.width/2]>>24;
        Require(std::abs(static_cast<int>(alpha)-std::lround(255*appearance.opacity*.01f))<=1,"user tint alpha");
        const auto pixel=frame.pixels[frame.width*static_cast<unsigned>((Top+RowHeight(appearance)*2.5f)*1.5f)
                                       +frame.width-static_cast<unsigned>(1.5f*24)];
        Require((pixel&0xffffff)==Highlight(static_cast<unsigned>(appearance.accent)),"custom highlight reaches screen");
        Require(appearance.radius==0?frame.pixels.front()!=0:frame.pixels.front()==0,"rounded and square corners");
        Save(frame,path/("paste-style-"+std::to_string(appearance.width)+".png"));
    }
    const auto beginning=render({},2,0,0);
    const auto middle=render({},3,0,.5f);
    const auto end=render({},47,45,45);
    Require(beginning.pixels!=end.pixels&&middle.pixels!=end.pixels,"global numbers and moving window");
    const auto pixelAt=[](const WidgetBitmap& b,unsigned y){return b.pixels[b.width*y+b.width-13]>>24;};
    Require(pixelAt(beginning,74)>pixelAt(end,74)&&pixelAt(beginning,281)<pixelAt(end,281),"scrollbar tracks actual visible rows");
    // The standard acrylic preview accepts explicit pixels and never requests
    // the system wallpaper. The liquid/frosted tests render only the CPU
    // overlay, without creating an engine or asking Windows for capture.
    WidgetBitmap sample{316,235,{}};
    sample.pixels.resize(sample.width*sample.height);
    for(unsigned y=0;y<sample.height;++y)for(unsigned x=0;x<sample.width;++x)
        sample.pixels[y*sample.width+x]=0xff000040|((60+x/2)<<16)|((40+y/2)<<8);
    auto background=PrepareAcrylicPreview(sample);
    Require(background!=nullptr,"prepare synthetic acrylic sample");
    auto panel=std::make_shared<const WidgetBitmap>(RenderAcrylicPreview(*background,Scope,{0,0,316,235},Radius));
    for(int mode:{1,2,3}){
        Require(canvas.Begin(Width,Height(5),144),"material canvas");
        if(mode==3)Require(canvas.ImageFrame(panel,{0,0,Width,Height(5)}),"actual acrylic CPU preview");
        Draw(canvas,rows,5,2,mode);
        WidgetBitmap frame;
        Require(canvas.Finish(frame),"foreground frame");
        const auto alpha=frame.pixels[frame.width*40+frame.width/2]>>24;
        Require(mode==3?alpha==255:alpha>=110&&alpha<185,"glass tint and acrylic composite");
        if(mode==3)Save(frame,path/L"paste-acrylic.png");
    }
}
}
int wmain(int argc,wchar_t** argv){
    if(argc!=2||FAILED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)))return 1;
    Gdiplus::GdiplusStartupInput in;ULONG_PTR token=0;
    if(Gdiplus::GdiplusStartup(&token,&in,nullptr)!=Gdiplus::Ok)return 2;
    int code=0;
    try{Test(argv[1]);std::puts("PASS: paste picker in memory, 50 selectable items, viewport scrolling, styling, four materials, placement, DPI and UTF-16.");}
    catch(const std::exception& e){std::fprintf(stderr,"FAIL: %s\n",e.what());code=3;}
    Gdiplus::GdiplusShutdown(token);CoUninitialize();return code;
}
