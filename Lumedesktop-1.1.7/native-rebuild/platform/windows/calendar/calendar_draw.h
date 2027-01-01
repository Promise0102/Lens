#pragma once
#include "platform/windows/calendar/calendar_renderer.h"
#include "platform/windows/text_util.h"
#include <algorithm>
namespace lume::platform::windows::calendar_draw {
struct Span {
    const char* data=nullptr;
    std::size_t size=0;
    Span()=default;
    Span(std::string_view s):data(s.data()),size(s.size()){}
    std::wstring Wide() const {return size?text::Wide({data,size}):std::wstring{};}
};
struct Ink {unsigned rgb;float opacity;};
inline Ink Color(calendar::Rgba c){return {static_cast<unsigned>(c.rgb),c.alpha/255.f};}
struct Palette {
    float width,height;
    calendar::Material material;
    Ink text,accent,panel;
    bool ready;
};
struct Command {
    int kind;
    CalendarRect bounds;
    Ink ink;
    float size,stroke;
    int weight,flags;
    Span text;
};
struct Canvas {
    void* context;
    float (*send)(void*,const Command*);
};
static_assert(sizeof(Command)==64&&sizeof(Palette)==40);
struct Month {
    int year,month,focus,length,caret;
    calendar::Date selected,today;
    char digits[4];
    bool editing,selectAll,opaque;
    explicit Month(const CalendarPickerRenderState& v):
        year(v.year),month(v.month),focus(v.focus),length(static_cast<int>((std::min)(v.draft.size(),std::size_t{4}))),
        caret(static_cast<int>(v.caret)),selected(v.selected),today(v.today),digits{},editing(v.editing),
        selectAll(v.selectAll),opaque(v.opaque) {
        for(int i=0;i<length;++i)digits[i]=static_cast<char>(v.draft[static_cast<std::size_t>(i)]);
    }
};
static_assert(sizeof(Month)==52);
extern "C" {
void lens_calendar_picker_draw(const Canvas*,const Palette*,const Month*) noexcept;
}
}
