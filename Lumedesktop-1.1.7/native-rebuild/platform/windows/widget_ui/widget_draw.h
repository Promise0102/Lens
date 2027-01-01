#pragma once
#include "platform/windows/widget_ui/direct_write_text.h"
#include "platform/windows/widget_ui/icon_art.h"
#include <cstddef>

namespace lume::platform::windows::widget_draw {
struct Text { const wchar_t* data; std::size_t len; };
inline Text Wide(const std::wstring& text) { return {text.data(),text.size()}; }
struct Box { int x,y,w,h; };
enum class Op:unsigned { Rect,Round,Border,Line,Disc,Ring,Centered,Label,Icon };
struct Command { Op op; float area[4]; unsigned argb; float width; int icon; Text text; };
struct Canvas {
    void* context;
    void (*send)(void*,const Command*) noexcept;
    explicit Canvas(Gdiplus::Graphics& graphics):context(&graphics),send(Submit){}
    static void Submit(void* context,const Command* data) noexcept {
        using namespace Gdiplus;
        try {
            auto& g=*static_cast<Graphics*>(context);
            const auto& d=*data;
            const auto& a=d.area;
            const RectF r(a[0],a[1],a[2],a[3]);
            const Color color(d.argb);
            switch(d.op) {
            case Op::Rect: { SolidBrush brush(color); g.FillRectangle(&brush,r); break; }
            case Op::Disc: { SolidBrush brush(color); g.FillEllipse(&brush,r); break; }
            case Op::Ring: { Pen pen(color,d.width); g.DrawEllipse(&pen,r); break; }
            case Op::Line: { Pen pen(color,d.width); g.DrawLine(&pen,a[0],a[1],a[2],a[3]); break; }
            case Op::Round:
            case Op::Border: {
                GraphicsPath path;
                const float diameter=d.width*2.f;
                path.AddArc(r.X,r.Y,diameter,diameter,180.f,90.f);
                path.AddArc(r.GetRight()-diameter,r.Y,diameter,diameter,270.f,90.f);
                path.AddArc(r.GetRight()-diameter,r.GetBottom()-diameter,diameter,diameter,0.f,90.f);
                path.AddArc(r.X,r.GetBottom()-diameter,diameter,diameter,90.f,90.f);
                path.CloseFigure();
                if(d.op==Op::Round){ SolidBrush brush(color); g.FillPath(&brush,&path); }
                else { Pen pen(color); g.DrawPath(&pen,&path); }
                break;
            }
            case Op::Label:
            case Op::Centered: {
                direct_write::Style style;
                style.size=d.width;
                style.flags|=d.op==Op::Label ? DT_END_ELLIPSIS : DT_CENTER;
                const auto text=d.text.len ? std::wstring(d.text.data,d.text.len) : std::wstring{};
                direct_write::Draw(g,text,r,color,style);
                break;
            }
            case Op::Icon:
                if (d.icon>=0 && d.icon<icon_art::IconCount)
                    icon_art::Draw(g,static_cast<icon_art::Icon>(d.icon),r.X,r.Y,r.Width,color);
                break;
            }
        } catch (...) { /* Do not unwind a graphics exception across Rust. */ }
    }
};
static_assert(sizeof(wchar_t)==2 && sizeof(Box)==16 && offsetof(Command,text)==32);
}
