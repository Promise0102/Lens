#pragma once
#include <algorithm>
#include <cstdint>
#include <limits>
#include <memory>
#include <string>
#include <vector>

namespace lume::screenshot {
struct Point { int x=0,y=0; };
struct Rect {
    int left=0,top=0,right=0,bottom=0;
    int Width()const{return right-left;} int Height()const{return bottom-top;}
    bool Contains(Point p)const{return p.x>=left&&p.x<right&&p.y>=top&&p.y<bottom;}
    bool Valid()const{return Width()>1&&Height()>1;}
    bool operator==(const Rect& r)const{return left==r.left&&top==r.top&&right==r.right&&bottom==r.bottom;}
};
enum Handle { None=0,Left=1,Top=2,Right=4,Bottom=8,Move=16 };
enum class Tool { Select,Shape,Arrow,Pen,Marker,Mosaic,Text,Eraser };
struct Annotation {
    Tool tool=Tool::Pen;
    std::vector<Point> points;
    std::wstring text;
    std::uint32_t color=0xef4444;
    int width=3,variant=0;
    std::wstring fontFamily=L"Microsoft YaHei UI";
    int fontSize=0,brushSize=0;
    bool bold=false,italic=false,outline=false;
};

// Borrowed vectors and UTF-16 are valid until the next model mutation.
// No STL object or allocator crosses the Rust boundary.
namespace ffi {
template<class T> struct View { const T* ptr; std::size_t len; };
struct Style {
    Tool tool;
    std::uint32_t color;
    int width,variant,size,brush;
    bool bold,italic,outline;
};
struct Mark {
    Style style;
    View<Point> points;
    View<wchar_t> text,family;
};
static_assert(sizeof(Style)==28 && sizeof(Mark)==80 && sizeof(wchar_t)==2);
inline Mark Borrow(const Annotation& a) {
    return {{a.tool,a.color,a.width,a.variant,a.fontSize,a.brushSize,a.bold,a.italic,a.outline},
        {a.points.data(),a.points.size()},{a.text.data(),a.text.size()},{a.fontFamily.data(),a.fontFamily.size()}};
}
inline Annotation Copy(const Mark& a){
    const auto& s=a.style;
    Annotation result;
    result.tool=s.tool;result.color=s.color;result.width=s.width;result.variant=s.variant;
    result.fontSize=s.size;result.brushSize=s.brush;result.bold=s.bold;result.italic=s.italic;result.outline=s.outline;
    if(a.points.len)result.points.assign(a.points.ptr,a.points.ptr+a.points.len);
    if(a.text.len)result.text.assign(a.text.ptr,a.text.len);
    if(a.family.len)result.fontFamily.assign(a.family.ptr,a.family.len);else result.fontFamily.clear();
    return result;
}
struct HistoryHandle;
extern "C" {
    Rect lens_shot_normalize(Point,Point);
    Point lens_shot_clamp(Point,Rect);
    Rect lens_shot_constrain(Rect,Rect);
    int lens_shot_handle(Rect,Point,int);
    Rect lens_shot_drag(Rect,int,Point,Rect);
    Rect lens_shot_toolbar(Rect,Rect,int,int,int);
    double lens_shot_distance(Point,Point,Point);
    int lens_shot_radius(int);
    int lens_shot_brush(Style);
    double lens_shot_font(Style);
    bool lens_shot_hit(Mark,Point,int);
    HistoryHandle* lens_shot_history_new();
    void lens_shot_history_free(HistoryHandle*);
    bool lens_shot_history_edit(HistoryHandle*,Mark,bool);
    bool lens_shot_history_control(HistoryHandle*,int);
    bool lens_shot_item(const HistoryHandle*,std::size_t,Mark*);
}
}
inline Rect Normalize(Point a,Point b){return ffi::lens_shot_normalize(a,b);}
inline Point Clamp(Point p,Rect b){return ffi::lens_shot_clamp(p,b);}
inline Rect Constrain(Rect r,Rect b){return ffi::lens_shot_constrain(r,b);}
inline int HitHandle(Rect r,Point p,int t){return ffi::lens_shot_handle(r,p,t);}
inline Rect Drag(Rect r,int h,Point d,Rect b){return ffi::lens_shot_drag(r,h,d,b);}
inline Rect ToolbarBounds(Rect s,Rect b,int w,int h,int gap){return ffi::lens_shot_toolbar(s,b,w,h,gap);}
inline double SegmentDistance(Point p,Point a,Point b){return ffi::lens_shot_distance(p,a,b);}
inline int MosaicBrushRadius(int w){return ffi::lens_shot_radius(w);}
inline int AnnotationBrushRadius(const Annotation& a){return ffi::lens_shot_brush(ffi::Borrow(a).style);}
inline double AnnotationFontSize(const Annotation& a){return ffi::lens_shot_font(ffi::Borrow(a).style);}
inline bool Hit(const Annotation& a,Point p,int r){return ffi::lens_shot_hit(ffi::Borrow(a),p,r);}

class History {
    using HandlePtr=std::unique_ptr<ffi::HistoryHandle,decltype(&ffi::lens_shot_history_free)>;
    HandlePtr handle_{ffi::lens_shot_history_new(),ffi::lens_shot_history_free};
    mutable std::vector<Annotation> items_;
    mutable bool current_=false;
public:
    const std::vector<Annotation>& Items()const{
        if(!current_){
            items_.clear();ffi::Mark a{};
            while(ffi::lens_shot_item(handle_.get(),items_.size(),&a))items_.push_back(ffi::Copy(a));
            current_=true;
        }
        return items_;
    }
    bool Add(const Annotation& a){current_=false;return ffi::lens_shot_history_edit(handle_.get(),ffi::Borrow(a),false);}
    bool UpdateLast(const Annotation& a){current_=false;return ffi::lens_shot_history_edit(handle_.get(),ffi::Borrow(a),true);}
    bool CanUndo()const{return ffi::lens_shot_history_control(handle_.get(),0);}
    bool CanRedo()const{return ffi::lens_shot_history_control(handle_.get(),1);}
    bool Undo(){current_=false;return ffi::lens_shot_history_control(handle_.get(),2);}
    bool Redo(){current_=false;return ffi::lens_shot_history_control(handle_.get(),3);}
    void Clear(){current_=false;ffi::lens_shot_history_control(handle_.get(),4);}
};
}
