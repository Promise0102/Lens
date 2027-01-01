#include "core/clock/clock_controller.h"
#include <utility>
namespace lume::clock {
static_assert(sizeof(Appearance)==40 && sizeof(Action)==24 && kStyleCount==12);
struct Runtime {
    ClockController* ctx;
    bool (*apply)(ClockController*,bool,Style,const Appearance*);
    bool (*save)(ClockController*,bool,Style,const Profiles*);
};
extern "C" int lens_clock_commit(const Runtime*,bool,Style,const Profiles*,const Action*);
ClockController::ClockController(settings::ClockSettings initial,IClockRuntime& runtime,Save save)
    :state_(std::move(initial)),runtime_(runtime),save_(std::move(save)){
    state_.style=StyleName(Shown(ParseStyle(state_.style)));
}
bool ClockController::Restore(){
    const bool ok=runtime_.Apply(state_.enabled,ParseStyle(state_.style),state_.Active());
    error_=ok?"":"runtime";
    return ok;
}
bool ClockController::Handle(Action action){
    if(action.type==ActionType::Center||action.type==ActionType::CenterHorizontal){
        if(!Running())return false;
        error_="";
        if(action.type==ActionType::Center)runtime_.Center();else runtime_.CenterHorizontally();
        return *error_=='\0';
    }
    const Runtime host{this,
        [](ClockController* self,bool enabled,Style style,const Appearance* p) noexcept {
            try{return self->runtime_.Apply(enabled,style,*p);}catch(...){return false;}
        },
        [](ClockController* self,bool enabled,Style style,const Profiles* profiles) noexcept {
            try{
                settings::ClockSettings next{enabled,StyleName(style),*profiles};
                if(!self->save_(next))return false;
                self->state_=std::move(next);
                return true;
            }catch(...){return false;}
        }};
    const auto profiles=state_.profiles;
    const int result=lens_clock_commit(&host,state_.enabled,ParseStyle(state_.style),&profiles,&action);
    if(result!=1)error_=result==0?"":result==2?"runtime":result==3?"save":"rollback";
    return result==0;
}
void ClockController::Shutdown(){runtime_.Shutdown();}
}
