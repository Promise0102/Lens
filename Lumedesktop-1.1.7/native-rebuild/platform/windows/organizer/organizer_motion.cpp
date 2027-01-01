#include "platform/windows/organizer/organizer_motion.h"

namespace lume::platform::windows {
namespace organizer_native {
using namespace organizer::ffi;
struct Input {
    Text collection;
    View<Text> ids;
    View<OrganizerCell> cells;
    View<Text> dragged;
    Text primary;
    WidgetRect viewport;
    OrganizerPoint pointer,offset;
    std::size_t count;
    float elapsed;
    int scale;
    bool reduced,external,hasPointer,list;
};
struct Output {
    View<OrganizerMotionCell> cells;
    View<WidgetRect> slots;
    std::size_t count;
    float feedback;
    bool external,active;
};
static_assert(sizeof(Input)==136 && sizeof(Output)==48 && sizeof(OrganizerMotionCell)==40);
extern "C" Motion* lens_organizer_motion_new() noexcept;
extern "C" Output lens_organizer_motion(Motion*,const Input*) noexcept;
}
const OrganizerMotionFrame& OrganizerMotion::Update(const organizer::Collection& collection,const OrganizerLayout& layout,
    const std::optional<OrganizerPoint>& pointer,const std::vector<std::string>& dragged,
    std::string_view primary,OrganizerPoint offset,float dt,bool reducedMotion,bool external,std::size_t externalCount,std::optional<WidgetRect> marquee){
    if(layout.collapsed){Reset();return frame_;}
    if(!motion_)motion_.reset(organizer_native::lens_organizer_motion_new());
    using namespace organizer::ffi;
    ids_.clear();ids_.reserve(collection.items.size());
    for(const auto& item:collection.items)ids_.push_back(Bytes(item.id));
    held_.clear();held_.reserve(dragged.size());
    for(const auto& id:dragged)held_.push_back(Bytes(id));
    const organizer_native::Input input{Bytes(collection.id),Span(ids_),Span(layout.cells),Span(held_),
        Bytes(primary),layout.viewport,pointer.value_or(OrganizerPoint{}),offset,externalCount,dt,
        collection.iconScale,reducedMotion,external,pointer.has_value(),collection.layout==organizer::Layout::List};
    // Output slices are borrowed until the next update or reset.
    const auto f=organizer_native::lens_organizer_motion(motion_.get(),&input);
    ids_.clear();held_.clear();
    frame_.cells.assign(f.cells.begin(),f.cells.end());
    frame_.slots.assign(f.slots.begin(),f.slots.end());
    frame_.external=f.external;frame_.count=f.count;frame_.feedback=f.feedback;frame_.marquee=marquee;
    active_=f.active;
    return frame_;
}
bool OrganizerMotion::Active()const{return active_;}
void OrganizerMotion::Reset(){
    motion_.reset();frame_={};active_=false;
}
}
