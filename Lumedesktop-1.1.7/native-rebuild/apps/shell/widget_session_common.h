#pragma once
#include "core/ui/page_bridge.h"
#include "core/widget/widget_bridge.h"
#include "platform/windows/material/widget_material_runtime.h"
#include "platform/windows/widget_ui/native_widget_window.h"
#include "platform/windows/widget_ui/widget_paint.h"
#include <optional>
#include <string>

namespace lume::shell::widget_session {
using widget::bridge::Str;
using widget::bridge::Text;
using platform::windows::WidgetAction;
using platform::windows::widget_paint::Wide;
using platform::windows::widget_paint::Writer;
using platform::windows::widget_paint::Borrow;
using platform::windows::widget_paint::To;
using Window=widget::Preferences;
struct StateFields {
    const char* type;
    bool enabled,running,locked;
    const char* material;
    platform::windows::WidgetMaterialState materialState;
    widget::LoadState loadState;
    const std::wstring& error;
    int width,height;
    bool applied,saved;
};
struct Fields{
    Str type;bool enabled,running,locked;Str material;
    platform::windows::WidgetMaterialState materialState;
    widget::LoadState loadState;
    Wide error;int width,height;bool applied,saved;
};
struct Runtime {
    void* ctx;
    bool (*run)(void*,const Window*,bool);
    bool (*save)(void*,const Window*);
    void (*bounds)(void*,Window*);
    bool (*layer)(void*);
};
extern "C" {
void lens_widget_state(const Fields*,Wide,Writer);
const char* lens_widget_material(const Window*,bool);
bool lens_widget_action(WidgetAction,Window*,const Window*,widget::Limits,bool);
void lens_widget_fit(Window*,widget::Limits,bool);
ui::PageCommand lens_widget_selection(Str,WidgetAction);
int lens_widget_page(Str,ui::PageCommand,Window*,widget::Limits,bool);
int lens_widget_scroll_input(bool,unsigned,unsigned,int,float,float*);
unsigned lens_widget_midnight(unsigned,unsigned,unsigned,unsigned);
bool lens_widget_apply(const Runtime*,const Window*,Window*,widget::Limits,bool,Writer);
}
inline const char* Material(const Window& w,bool solid=false){return lens_widget_material(&w,solid);}
inline std::wstring StateJson(const StateFields& f,std::wstring_view extra={}){
    const Fields fields{Text(f.type),f.enabled,f.running,f.locked,Text(f.material),f.materialState,f.loadState,
        Borrow(f.error),f.width,f.height,f.applied,f.saved};
    std::wstring s;
    lens_widget_state(&fields,Borrow(extra),To(&s));return s;
}
inline std::optional<Window> ActionPreferences(WidgetAction id,Window current,const Window& bounds,widget::Limits limits,bool solid){
    if(!lens_widget_action(id,&current,&bounds,limits,solid))return {};
    return current;
}
inline Window Fit(Window w,widget::Limits limits,bool square){lens_widget_fit(&w,limits,square);return w;}
inline ui::PageCommand Selection(const char* type,WidgetAction id){return lens_widget_selection(Text(type),id);}
inline int Page(const char* type,ui::PageCommand id,Window& w,widget::Limits limits,bool square=false){
    return lens_widget_page(Text(type),id,&w,limits,square);
}
// Only local copies cross the boundary. Native calls can trigger a synchronous
// paint or a callback into the shell while the candidate is being applied.
template<class Run,class Save>
bool Apply(platform::windows::NativeWidgetWindow& window,Window& current,Window next,widget::Limits limits,
           widget::LoadState& state,bool& applying,std::wstring& error,bool reportRollback,Run run,Save save){
    struct Port{platform::windows::NativeWidgetWindow& window;Run& run;Save& save;};
    Port p{window,run,save};
    const Runtime host{&p,
        [](void* ctx,const Window* w,bool rollback) noexcept {
            try{return static_cast<Port*>(ctx)->run(*w,rollback);}catch(...){return false;}
        },
        [](void* ctx,const Window* w) noexcept {
            try{return static_cast<Port*>(ctx)->save(*w);}catch(...){return false;}
        },
        [](void* ctx,Window* w) noexcept {*w=static_cast<Port*>(ctx)->window.PreferredBounds();},
        [](void* ctx) noexcept {return static_cast<Port*>(ctx)->window.PlacementFailed();}};
    const auto old=current;
    applying=true;
    const bool ok=lens_widget_apply(&host,&old,&next,limits,reportRollback,To(&error));
    if(ok){current=next;state=widget::LoadState::Loaded;}
    applying=false;
    return ok;
}
}
