#pragma once
#include "platform/windows/organizer/organizer_view.h"
#include <string_view>
#include <memory>
#include "core/organizer/organizer_ffi.h"

namespace lume::platform::windows {
struct OrganizerPoint { float x=0,y=0; };
struct OrganizerMotionCell {
    std::size_t index=0;
    WidgetRect bounds;
    float scale=1,lift=0;
    bool floating=false;
};
struct OrganizerMotionFrame {
    // index 始终指向本次 Collection；拖动主项排在最后，陪衬最多两个。
    std::vector<OrganizerMotionCell> cells;
    // 来自预览布局的目标格位，不参与命中或重新计算插入位置。
    std::vector<WidgetRect> slots;
    bool external=false;
    std::size_t count=0;
    float feedback=0;
    std::optional<WidgetRect> marquee;
};
namespace organizer_native {
struct Motion;
extern "C" void lens_organizer_motion_free(Motion*) noexcept;
}
class OrganizerMotion {
public:
    // 所有坐标均为 DIP；pointer/offset 直接决定主拖动项左上角，不经过弹簧。
    const OrganizerMotionFrame& Update(const organizer::Collection&,const OrganizerLayout&,
        const std::optional<OrganizerPoint>& pointer,const std::vector<std::string>& dragged,
        std::string_view primary,OrganizerPoint offset,float dt,bool reducedMotion,
        bool external=false,std::size_t externalCount=0,std::optional<WidgetRect> marquee={});
    // 仅未收敛的弹簧需要定时器；静止悬停、拖动和外部提示均会停止。
    bool Active()const;
    void Reset();
private:
    std::unique_ptr<organizer_native::Motion,decltype(&organizer_native::lens_organizer_motion_free)>
        motion_{nullptr,organizer_native::lens_organizer_motion_free};
    std::vector<organizer::ffi::Text> ids_,held_;
    OrganizerMotionFrame frame_;
    bool active_=false;
};
}
