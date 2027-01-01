#pragma once
#include "platform/windows/organizer/organizer_icons.h"
#include <windows.h>
#include <atomic>
#include <memory>
#include <new>
#include <string>

namespace lume::platform::windows::player_icon {
using Bitmap=std::shared_ptr<const WidgetBitmap>;
#if defined(LENS_SYNTHETIC_PLAYER_ICON)
Bitmap SyntheticBadge(const std::wstring& identity);
#endif

// Each in-flight extraction owns its cancellation token and the shared
// WidgetBitmap required by the existing out-of-process organizer reader.
// Rust owns the task, window target, identity validation and cache policy.
struct Ticket {std::atomic_bool cancelled{false};Bitmap image;};
struct Port {
    Ticket* (*open)() noexcept;
    bool (*read)(Ticket*,const wchar_t*,std::size_t) noexcept;
    void (*cancel)(Ticket*) noexcept;
    void (*release)(Ticket*) noexcept;
    bool synthetic;
};
struct State;
struct App {const char* data;std::size_t size;};
extern "C" {
void lens_badge_identity(App,void*,void(*)(void*,const wchar_t*,std::size_t)) noexcept;
State* lens_badge_new(Port) noexcept;
void lens_badge_drop(State*) noexcept;
void lens_badge_clear(State*) noexcept;
bool lens_badge_select(State*,HWND,UINT,App,bool*,Ticket**) noexcept;
Ticket* lens_badge_complete(State*) noexcept;
}

inline std::wstring Identity(const std::string& app) {
    std::wstring name;
    lens_badge_identity({app.data(),app.size()},&name,[](void* out,const wchar_t* value,std::size_t size) noexcept {
        try{static_cast<std::wstring*>(out)->assign(value,size);}catch(...){}
    });
    return name;
}
class Cache final {
    static bool Read(Ticket* task,const wchar_t* data,std::size_t size) noexcept {
        try {
#if defined(LENS_SYNTHETIC_PLAYER_ICON)
            task->image=SyntheticBadge(std::wstring(data,size));
#else
            task->image=ReadOrganizerIcon(std::wstring(data,size),task->cancelled,128);
#endif
            return task->image!=nullptr;
        } catch(...) {return false;}
    }
    static constexpr Port api{
        []()noexcept{return new(std::nothrow) Ticket;},Read,
        [](Ticket* task)noexcept{task->cancelled=true;},
        [](Ticket* task)noexcept{delete task;},
#if defined(LENS_SYNTHETIC_PLAYER_ICON)
        true
#else
        false
#endif
    };
    std::unique_ptr<State,decltype(&lens_badge_drop)> state_{lens_badge_new(api),lens_badge_drop};
    Bitmap icon_;
    bool netease_=false;
public:
    void Clear(){lens_badge_clear(state_.get());icon_.reset();netease_=false;}
    const Bitmap& Image()const{return icon_;}
    bool NetEase()const{return netease_;}
    bool Complete(){
        const auto task=lens_badge_complete(state_.get());
        if(!task)return false;
        icon_=task->image;
        return true;
    }
    void Select(HWND window,UINT message,const std::string& app){
        Ticket* ticket=nullptr;
        if(lens_badge_select(state_.get(),window,message,{app.data(),app.size()},&netease_,&ticket))
            icon_=ticket?ticket->image:nullptr;
    }
};
} // namespace lume::platform::windows::player_icon
