#pragma once
#include "apps/shell/balanced_game_policy.h"

namespace lume::shell::render {
using game::Scope;
using platform::windows::window_layer::Context;
using platform::windows::window_layer::RenderPlan;

// A program may match more than one condition. Most-specific window rules
// have already won in lens-core. Power and playback are independent budgets.
struct Environment {
    Scope audio=Scope::Keep, displayOff=Scope::Keep, battery=Scope::Keep;
    void Configure(const application_settings::Preferences::PerformanceSettings& p) noexcept {
        audio=game::Parse(p.audioBehavior);
        displayOff=game::Parse(p.displayOffBehavior);
        battery=game::Parse(p.batteryBehavior);
    }
};
inline void Add(std::vector<RECT>& list,const RECT& monitor){
    if(IsRectEmpty(&monitor))return;
    for(const auto& item:list)if(EqualRect(&item,&monitor))return;
    list.push_back(monitor);
}
inline RenderPlan Resolve(const Context& state,game::Choice window,const Environment& env,
    bool battery,bool displayOff,const std::vector<RECT>& audible,const RECT& fallback){
    RenderPlan result;
    result.active=true;
    if(state.captureOverlay){result.skipCoverage=true;return result;}
    const auto& screen=IsRectEmpty(&state.display)?fallback:state.display;
    // A full or maximized foreground must not silently re-enter the legacy
    // "covered means release" path when the user selects Keep running.
    result.skipCoverage=state.desktop || state.foreignForeground || state.exclusive ||
        !state.fullscreen.empty() || window.explicitRule;
    if(window.scope==Scope::All) {
        if(window.hide)result.hideAll=true;
        else if(window.explicitRule)result.all=true;
        else result.foregroundAll=true;
    }else if(window.scope==Scope::Monitor) {
        if(window.hide) {
            for(const auto& item:state.fullscreen) Add(result.hidden,item);
            if(result.hidden.empty())Add(result.hidden,screen);
        }else if(window.explicitRule)Add(result.paused,screen);
        else result.foregroundScreen=screen;
    }
    if(battery) {
        if(env.battery==Scope::All)result.all=true;
        else if(env.battery==Scope::Monitor)Add(result.paused,screen);
    }
    if(!audible.empty()){
        if(env.audio==Scope::All)result.all=true;
        else if(env.audio==Scope::Monitor)for(const auto& output:audible)
            Add(result.paused,IsRectEmpty(&output)?screen:output);
    }
    // GUID_CONSOLE_DISPLAY_STATE reports the whole console, never a specific
    // monitor. In its OFF state all display surfaces in this session sleep.
    if(displayOff && env.displayOff!=Scope::Keep)result.all=true;
    if(result.HasSoftPause() || result.hideAll || !result.hidden.empty())
        result.skipCoverage=true;
    return result;
}
} // namespace lume::shell::render
