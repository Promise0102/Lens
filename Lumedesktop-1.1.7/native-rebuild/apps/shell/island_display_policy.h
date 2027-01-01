#pragma once
#include "apps/shell/island_settings_ffi.h"
#include "core/ui/page_bridge.h"
#include "core/widget/widget_preferences_store.h"
#include "platform/windows/dynamic_island/compact_widgets.h"
#include "platform/windows/dynamic_island/island_window.h"
#include "platform/windows/text_util.h"

namespace lume::shell::island_display {
using platform::windows::IslandDisplay;
using platform::windows::IslandDisplayOptions;
using ui::PageCommand;
using island_settings::Bytes;
using island_settings::Borrow;
using dynamic_island::ffi::Text;
using dynamic_island::ffi::View;
using island_settings::Writer;
using platform::windows::IslandMonitor;
struct Codec {
    void* ctx;
    Bytes (*widget)(unsigned) noexcept;
    void (*emit)(void*,Bytes,Bytes) noexcept;
    unsigned layout;
    int last;
};
inline Bytes Widget(unsigned id)noexcept{
    return Borrow(dynamic_island::CompactWidgetId(static_cast<dynamic_island::CompactWidget>(id)));
}
struct Tags {
    PageCommand ready,common,left,right,screen,delay,layout,calendar,date,countdown,popup,face,font,none,compact;
};
inline constexpr Tags Commands{
    PageCommand::Ready,PageCommand::IslandEnable,PageCommand::IslandLeftWidgetFirst,PageCommand::IslandRightWidgetFirst,
    PageCommand::IslandScreenFirst,PageCommand::IslandHoverDelayFirst,PageCommand::IslandExpandedLayoutFirst,
    PageCommand::IslandCalendarDefault,PageCommand::IslandCountdownDateFirst,PageCommand::IslandCountdownStandard,
    PageCommand::IslandAutoPopupOn,PageCommand::IslandCompactFaceFirst,PageCommand::IslandCompactTimeFontFirst,
    PageCommand::IslandCompactFaceNone,PageCommand::IslandCompactTimeOn
};
enum class Call:unsigned {Ignore,Reject,Ready,Preview,Stop,Enable,Lock,Expand,Focus,Save,Screen,Popup};
struct Plan {Call call;unsigned layout;bool value,cancel;};
enum class Format:unsigned {File,State,Preview};
struct Monitor {Text identity,name;bool primary;};
struct Inventory {const void* data;std::size_t count;Monitor (*read)(const void*,std::size_t) noexcept;};
struct Selection {std::size_t first,count;int shown;bool bind;};
struct State {
    Bytes title,error;
    Text identity;
    unsigned layout,remaining;
    widget::LoadState load;
    bool enabled,running,locked,expanded,focusing,finished,applied,saved;
};
struct Preview {Bytes image;unsigned layout,width,height;bool expanded,animating;};
struct WindowProjection;
enum class Operation:unsigned {Display,Widget,Popup,Refresh,Startup};
enum class Step:unsigned {Project,Save,Restore};
static_assert(sizeof(Monitor)==40 && sizeof(Inventory)==24 && sizeof(Selection)==24);
static_assert(sizeof(State)==72 && sizeof(Preview)==32 && static_cast<int>(widget::LoadState::Failed)==3);
static_assert(static_cast<int>(PageCommand::IslandMaterialNone)==static_cast<int>(Commands.common)+20);
static_assert(static_cast<int>(dynamic_island::Action::MaterialLiquid)==12&&
    static_cast<int>(dynamic_island::Action::MaterialFrosted)==13&&static_cast<int>(dynamic_island::Action::MaterialAcrylic)==17);
static_assert(sizeof(Tags)==60&&sizeof(Codec)==32&&sizeof(Plan)==12);
static_assert(static_cast<int>(PageCommand::IslandPreviewStop)==static_cast<int>(Commands.common)+41);
static_assert(static_cast<int>(dynamic_island::CompactWidget::Files)==18&&dynamic_island::CompactWidgetIds.size()==31);
static_assert(static_cast<int>(dynamic_island::ExpandedWidget::Focus)==2&&dynamic_island::ExpandedLayoutMaximum==11032);
extern "C" {
Plan lens_island_display_command(PageCommand,const Tags*,IslandDisplayOptions*,const IslandDisplayOptions*,unsigned layout,bool enabled) noexcept;
unsigned lens_island_released(IslandDisplayOptions*,unsigned layout) noexcept;
bool lens_island_read_display(IslandDisplayOptions*,Codec*,Bytes) noexcept;
void lens_island_write_display(const IslandDisplayOptions*,const Codec*,Format,Bytes identity,Bytes title) noexcept;
Selection lens_island_screens(Inventory,int,Text) noexcept;
bool lens_island_screen_valid(Inventory,int,Text) noexcept;
void lens_island_display_state(const IslandDisplayOptions*,Inventory,const State*,Writer) noexcept;
void lens_island_display_preview(const IslandDisplayOptions*,const Preview*,const platform::windows::CompactSample*,Writer) noexcept;
Bytes lens_island_display_commit(const WindowProjection*,Operation,bool,void*,bool (*)(void*,Step) noexcept) noexcept;
bool lens_island_countdown_valid(const IslandDisplayOptions*,std::size_t) noexcept;
bool lens_island_countdown_due(const IslandDisplayOptions*,std::int64_t today,int last,unsigned layout) noexcept;
bool lens_island_weather_active(bool enabled,unsigned layout,bool severe,bool rain,bool drop) noexcept;
bool lens_island_focus_visible(bool enabled,unsigned layout) noexcept;
PageCommand lens_island_material(dynamic_island::Action,const Tags*,IslandDisplayOptions*) noexcept;
}
inline unsigned Layout(const IslandDisplay& d){return dynamic_island::EncodeExpandedLayout(d.expandedWidgets);}
inline Inventory Screens(const std::vector<IslandMonitor>& screens){
    return {screens.data(),screens.size(),[](const void* data,std::size_t i) noexcept -> Monitor {
        const auto& screen=static_cast<const IslandMonitor*>(data)[i];
        return {View(DisplayMonitorIdentity(screen)),View(screen.friendlyName),screen.primary};
    }};
}
inline Selection Select(const std::vector<IslandMonitor>& screens,const IslandDisplay& display){
    return lens_island_screens(Screens(screens),display.screen,View(display.screenIdentity));
}
inline Writer Response(std::wstring& out){
    return {&out,[](void* context,Bytes data) noexcept {
        *static_cast<std::wstring*>(context)=text::Wide(data.View());
    }};
}
template<class F> std::string_view Commit(const WindowProjection* group,Operation mode,bool enabled,F run) {
    // Borrow this stack frame only while Rust orders the project/save/restore calls.
    return lens_island_display_commit(group,mode,enabled,&run,[](void* ctx,Step step) noexcept {
        try{return (*static_cast<F*>(ctx))(step);}
        catch(...){return false;}
    }).View();
}
inline void Release(IslandDisplay& d){
    const auto layout=Layout(d);
    const auto shown=lens_island_released(&d,layout);
    if(layout!=shown)dynamic_island::DecodeExpandedLayout(shown,d.expandedWidgets);
}
inline Plan Apply(PageCommand command,IslandDisplay& d,bool enabled){
    const IslandDisplayOptions defaults;
    const auto layout=Layout(d);
    const auto plan=lens_island_display_command(command,&Commands,&d,&defaults,layout,enabled);
    if(plan.layout!=layout)dynamic_island::DecodeExpandedLayout(plan.layout,d.expandedWidgets);
    return plan;
}
inline void Load(std::string_view input,IslandDisplay& d,int& last){
    struct Strings {std::wstring identity;std::string title;} strings;
    Codec codec{&strings,Widget,[](void* ctx,Bytes identity,Bytes title)noexcept{
        auto& out=*static_cast<Strings*>(ctx);
        if(identity.size)out.identity=text::Wide(identity.View());
        if(title.size)out.title=title.View();
    },Layout(d),last};
    if(!lens_island_read_display(&d,&codec,Borrow(input)))return;
    dynamic_island::DecodeExpandedLayout(codec.layout,d.expandedWidgets);
    d.screenIdentity=std::move(strings.identity);
    d.countdownTitle=std::move(strings.title);
    last=codec.last;
}
inline std::string Encode(const IslandDisplay& d,Format format,int last=0){
    std::string out;
    const Codec codec{&out,Widget,[](void* ctx,Bytes data,Bytes)noexcept{
        static_cast<std::string*>(ctx)->assign(data.data,data.size);
    },Layout(d),last};
    const auto identity=format==Format::File?text::Utf8(d.screenIdentity):std::string{};
    lens_island_write_display(&d,&codec,format,Borrow(identity),Borrow(d.countdownTitle));
    return out;
}
}
