#pragma once
#include "core/weather/weather_bridge.h"
#include "core/weather/weather_preferences.h"
#include <cstddef>
namespace lume::weather::bridge {
static_assert(sizeof(widget::Preferences)==32 && offsetof(widget::Preferences,panelColor)==8 &&
              offsetof(widget::Preferences,acrylic)==28);
struct Settings { widget::Preferences window; int style; Str city; };
struct Target { void* ctx; bool (*put)(void*,const Settings*); };
inline Settings Borrow(const Preferences& p) { return {p.window,p.style,Text(p.city)}; }
inline Target To(Preferences& p) {
    return {&p,[](void* ctx,const Settings* input) noexcept {
        try {
            *static_cast<Preferences*>(ctx)=Preferences{input->window,input->city.Copy(),input->style};
            return true;
        } catch (...) {return false;}
    }};
}
}
