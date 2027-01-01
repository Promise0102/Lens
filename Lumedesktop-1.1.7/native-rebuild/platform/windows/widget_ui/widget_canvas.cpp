#include "platform/windows/widget_ui/widget_canvas.h"
#include "platform/windows/widget_ui/layered_surface.h"
#include <new>

namespace lume::platform::windows {
namespace {
using Weight = WidgetTextWeight;
using Align = WidgetTextAlign;
using Face = WidgetTypeface;
using Bitmap = std::shared_ptr<const WidgetBitmap>;
struct Font { float size; Weight weight; Align align; Face face=Face::Default; };
struct Label { WidgetRect bounds; Font font; uint32_t rgb; float alpha; };
struct Pixels {
    const void* identity;
    const void* owner;
    void* (*retain)(const void*);
    void (*release)(void*);
    const uint32_t* data;
    size_t length;
    unsigned width, height;
};
static_assert(sizeof(WidgetRect)==16 && sizeof(Font)==16 && sizeof(Label)==40 && sizeof(Pixels)==56);

Pixels Borrow(const Bitmap& p){
    // Rust retains immutable images across frames. Only this adapter copies
    // and releases the shared_ptr, and only when an entry enters/leaves cache.
    return {p.get(), &p,
        [](const void* shared)->void* { return new(std::nothrow) Bitmap(*static_cast<const Bitmap*>(shared)); },
        [](void* shared) { delete static_cast<Bitmap*>(shared); },
        p->pixels.data(),p->pixels.size(),p->width,p->height};
}
extern "C" {
RustWidgetCanvas* lens_canvas_new();
void lens_canvas_drop(RustWidgetCanvas*);
bool lens_canvas_begin(RustWidgetCanvas*,float,float,unsigned);
void lens_canvas_release(RustWidgetCanvas*);
bool lens_canvas_end(RustWidgetCanvas*,unsigned*,unsigned*);
bool lens_canvas_read(const RustWidgetCanvas*,void*,size_t);
uint64_t lens_canvas_generation(const RustWidgetCanvas*);
bool lens_canvas_clip(RustWidgetCanvas*,WidgetRect);
void lens_canvas_pop(RustWidgetCanvas*);
void lens_canvas_offset(RustWidgetCanvas*,float,float);
void lens_canvas_scale(RustWidgetCanvas*,float);
float lens_canvas_measure(RustWidgetCanvas*,const wchar_t*,size_t,Font,float,bool);
void lens_canvas_text(RustWidgetCanvas*,const wchar_t*,size_t,Label,bool);
void lens_canvas_fold(RustWidgetCanvas*,const wchar_t*,size_t,Label,float,float);
void lens_canvas_wrap(RustWidgetCanvas*,const wchar_t*,size_t,Label,bool);
void lens_canvas_scroll(RustWidgetCanvas*,const wchar_t*,size_t,Label,float);
void lens_canvas_rounded(RustWidgetCanvas*,WidgetRect,float,uint32_t,float);
void lens_canvas_dash(RustWidgetCanvas*,WidgetRect,float,uint32_t,float,float);
void lens_canvas_ellipse(RustWidgetCanvas*,WidgetRect,uint32_t,float);
void lens_canvas_line(RustWidgetCanvas*,float,float,float,float,uint32_t,float,float);
void lens_canvas_sector(RustWidgetCanvas*,float,float,float,float,float,float,uint32_t,float);
void lens_canvas_polygon(RustWidgetCanvas*,const float*,size_t,uint32_t,float,float);
bool lens_canvas_image(RustWidgetCanvas*,const Pixels*,WidgetRect,float,float,bool,bool);
bool lens_canvas_resource(RustWidgetCanvas*,unsigned,WidgetRect);
size_t lens_canvas_images(const RustWidgetCanvas*);
size_t lens_canvas_variants(const RustWidgetCanvas*);
size_t lens_canvas_bitmaps(const RustWidgetCanvas*);
}
}
WidgetCanvas::WidgetCanvas():state_(lens_canvas_new()){}
WidgetCanvas::~WidgetCanvas(){if(state_)lens_canvas_drop(state_);}
void WidgetCanvas::ReleaseSurface(){lens_canvas_release(state_);}
bool WidgetCanvas::Begin(float w,float h,unsigned dpi){return lens_canvas_begin(state_,w,h,dpi);}
bool WidgetCanvas::Finish(LayeredSurface& out){
    unsigned w=0,h=0;
    if(!lens_canvas_end(state_,&w,&h)||!out.Prepare(w,h))return false;
    if(lens_canvas_read(state_,out.pixels_,size_t(w)*h*4))return true;
    out.Release();
    return false;
}
bool WidgetCanvas::Finish(WidgetBitmap& out){
    if(!lens_canvas_end(state_,&out.width,&out.height))return false;
    out.pixels.resize(size_t(out.width)*out.height);
    if(lens_canvas_read(state_,out.pixels.data(),out.pixels.size()*4))return true;
    std::fill(out.pixels.begin(),out.pixels.end(),0);
    return false;
}
void WidgetCanvas::Text(const std::wstring& text,WidgetRect r,float size,uint32_t rgb,float alpha,bool semibold,Align align){
    Text(text,r,size,rgb,alpha,semibold?Weight::Semibold:Weight::Normal,align);
}
void WidgetCanvas::Text(const std::wstring& text,WidgetRect r,float size,uint32_t rgb,float alpha,Weight weight,Align align){
    TypefaceText(text,r,size,rgb,alpha,weight,align,Face::Default);
}
void WidgetCanvas::TypefaceText(const std::wstring& text,WidgetRect r,float size,uint32_t rgb,float alpha,Weight weight,Align align,Face face){
    lens_canvas_text(state_,text.c_str(),text.size(),{r,{size,weight,align,face},rgb,alpha},false);
}
void WidgetCanvas::SerifText(const std::wstring& text,WidgetRect r,float size,uint32_t rgb,float alpha,Weight weight,Align align){
    lens_canvas_text(state_,text.c_str(),text.size(),{r,{size,weight,align,Face::Serif},rgb,alpha},true);
}
void WidgetCanvas::FoldText(const std::wstring& text,WidgetRect r,float size,float hinge,float scale,uint32_t rgb,float alpha,Weight weight,Align align){
    lens_canvas_fold(state_,text.c_str(),text.size(),{r,{size,weight,align},rgb,alpha},hinge,scale);
}
float WidgetCanvas::MeasureText(const std::wstring& text,float size,bool semibold){
    return MeasureText(text,size,semibold?Weight::Semibold:Weight::Normal);
}
float WidgetCanvas::MeasureText(const std::wstring& text,float size,Weight weight){
    return lens_canvas_measure(state_,text.c_str(),text.size(),{size,weight,Align::Left},0,false);
}
float WidgetCanvas::MeasureWrappedText(const std::wstring& text,float width,float size,Weight weight,Align align){
    return lens_canvas_measure(state_,text.c_str(),text.size(),{size,weight,align},width,true);
}
void WidgetCanvas::WrappedText(const std::wstring& text,WidgetRect r,float size,uint32_t rgb,float alpha,Weight weight,Align align,bool trim){
    lens_canvas_wrap(state_,text.c_str(),text.size(),{r,{size,weight,align},rgb,alpha},trim);
}
void WidgetCanvas::ScrollText(const std::wstring& text,WidgetRect r,float size,float offset,uint32_t rgb,float alpha){
    lens_canvas_scroll(state_,text.c_str(),text.size(),{r,{size,Weight::Normal,Align::Left},rgb,alpha},offset);
}
bool WidgetCanvas::PushClip(WidgetRect r){return lens_canvas_clip(state_,r);}
void WidgetCanvas::PopClip(){lens_canvas_pop(state_);}
void WidgetCanvas::Offset(float dx,float dy){lens_canvas_offset(state_,dx,dy);}
void WidgetCanvas::Scale(float value){lens_canvas_scale(state_,value);}
void WidgetCanvas::Rounded(WidgetRect r,float radius,uint32_t rgb,float alpha){lens_canvas_rounded(state_,r,radius,rgb,alpha);}
void WidgetCanvas::DashedRounded(WidgetRect r,float radius,uint32_t rgb,float alpha,float thickness){
    lens_canvas_dash(state_,r,radius,rgb,alpha,thickness);
}
void WidgetCanvas::Ellipse(WidgetRect r,uint32_t rgb,float alpha){lens_canvas_ellipse(state_,r,rgb,alpha);}
void WidgetCanvas::AnnularSector(float x,float y,float inner,float outer,float start,float sweep,uint32_t rgb,float alpha){
    lens_canvas_sector(state_,x,y,inner,outer,start,sweep,rgb,alpha);
}
void WidgetCanvas::Line(float x,float y,float endX,float endY,uint32_t rgb,float alpha,float thickness){
    lens_canvas_line(state_,x,y,endX,endY,rgb,alpha,thickness);
}
void WidgetCanvas::Polygon(const std::vector<float>& points,uint32_t rgb,float alpha,float round){
    lens_canvas_polygon(state_,points.data(),points.size(),rgb,alpha,round);
}
uint64_t WidgetCanvas::SurfaceGeneration()const{return lens_canvas_generation(state_);}
size_t WidgetCanvas::CachedImages()const{return lens_canvas_images(state_);}
size_t WidgetCanvas::CachedImageVariants()const{return lens_canvas_variants(state_);}
size_t WidgetCanvas::CachedBitmaps()const{return lens_canvas_bitmaps(state_);}
bool WidgetCanvas::ImageBitmap(Bitmap pixels,WidgetRect r,float opacity,float radius){
    if(!pixels)return false;
    const auto data=Borrow(pixels);
    return lens_canvas_image(state_,&data,r,opacity,radius,false,true);
}
bool WidgetCanvas::ImageFrame(Bitmap pixels,WidgetRect r,float opacity,bool highQuality){
    if(!pixels)return false;
    const auto data=Borrow(pixels);
    return lens_canvas_image(state_,&data,r,opacity,0,true,highQuality);
}
bool WidgetCanvas::ImageResource(unsigned id,WidgetRect r){return lens_canvas_resource(state_,id,r);}
}
