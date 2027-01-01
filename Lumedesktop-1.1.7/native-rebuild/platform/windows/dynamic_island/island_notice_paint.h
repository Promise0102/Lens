#pragma once
#include "platform/windows/dynamic_island/island_paint.h"

namespace lume::platform::windows::island_paint {
struct Notice {
    Text title,body,caption;
    const void* image;
    float w,h,hot,level,enter,exit,scroll;
    unsigned kind;
    bool english,transient,update,voice,captioned,activate,detail;
};
struct Scroll { float height,position; bool changed; };
struct Reminder { Text title,time,notes; unsigned color; float hot; bool live,done; };
static_assert(sizeof(Notice)==96 && sizeof(Scroll)==12 && sizeof(Reminder)==64);
extern "C" {
Scroll lens_island_notice(Canvas,const Notice*) noexcept;
float lens_island_scroll_detail(float position,float height,int wheel) noexcept;
void lens_island_agent(Canvas,const void* image,WidgetRect,float alpha) noexcept;
void lens_island_reminders(Canvas,float w,float alpha,float hot,std::size_t more) noexcept;
WidgetRect lens_island_reminder(Canvas,float w,float alpha,std::size_t index,const Reminder*) noexcept;
}
} // namespace lume::platform::windows::island_paint
