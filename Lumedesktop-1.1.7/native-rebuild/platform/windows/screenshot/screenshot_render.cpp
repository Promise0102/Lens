#include "platform/windows/screenshot/screenshot_render.h"
#include "platform/windows/screenshot/screenshot_ffi.h"
#include "platform/windows/widget_ui/direct_write_text.h"
#include "platform/windows/widget_ui/icon_art.h"
#include <cmath>
#include <new>

namespace lume::platform::windows::capture {
namespace {
using namespace Gdiplus;
namespace ffi=screenshot::ffi;
struct Target {
    Graphics& graphics;
    bool failed=false;
};
// Never unwind through Rust. A failed allocation must abort the whole composite.
bool Emit(void* context,const ffi::Draw* draw) noexcept {
    auto& target=*static_cast<Target*>(context);
    if(target.failed)return false;
    try {
        using K=ffi::DrawKind;
        const auto& d=*draw;
        auto& g=target.graphics;
        const RectF r(d.x,d.y,d.w,d.h);
        const Color color(d.argb);
        switch(d.kind){
        case K::Background:{
            const auto previous=g.GetSmoothingMode();g.SetSmoothingMode(SmoothingModeNone);
            SolidBrush brush(color);g.FillRectangle(&brush,r);g.SetSmoothingMode(previous);break;}
        case K::Box:case K::Disk:{
            SolidBrush brush(color);
            if(d.kind==K::Box)g.FillRectangle(&brush,r);else g.FillEllipse(&brush,r);break;}
        case K::Border:case K::Oval:case K::Line:case K::Shaft:{
            Pen pen(color,d.size);
            if(d.code||d.kind==K::Shaft){
                pen.SetStartCap(LineCapRound);pen.SetEndCap(LineCapRound);pen.SetLineJoin(LineJoinRound);
            }
            if(d.kind==K::Border)g.DrawRectangle(&pen,r);
            else if(d.kind==K::Oval)g.DrawEllipse(&pen,r);
            else g.DrawLine(&pen,d.x,d.y,d.w,d.h);
            break;}
        case K::Icon:DrawIcon(g,static_cast<Command>(d.code),d.x,d.y,d.w,color);break;
        case K::Label:{
            direct_write::Style style;style.size=d.size;style.family=L"Microsoft YaHei UI";style.flags=DT_WORDBREAK|DT_NOPREFIX;
            direct_write::Draw(g,std::wstring(d.text.ptr,d.text.len),r,color,style);break;}
        case K::Font:{
            direct_write::Style style;style.size=d.size;style.family=L"Times New Roman";
            style.weight=d.code==1?FW_BOLD:FW_NORMAL;style.italic=d.code==2;
            style.flags=DT_SINGLELINE|DT_CENTER|DT_VCENTER|DT_NOPREFIX;
            direct_write::Draw(g,std::wstring(d.text.ptr,d.text.len),r,color,style);break;}
        case K::Polygon:case K::Curve:{
            std::vector<PointF> points;points.reserve(d.points.len);
            for(std::size_t i=0;i<d.points.len;++i)points.emplace_back(d.points.ptr[i].x,d.points.ptr[i].y);
            if(d.kind==K::Polygon){
                SolidBrush brush(color);g.FillPolygon(&brush,points.data(),static_cast<INT>(points.size()));
            }else{
                Pen pen(color,d.size);pen.SetStartCap(LineCapRound);pen.SetEndCap(LineCapRound);pen.SetLineJoin(LineJoinRound);
                GraphicsPath path;path.AddCurve(points.data(),static_cast<INT>(points.size()),.5f);g.DrawPath(&pen,&path);
            }
            break;}
        }
        return true;
    }catch(...){target.failed=true;return false;}
}
direct_write::Style TextStyle(const screenshot::Annotation& a){
    direct_write::Style style;style.size=static_cast<float>(screenshot::AnnotationFontSize(a));
    style.family=a.fontFamily.empty()?L"Microsoft YaHei UI":a.fontFamily.c_str();
    style.weight=a.bold?FW_BOLD:FW_NORMAL;style.italic=a.italic;style.flags=DT_NOPREFIX;return style;
}
void DrawAnnotationText(Graphics& g,const screenshot::Annotation& a){
    const auto style=TextStyle(a);const auto measured=direct_write::Measure(a.text,0,style);
    if(measured.Height<=0)return;
    RectF clip;g.GetClipBounds(&clip);const auto first=a.points.front();
    const float width=std::min(measured.Width+style.size,std::max(0.f,clip.GetRight()-first.x));
    const float height=std::min(measured.Height+style.size,std::max(0.f,clip.GetBottom()-first.y));
    if(width<=0||height<=0)return;
    const RectF rect(static_cast<float>(first.x),static_cast<float>(first.y),width,height);
    if(!a.outline){direct_write::Draw(g,a.text,rect,Color(0xff000000u|a.color),style);return;}
    const int w=static_cast<int>(std::ceil(width)),h=static_cast<int>(std::ceil(height));
    std::vector<std::uint32_t> mask(static_cast<std::size_t>(w)*h),stroke(mask.size());
    Bitmap bitmap(w,h,w*4,PixelFormat32bppPARGB,reinterpret_cast<BYTE*>(mask.data()));
    {Graphics text(&bitmap);if(!direct_write::Draw(text,a.text,{0,0,width,height},Color(255,255,255,255),style))return;}
    if(!ffi::lens_shot_outline({w,h,stroke.data(),stroke.size()},{mask.data(),mask.size()},style.size,a.color))throw std::bad_alloc();
    Bitmap outline(w,h,w*4,PixelFormat32bppPARGB,reinterpret_cast<BYTE*>(stroke.data()));
    g.DrawImage(&outline,rect,0,0,width,height,UnitPixel);
}
}
void DrawOverlay(Gdiplus::Graphics& g,const ffi::Editor* editor,screenshot::Rect dirty){
    Target target{g};ffi::lens_shot_overlay(editor,dirty,{&target,Emit});
    if(target.failed)throw std::bad_alloc();
}
screenshot::Rect AnnotationBounds(const screenshot::Annotation& a,screenshot::Rect clip){
    Gdiplus::RectF measured{};
    if(a.tool==screenshot::Tool::Text&&!a.text.empty())measured=direct_write::Measure(a.text,0,TextStyle(a));
    return ffi::lens_shot_damage(ffi::Borrow(a),clip,measured.Width,measured.Height);
}
void DrawMark(Image& image,const Image* original,ffi::Mark mark,screenshot::Rect clip){
    using screenshot::Tool;
    if(!image.Valid()||!mark.points.len)return;
    clip=ffi::lens_shot_crop_rect(image.width,image.height,clip);
    if(!clip.Width()||!clip.Height())return;
    if(mark.style.tool==Tool::Eraser||mark.style.tool==Tool::Mosaic){
        if(mark.style.tool==Tool::Eraser&&(!original||original==&image||!original->Valid()||
           image.width!=original->width||image.height!=original->height))return;
        const auto source=mark.style.tool==Tool::Eraser?ffi::Read(*original):ffi::Pixels{};
        if(!ffi::lens_shot_filter(ffi::Write(image),source,mark,clip))throw std::bad_alloc();
        return;
    }
    Bitmap bitmap(image.width,image.height,image.width*4,PixelFormat32bppARGB,reinterpret_cast<BYTE*>(image.pixels.data()));
    Graphics g(&bitmap);g.SetSmoothingMode(SmoothingModeAntiAlias);
    g.SetClip(Rect(clip.left,clip.top,clip.Width(),clip.Height()));
    if(mark.style.tool==Tool::Text){DrawAnnotationText(g,ffi::Copy(mark));return;}
    Target target{g};ffi::lens_shot_vector(mark,{&target,Emit});
    if(target.failed)throw std::bad_alloc();
}
void RenderAnnotation(Image& image,const screenshot::Annotation& a,screenshot::Rect clip){
    DrawMark(image,nullptr,ffi::Borrow(a),clip);
}
void RenderAnnotation(Image& image,const Image& original,const screenshot::Annotation& a,screenshot::Rect clip){
    DrawMark(image,&original,ffi::Borrow(a),clip);
}
Image Composite(const Image& source,const std::vector<screenshot::Annotation>& annotations,screenshot::Rect clip){
    if(!source.Valid())return {};
    Image result=source;
    for(const auto& a:annotations)RenderAnnotation(result,source,a,clip);
    return result;
}
const wchar_t* CommandName(Command command){
    const auto* name=ffi::lens_shot_label(0,static_cast<int>(command));return name?name:L"";
}
void DrawIcon(Graphics& g,Command command,float x,float y,float size,Color color){
    const int index=static_cast<int>(command);
    if(index<0||index>=CommandCount)return;
    icon_art::Draw(g,static_cast<icon_art::Icon>(index),x,y,size,color);
}
}
