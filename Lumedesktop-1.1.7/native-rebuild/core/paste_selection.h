#pragma once
#include "paste_ffi.h"
#include <algorithm>
#include <string>
#include <utility>
#include <vector>

namespace lume::paste {
inline constexpr auto& DefaultLimit=lens_paste_default_limit;
inline constexpr auto& MinLimit=lens_paste_min_limit;
inline constexpr auto& MaxLimit=lens_paste_max_limit;
inline constexpr auto& TextLimit=lens_paste_text_limit;
inline constexpr auto& HoldMs=lens_paste_hold_ms;
inline int ClampLimit(int limit){return lens_paste_clamp_limit(limit);}
inline void Wipe(std::wstring& text){
    volatile wchar_t* data=text.data();
    for(std::size_t i=0;i<text.size();++i)data[i]=0;
    text.clear();
}
inline void Trim(std::vector<std::wstring>& entries,std::size_t size){
    while(entries.size()>size){Wipe(entries.back());entries.pop_back();}
}
inline bool Keep(std::vector<std::wstring>& entries,std::wstring value,int limit=DefaultLimit){
    const auto plan=lens_paste_retention({value.data(),value.size()},limit,entries.data(),entries.size(),
        [](const void* rows,std::size_t index) noexcept -> Text {
            const auto& row=static_cast<const std::wstring*>(rows)[index];
            return {row.data(),row.size()};
        });
    if(!plan.capacity){Wipe(value);return false;}
    if(plan.duplicate<entries.size()){
        Wipe(entries[plan.duplicate]);
        entries.erase(entries.begin()+static_cast<std::ptrdiff_t>(plan.duplicate));
    }
    Trim(entries,plan.capacity-1);
    entries.insert(entries.begin(),std::move(value));return true;
}
struct Selection {
    std::uint64_t since=0;
    std::size_t count=0,index=0;
    int wheelRemainder=0;
    bool active=false,held=false,showing=false;
    void Begin(std::uint64_t now,std::size_t size,bool current=true){lens_paste_begin(this,now,size,current);}
    void Refresh(std::size_t size,bool current){lens_paste_refresh(this,size,current);}
    Effect Cancel(){return lens_paste_cancel(this);}
    Effect Tick(std::uint64_t now,bool ctrl){return lens_paste_tick(this,now,ctrl);}
    Effect PressV(bool ctrl){return lens_paste_press_v(this,ctrl);}
    Effect Wheel(int delta,bool ctrl){return lens_paste_wheel(this,delta,ctrl);}
    Effect ReleaseV(bool ctrl){return lens_paste_release_v(this,ctrl);}
    Effect ReleaseCtrl(){return lens_paste_release_ctrl(this);}
};
static_assert(sizeof(Selection)==16+2*sizeof(std::size_t));
static_assert(offsetof(Selection,count)==8&&offsetof(Selection,index)==8+sizeof(std::size_t));
static_assert(offsetof(Selection,wheelRemainder)==8+2*sizeof(std::size_t));
static_assert(offsetof(Selection,active)==12+2*sizeof(std::size_t));
static_assert(offsetof(Selection,showing)==14+2*sizeof(std::size_t));
}
