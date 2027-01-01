#include "core/organizer/organizer_interaction.h"
#include "core/organizer/organizer_ffi.h"
#include <algorithm>

namespace lume::organizer {
namespace {
using namespace ffi;
enum class Event {Select, All, Reconcile, BeginDrag, MoveBefore};
struct Input {
    View<Text> visible,selected;
    Text anchor,id;
    bool control,shift,preserve;
};
struct Result {
    std::vector<std::string>& ids;
    std::string* anchor;
};
extern "C" bool lens_organizer_selection(const Input*,Event,void*,bool(*)(void*,View<Text>,Text)) noexcept;
bool Receive(void* ptr,View<Text> rows,Text anchor) noexcept{
    try{
        auto& out=*static_cast<Result*>(ptr);
        auto next=Unpack(rows);
        if(out.anchor)*out.anchor=Copy(anchor);
        out.ids=std::move(next);return true;
    }catch(...){return false;}
}
bool Apply(Event event,const std::vector<std::string>& visible,const std::vector<std::string>& selected,
    Result out,std::string_view id={},bool control=false,bool shift=false,bool preserve=false){
    const auto order=Strings(visible),ids=Strings(selected);
    const Input input{Span(order),Span(ids),out.anchor?Bytes(*out.anchor):Text{},Bytes(id),control,shift,preserve};
    return lens_organizer_selection(&input,event,&out,Receive);
}
}
bool Interaction::IsSelected(std::string_view id)const{
    return std::find(selected_.begin(),selected_.end(),id)!=selected_.end();
}
void Interaction::Select(const std::vector<std::string>& visible,std::string_view id,
    bool control,bool shift,bool preserve){
    Apply(Event::Select,visible,selected_,{selected_,&anchor_},id,control,shift,preserve);
}
void Interaction::SelectAll(const std::vector<std::string>& visible){
    Apply(Event::All,visible,{},{selected_,&anchor_});
}
void Interaction::Clear(){selected_.clear();anchor_.clear();}
void Interaction::Reconcile(const std::vector<std::string>& visible){
    Apply(Event::Reconcile,visible,selected_,{selected_,&anchor_});
    if(dragging_&&visible!=dragOrigin_)EndDrag();
}
bool Interaction::BeginDrag(const std::vector<std::string>& order,std::string_view grabbed){
    EndDrag();
    if(!Apply(Event::BeginDrag,order,selected_,{selected_,&anchor_},grabbed))return false;
    dragged_=selected_;preview_=order;dragOrigin_=order;dragging_=true;return true;
}
void Interaction::MoveBefore(std::optional<std::string> before){
    if(dragging_)Apply(Event::MoveBefore,preview_,dragged_,{preview_,nullptr},before.value_or(""),false,false,before.has_value());
}
void Interaction::EndDrag(){dragging_=false;dragged_.clear();preview_.clear();dragOrigin_.clear();}
}
