#pragma once
#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <string>
#include <utility>
#include <vector>

namespace lume::paste {
inline constexpr int DefaultLimit=5,MinLimit=1,MaxLimit=50;
inline constexpr int ClampLimit(int limit){return std::clamp(limit,MinLimit,MaxLimit);}
inline constexpr std::size_t TextLimit=65536;
inline constexpr std::uint64_t HoldMs=360;
inline void Wipe(std::wstring& text){
    volatile wchar_t* data=text.data();
    for(std::size_t i=0;i<text.size();++i)data[i]=0;
    text.clear();
}
inline void Trim(std::vector<std::wstring>& entries,std::size_t size){
    while(entries.size()>size){Wipe(entries.back());entries.pop_back();}
}
inline bool Keep(std::vector<std::wstring>& entries,std::wstring value,int limit=DefaultLimit){
    if(value.empty()||value.size()>TextLimit||value.find_first_not_of(L" \r\n\t")==value.npos)return false;
    auto found=std::find(entries.begin(),entries.end(),value);
    if(found!=entries.end()){Wipe(*found);entries.erase(found);}
    Trim(entries,static_cast<std::size_t>(ClampLimit(limit)-1));
    entries.insert(entries.begin(),std::move(value));return true;
}
// Key repeats are not presses. Selection remains live after V-up and
// commits once, even if the user releases Ctrl before releasing V.
enum class Effect {None, Show, ShortPaste, Insert, Cancel};
struct Selection {
    std::uint64_t since=0;
    std::size_t count=0,index=0;
    int wheelRemainder=0;
    bool active=false,held=false,showing=false;
    void Begin(std::uint64_t now,std::size_t size,bool current=true){
        *this={};since=now;count=std::min<std::size_t>(MaxLimit,size);active=held=true;
        index=current&&count?0:count;
    }
    Effect End(Effect action){active=held=showing=false;return action;}
    Effect Cancel(){return End(Effect::Cancel);}
    Effect Tick(std::uint64_t now,bool ctrl) {
        if(!active)return Effect::None;
        if(now-since>30000)return Cancel();
        if(!showing&&held&&ctrl&&now-since>=HoldMs){showing=true;return Effect::Show;}
        return Effect::None;
    }
    Effect PressV(bool ctrl){
        if(!active||held||!ctrl)return Effect::None;
        held=true;wheelRemainder=0;
        if(!showing||!count)return Effect::None;
        index=index>=count?0:(index+1)%count;return Effect::Show;
    }
    // Windows wheel deltas are signed multiples or fractions of 120. Keep
    // the remainder within one chord, and support several notches per event.
    Effect Wheel(int delta,bool ctrl){
        if(!active||!showing||!ctrl||!count||!delta)return Effect::None;
        const auto total=static_cast<std::int64_t>(wheelRemainder)+delta;
        wheelRemainder=static_cast<int>(total%120);
        const auto steps=total/120;
        if(!steps)return Effect::None;
        const auto n=static_cast<std::int64_t>(count);
        // With no preselection, down selects the first row, up the last.
        const auto start=index<count?static_cast<std::int64_t>(index):(steps<0?-1:0);
        const auto next=static_cast<std::size_t>(((start-steps)%n+n)%n);
        if(next==index)return Effect::None;
        index=next;return Effect::Show;
    }
    Effect ReleaseV(bool ctrl){
        if(!active||!held)return Effect::None;
        held=false;
        if(!showing)return End(Effect::ShortPaste);
        return ctrl?Effect::None:End(index<count?Effect::Insert:Effect::Cancel);
    }
    Effect ReleaseCtrl(){
        if(!active||held)return Effect::None;
        return End(!showing?Effect::ShortPaste:index<count?Effect::Insert:Effect::Cancel);
    }
};
}
