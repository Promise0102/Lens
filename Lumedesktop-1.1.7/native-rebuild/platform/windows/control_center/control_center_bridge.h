#pragma once
#include "core/widget/widget_bridge.h"
#include "platform/windows/control_center/peripheral_power.h"
#include "platform/windows/widget_ui/widget_paint.h"
#include <memory>

namespace lume::platform::windows::control_center {
using widget::bridge::Sink;
using widget::bridge::Str;
using widget::bridge::Text;
using widget::bridge::To;
struct Center;
struct DeviceWorker;
enum class Operation {Wifi,Bluetooth,Airplane,Volume,Mute,Output,Brightness,Scan,Disconnect,Connect,Connected,Forget,Pair,Pending};
enum class Query {System,Networks,Devices};
struct Devices {
    void* context;
    int (*perform)(void*,Operation,Str,int);
    bool (*read)(void*,Query,Str,bool,Sink);
    std::uint64_t (*now)();
};
static_assert(sizeof(Devices)==32);
extern "C" DeviceWorker* lens_center_worker_new();
extern "C" void lens_center_worker_free(DeviceWorker*);
extern "C" bool lens_center_job(DeviceWorker*,const Devices*,std::uint64_t,bool,Str,Str,Sink);
struct Queue {
    void* context;
    bool (*push)(void*,Str,Str);
    Sink ssid;
};
struct Effects {
    bool redraw,place,animate,capture,release,track,bluetooth,battery,close,password;
    std::uint8_t settings;
    std::uint32_t checkMs;
};
struct Status {
    int height;
    float opacity,slide;
    bool cached,bluetooth,battery;
};
struct Frame {bool moving,redraw,done;};
enum class Input { Down,Move,Leave,Up,Cancel,Wheel,Key,Display,Refresh,SettingsFailed };
struct Reading {
    widget_paint::Wide name;
    PeripheralState state;
    int percent,receiver,last;
    explicit Reading(const Accessory& a)
        :name(widget_paint::Borrow(a.name)),state(a.state),percent(a.percent),receiver(a.receiverPercent),last(a.lastLevel){}
};
struct Power {
    Reading mouse,keyboard;
    std::uint64_t checked;
    bool loading;
    explicit Power(const PeripheralPower& p)
        :mouse(p.mouse),keyboard(p.keyboard),checked(p.checkedAt),loading(p.loading){}
};
static_assert(sizeof(Power)==80 && sizeof(Effects)==16 && sizeof(Status)==16 && sizeof(Frame)==3);
static_assert(offsetof(Effects,checkMs)==12 && sizeof(Queue)==32);
static_assert(int(PeripheralState::Missing)==0 && int(PeripheralState::Charging)==3 && int(PeripheralState::Ambiguous)==7);
extern "C" {
Center* lens_center_new();
void lens_center_free(Center*);
void lens_center_show(Center*,bool english,bool dedicatedBluetooth,bool animate);
void lens_center_close(Center*);
Status lens_center_status(const Center*);
void lens_center_read(Center*,const Queue*,std::uint64_t now,bool force);
void lens_center_draw(Center*,const widget_paint::Panel*,const Power*,std::uint64_t now,float height,bool liquid);
Frame lens_center_step(Center*,float dt,bool retiring);
Effects lens_center_snapshot(Center*,Str raw,std::uint64_t now,bool bluetooth);
Effects lens_center_input(Center*,const Queue*,Input,float x,float y,int code,bool modifier,std::uint64_t now);
}
using Model=std::unique_ptr<Center,decltype(&lens_center_free)>;
}
