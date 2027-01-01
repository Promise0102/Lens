#include "platform/windows/widget_ui/direct_write_text.h"
#include <cstddef>

namespace lume::platform::windows::direct_write {
namespace {
struct Point { float x,y; };
struct Surface { Gdiplus::Graphics& graphics; const Gdiplus::RectF& bounds; };
using Present = bool (*)(void*,BYTE*,int,int,bool,int,int);
static_assert(sizeof(Style)==32 && offsetof(Style,family)==16 && offsetof(Style,flags)==24);
extern "C" {
void lens_dwrite_measure(const wchar_t*,size_t,float,const Style*,Point*);
bool lens_dwrite_dc(HDC,const wchar_t*,size_t,const RECT*,COLORREF,const Style*);
bool lens_dwrite_graphics(const wchar_t*,size_t,Point,const Point*,UINT32,const Style*,void*,Present);
}
// GDI+ Graphics owns its native handle privately. Borrow the raster for just
// this call; neither side stores the other side's graphics resources.
bool PresentRaster(void* context,BYTE* pixels,int width,int height,bool aligned,int x,int y){
    auto& surface=*static_cast<Surface*>(context);
    auto& graphics=surface.graphics;
    Gdiplus::Bitmap image(width,height,width*4,PixelFormat32bppPARGB,pixels);
    if(image.GetLastStatus()!=Gdiplus::Ok)return false;
    if(!aligned)return graphics.DrawImage(&image,surface.bounds,0,0,
        static_cast<float>(width),static_cast<float>(height),Gdiplus::UnitPixel)==Gdiplus::Ok;
    const auto saved=graphics.Save();
    graphics.ResetTransform();graphics.SetPageUnit(Gdiplus::UnitPixel);graphics.SetPageScale(1);
    graphics.SetInterpolationMode(Gdiplus::InterpolationModeNearestNeighbor);
    graphics.SetPixelOffsetMode(Gdiplus::PixelOffsetModeHalf);
    const auto result=graphics.DrawImage(&image,Gdiplus::Rect(x,y,width,height),0,0,width,height,Gdiplus::UnitPixel);
    graphics.Restore(saved);
    return result==Gdiplus::Ok;
}
}
bool Draw(HDC dc,const std::wstring& text,const RECT& bounds,COLORREF color,const Style& style) {
    return lens_dwrite_dc(dc,text.c_str(),text.size(),&bounds,color,&style);
}
bool Draw(Gdiplus::Graphics& graphics,const std::wstring& text,const Gdiplus::RectF& bounds,
          Gdiplus::Color color,const Style& style){
    if(text.empty()||bounds.Width<=0||bounds.Height<=0)return true;
    Gdiplus::PointF points[]{{0,0},{1,0},{0,1},{bounds.X,bounds.Y}};
    if(graphics.TransformPoints(Gdiplus::CoordinateSpaceDevice,Gdiplus::CoordinateSpaceWorld,points,4)!=Gdiplus::Ok)return false;
    Point mapped[4]{};
    for(int i=0;i<4;++i)mapped[i]={points[i].X,points[i].Y};
    Surface surface{graphics,bounds};
    return lens_dwrite_graphics(text.c_str(),text.size(),{bounds.Width,bounds.Height},mapped,color.GetValue(),&style,&surface,PresentRaster);
}
Gdiplus::RectF Measure(const std::wstring& text,float maxWidth,const Style& style){
    Point size{};
    lens_dwrite_measure(text.c_str(),text.size(),maxWidth,&style,&size);
    return Gdiplus::RectF(0,0,size.x,size.y);
}
}
