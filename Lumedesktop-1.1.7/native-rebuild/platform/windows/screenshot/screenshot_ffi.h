#pragma once
#include "platform/windows/screenshot/screenshot_image.h"

namespace lume::screenshot::ffi {
struct Editor;
struct Surface {int width,height;std::uint32_t* data;std::size_t len;};
using Pixels=View<std::uint32_t>;
inline Surface Write(platform::windows::capture::Image& image){
    return {image.width,image.height,image.pixels.data(),image.pixels.size()};
}
inline Pixels Read(const platform::windows::capture::Image& image){return {image.pixels.data(),image.pixels.size()};}
struct Controls {
    int strengthMin,strengthMax,strokeMin,strokeMax,digits,textLimit;
    std::uint32_t background,foreground;
};
struct OptionButton {Rect area;int id;};
struct Layout {
    Rect toolbar,options,popup,strength,buttons[13];
    OptionButton choices[30];
    int count;
    Rect controls[6];
    float ui;
    int fontHeight,itemHeight;
};
struct State {
    Rect selection;
    Style style;
    int family,stroke,strength;
    float scale;
    bool busy,exportable;
};
enum class Event {Down,Motion,Up,CaptureLost,Command,Key,RightClick,DoubleClick,Wheel,
                  CloseSize,Color,Family,FontSize,Arrow,Strength,Stroke,Numeric,Dpi,Export,PinLimit,ControlKey,EditKey};
enum Action : unsigned {Paint=1,Refresh=2,Capture=4,Release=8,Stop=16,UpdateText=32,Choose=64,
                        FinishText=128,CancelText=256,ResizeText=512,SyncSlider=1024,
                        SyncValue=2048,Again=4096,Skip=8192};
struct Effect {unsigned flags;Rect dirty,edit;int output;};
struct Cursor {int size;unsigned char andMask[1568],xorMask[1568];};
enum class DrawKind {Background,Border,Oval,Box,Disk,Line,Icon,Label,Font,Curve,Polygon,Shaft};
struct FloatPoint {float x,y;};
struct Draw {
    DrawKind kind;
    std::uint32_t argb;
    float x,y,w,h,size;
    int code;
    View<FloatPoint> points;
    View<wchar_t> text;
};
struct Canvas {void* context;bool (*emit)(void*,const Draw*);};
static_assert(sizeof(Layout)==984 && sizeof(State)==64 && sizeof(Effect)==40 && sizeof(Draw)==64);
extern "C" {
    Controls lens_shot_controls();
    Editor* lens_shot_new();
    void lens_shot_free(Editor*);
    void lens_shot_reset(Editor*,Rect);
    State lens_shot_state(const Editor*);
    void lens_shot_layout(Editor*,Rect,Layout*);
    Effect lens_shot_event(Editor*,Event,Point,int);
    void lens_shot_text(Editor*,View<wchar_t>);
    Point lens_shot_measure(const Editor*,Point,float,float);
    bool lens_shot_mark(const Editor*,int,Mark*);
    Rect lens_shot_dirty(const Editor*,Rect);
    int lens_shot_cursor(const Editor*,Point);
    void lens_shot_brush_cursor(int,Cursor*);
    int lens_shot_pin_key(int,bool);
    Point lens_shot_zoom(Point,float*,int);
    const wchar_t* lens_shot_label(int,int);
    bool lens_shot_dimensions(int,int);
    Rect lens_shot_crop_rect(int,int,Rect);
    bool lens_shot_crop(Pixels,int,int,Rect,Surface);
    bool lens_shot_dim(Surface);
    bool lens_shot_restore(Surface,Pixels,Pixels,Rect,Rect);
    Rect lens_shot_damage(Mark,Rect,float,float);
    bool lens_shot_filter(Surface,Pixels,Mark,Rect);
    bool lens_shot_outline(Surface,Pixels,float,std::uint32_t);
    void lens_shot_vector(Mark,Canvas);
    void lens_shot_overlay(const Editor*,Rect,Canvas);
}
}
