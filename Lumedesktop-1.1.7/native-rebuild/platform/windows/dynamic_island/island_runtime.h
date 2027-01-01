#pragma once
#include "platform/windows/dynamic_island/island_paint.h"
namespace lume::platform::windows::island_runtime {
enum class Layer : unsigned { Destinations,Notice,Compact,Workspace,Music,Reminder,History,Radar,Tools,Navigation };
struct Scene {
    void* ctx;
    void (*layer)(void*,Layer,float,float,float,float) noexcept;
    island_paint::Tabs tabs;
    float w,h,expansion,tuck,fade;
    int direction;
    float reveal,copyInk,historyInk;
    bool link,copy,notice,detail,expanded,workspace,english;
};
struct Timer {
    ULONGLONG now,start,exit;
    double arrivalAge;
    unsigned arrivals,page;
    bool link,captured,expanded,animating,escape;
    bool balanced,blocked,fullscreen,suppressed,visible;
    bool flip,flipping,finished,pulse,caption,changed;
    bool mayOpen,mayClose,notice,message,detail,hovered;
};
enum class Effect : unsigned {
    None,Tick,QuietTick,ClockTick,Frame,Expand,Collapse,Animate,Idle,Exit,
    Content,StopFlip,ClearCopy,Retry,ClearArrival,ClearStage,CancelDrag,MoveDrag,CloseLink,StopMessage,Dismiss
};
struct Plan { Effect effect;unsigned rearm;bool kill,place; };
struct Message {float enter,leave;};
static_assert(sizeof(Scene)==72&&offsetof(Scene,link)==60&&sizeof(Timer)==64&&sizeof(Plan)==12);
// The view retains one resource lease per slot. Only placement, timing and
// equality masks cross the ABI. Slot 11 means no currently visible card.
struct Mailbox {
    ULONGLONG expires[11]{};
    unsigned transient{};
    std::uint8_t pending[10]{},count{},active=11;
};
struct Offer {
    std::size_t id,title,key;
    unsigned duration,sameId,sameGroup;
    bool detail,voiced,message,immediate,requireImmediate,reminder;
};
enum class Change:unsigned {Reject,Queue,Present,Interrupt,Replace,Refresh};
struct NoticePlan {unsigned keep,write;Change change;unsigned duration,body,title;};
struct Capture {
    DWORD sequence,last,local,shared,quiet;
    unsigned retries;
    bool popup,expanded,notice;
};
enum class Read : unsigned {Ignore,Own,Request,Wait,Excluded,Unsupported,Ready};
struct Decision {Read op;unsigned retries,retryMs;bool notify;};
static_assert(sizeof(Mailbox)==104&&sizeof(Offer)==48&&sizeof(NoticePlan)==24);
static_assert(sizeof(Capture)==28&&sizeof(Decision)==16);
struct MeterView {
    bool preview,window,visible,compactMeter,expandedMeter,expanded,systemPage,obscured;
};
static_assert(sizeof(MeterView)==8);
enum class Sampling : unsigned { Release, Sleep, Sample };
extern "C" {
Sampling lens_island_sampling(const MeterView*) noexcept;
NoticePlan lens_island_popup_offer(Mailbox*,Offer,ULONGLONG) noexcept;
unsigned lens_island_popup_filter(Mailbox*,unsigned remove) noexcept;
unsigned lens_island_popup_advance(Mailbox*,bool clear,bool window,bool suppressed,void*,ULONGLONG (*)() noexcept,bool (*)(void*) noexcept) noexcept;
Decision lens_island_clipboard(const Capture*,unsigned status) noexcept;
float lens_island_scene(island_paint::Canvas,const Scene*) noexcept;
Plan lens_island_timer(UINT_PTR,const Timer*) noexcept;
Message lens_island_message(ULONGLONG,ULONGLONG,ULONGLONG) noexcept;
}
}
