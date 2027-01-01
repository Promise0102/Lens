#pragma once
#include "platform/windows/widget_ui/widget_canvas.h"
#include <string_view>
namespace lume::platform::windows::widget_paint {
struct Wide {
    const wchar_t* ptr;
    std::size_t size;
    std::wstring Copy() const {return size?std::wstring(ptr,size):std::wstring{};}
};
struct Writer { std::wstring* ctx; void (*put)(std::wstring*,Wide); };
inline Writer To(std::wstring* text) {
    return {text,[](std::wstring* result,Wide value) noexcept {
        try {*result=value.Copy();} catch (...) {}
    }};
}
struct Canvas {
    WidgetCanvas* ctx;
    float (*measure)(WidgetCanvas*,Wide,float,WidgetTextWeight);
    void (*label)(WidgetCanvas*,Wide,const WidgetRect*,float,unsigned,float,WidgetTextWeight,WidgetTextAlign);
    void (*round)(WidgetCanvas*,const WidgetRect*,float,unsigned,float);
    void (*ellipse)(WidgetCanvas*,const WidgetRect*,unsigned,float);
    void (*line)(WidgetCanvas*,const WidgetRect*,unsigned,float,float);
    void (*polygon)(WidgetCanvas*,const float*,std::size_t,unsigned,float,float);
};
inline Wide Borrow(std::wstring_view s){return {s.data(),s.size()};}
inline Canvas Port(WidgetCanvas& canvas) {
    return {&canvas,
        [](WidgetCanvas* c,Wide text,float size,WidgetTextWeight weight) noexcept {
            try {return c->MeasureText(text.Copy(),size,weight);} catch (...) {return 0.f;}
        },
        [](WidgetCanvas* c,Wide text,const WidgetRect* r,float size,unsigned rgb,float alpha,
                WidgetTextWeight weight,WidgetTextAlign align) noexcept {
            try {c->Text(text.Copy(),*r,size,rgb,alpha,weight,align);} catch (...) {}
        },
        [](WidgetCanvas* c,const WidgetRect* r,float radius,unsigned rgb,float alpha) noexcept {
            try {c->Rounded(*r,radius,rgb,alpha);} catch (...) {}
        },
        [](WidgetCanvas* c,const WidgetRect* r,unsigned rgb,float alpha) noexcept {
            try {c->Ellipse(*r,rgb,alpha);} catch (...) {}
        },
        [](WidgetCanvas* c,const WidgetRect* p,unsigned rgb,float alpha,float thickness) noexcept {
            try {c->Line(p->x,p->y,p->width,p->height,rgb,alpha,thickness);} catch (...) {}
        },
        [](WidgetCanvas* c,const float* xy,std::size_t count,unsigned rgb,float alpha,float thickness) noexcept {
            try {c->Polygon(std::vector<float>(xy,xy+count),rgb,alpha,thickness);} catch (...) {}
        }};
}
struct Panel{
    Canvas canvas;
    void (*sector)(WidgetCanvas*,const WidgetRect*,float,float,unsigned,float);
    void (*scroll)(WidgetCanvas*,Wide,const WidgetRect*,float,float);
    bool (*clip)(WidgetCanvas*,const WidgetRect*);
};
inline Panel Surface(WidgetCanvas& canvas){
    return {Port(canvas),
        [](WidgetCanvas* c,const WidgetRect* a,float start,float sweep,unsigned rgb,float opacity) noexcept {
            try{c->AnnularSector(a->x,a->y,a->width,a->height,start,sweep,rgb,opacity);}catch(...){}
        },
        [](WidgetCanvas* c,Wide text,const WidgetRect* area,float size,float offset) noexcept {
            try{c->ScrollText(text.Copy(),*area,size,offset);}catch(...){}
        },
        [](WidgetCanvas* c,const WidgetRect* r) noexcept {
            try{if(r)return c->PushClip(*r);c->PopClip();return true;}catch(...){return false;}
        }};
}
}
