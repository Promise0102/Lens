#include "platform/windows/calendar/calendar_draw.h"
#include "platform/windows/widget_ui/widget_corner.h"
#include "platform/windows/calendar/calendar_css_shadow.h"
#include "core/calendar/lunar_calendar.h"
#include <windows.h>
#include <algorithm>
#include <string>
#include <utility>
namespace lume::platform::windows {
namespace {
namespace bridge=calendar_draw;
extern "C" {
void* lens_calendar_paint_new() noexcept;
void lens_calendar_paint_drop(void*) noexcept;
bool lens_calendar_paint_begin(void*,float,float,unsigned) noexcept;
float lens_calendar_paint_command(void*,const bridge::Command*) noexcept;
void lens_calendar_paint_shadow(void*,CalendarRect,decltype(&lens_calendar_shadow)) noexcept;
bool lens_calendar_paint_end(void*,unsigned*,unsigned*) noexcept;
bool lens_calendar_paint_read(void*,void*,std::size_t) noexcept;
}
bridge::Palette Palette(float w,float h,const calendar::Preferences& p,bool ready) {
    return {w,h,p.MaterialChoice(),bridge::Color(p.TextColor()),bridge::Color(p.HighlightColor()),bridge::Color(p.PanelColor()),ready};
}
struct Weather {
    bridge::Span condition;
    int temperature,low,high,code;
    bool available,day,range;
};
struct View {
    bridge::Palette palette;
    calendar::Theme theme;
    calendar::BoardView mode;
    float corner;
    unsigned edges;
    int focus,hover,pressed,agendaFocus;
    float scroll,board,day,upcoming,zoom;
    std::array<float,42> cells;
    int seconds;
    bool agenda,picker,usable,clock;
    todo::Millis now;
    bridge::Span status;
    Weather weather;
};
struct Agenda {
    CalendarRect area,heading,list,status;
    float total=0,maximum=0,scroll=0,minZoom=.25f,day=0,upcoming=0;
    std::array<float,42> cells{};
};
struct Lunar {
    bridge::Span label,full,mark;
    bool festival;
    int holiday;
};
struct Task {
    bridge::Span title,notes;
    todo::Millis start,end,reminder;
    unsigned color;
    bool completed,projected,timed,reminded;
};
static_assert(sizeof(View)==336&&sizeof(Agenda)==256&&sizeof(CalendarAgendaRow)==120);
static_assert(sizeof(CalendarTimeBlock)==88&&sizeof(Task)==64&&sizeof(Lunar)==56);
// The host lends the projection cache and immutable date table to one render.
// Dynamic schedule labels are copied by Rust before the next callback.
struct Frame {
    const CalendarRenderState& state;
    CalendarAgendaLayout* output;
    std::string label;
    static void Lookup(calendar::Date date,Lunar* out) {
        const auto lunar=calendar::LookupLunar(date);
        *out={lunar.label,lunar.lunarDate,lunar.festivals.empty()?lunar.solarTerm:lunar.festivals.front(),
              !lunar.festivals.empty(),lunar.holiday?(lunar.holiday->work?2:1):0};
    }
    static void Prepare(Frame* f,const calendar::Date* dates,std::size_t count) {
        if(f->state.todos)f->state.todos->PrepareDays({dates,dates+count});
    }
    static const std::size_t* Tasks(Frame* f,calendar::Date day,bool sorted,std::size_t* count) {
        const auto* todos=f->state.todos;
        if(!todos){*count=0;return nullptr;}
        const auto& items=sorted?todos->SortedForDay(day):todos->ForDay(day);
        *count=items.size();return items.data();
    }
    static void Read(Frame* f,std::size_t id,Task* out) {
        const auto& t=f->state.todos->Snapshot().tasks[id];
        *out={bridge::Span(t.title),bridge::Span(t.notes),t.schedule?t.schedule->startAt:0,t.schedule?t.schedule->endAt:0,
              t.reminderAt.value_or(0),TodoColorRgb(t.color),t.completed,t.projected,t.schedule.has_value(),t.reminderAt.has_value()};
    }
    static const CalendarTimeBlock* TimeBlock(Frame* f,calendar::Date date,std::size_t* length) {
        const auto& blocks=f->state.todos->TimeBlocksForDay(date,*f->state.time);
        *length=blocks.size();return blocks.data();
    }
    static bool Local(Frame* f,todo::Millis instant,todo::LocalDateTime* value) {
        if(!f->state.time)return false;
        const auto local=f->state.time->ToLocal(instant);
        if(local)*value=*local;
        return local.has_value();
    }
    static void Label(Frame* f,std::size_t id,bridge::Span* out) {
        if(!f->state.time)return;
        f->label=text::Utf8(TodoScheduleText(f->state.todos->Snapshot().tasks[id],*f->state.time,f->state.now));
        *out=bridge::Span(f->label);
    }
    static void Row(Frame* f,const CalendarAgendaRow* row) {
        if(f->output)f->output->rows.push_back(*row);
    }
};
struct Host {
    bridge::Canvas canvas;
    Frame* frame;
    decltype(&Frame::Lookup) lookup=Frame::Lookup;
    decltype(&Frame::Prepare) prepare=Frame::Prepare;
    decltype(&Frame::Tasks) tasks=Frame::Tasks;
    decltype(&Frame::Read) read=Frame::Read;
    decltype(&Frame::TimeBlock) block=Frame::TimeBlock;
    decltype(&Frame::Local) local=Frame::Local;
    decltype(&Frame::Label) label=Frame::Label;
    decltype(&Frame::Row) row=Frame::Row;
};
extern "C" void lens_calendar_render(const Host*,const calendar::CalendarModel*,const View*,CalendarLayout*,Agenda*) noexcept;
} // namespace
struct CalendarRenderer::State {
    void* painter=lens_calendar_paint_new();
    ~State(){lens_calendar_paint_drop(painter);}
    bridge::Canvas Canvas()const{return {painter,lens_calendar_paint_command};}
    bool Finish(CalendarBitmap& out){
        if(!lens_calendar_paint_end(painter,&out.width,&out.height))return false;
        out.pixels.resize(static_cast<std::size_t>(out.width)*out.height);
        return lens_calendar_paint_read(painter,out.pixels.data(),out.pixels.size()*sizeof(uint32_t));
    }
};
CalendarRenderer::CalendarRenderer()=default;
CalendarRenderer::~CalendarRenderer()=default;
bool CalendarRenderer::Initialize() {
    if(state_)return true;
    auto next=std::make_unique<State>();
    if(!next->painter)return false;
    state_=std::move(next);
    return true;
}
bool CalendarRenderer::Render(const calendar::Preferences& prefs,const calendar::CalendarModel& model,unsigned dpi,CalendarBitmap& bitmap,const CalendarRenderState& view,CalendarLayout* outputLayout,CalendarAgendaLayout* agenda) {
    if(!calendar::ValidPreferences(prefs)||!Initialize()) return false;
    const auto profile=*prefs.Active();
    const float w=static_cast<float>(profile.width),h=static_cast<float>(profile.height);
    if(!lens_calendar_paint_begin(state_->painter,w,h,dpi))return false;
    const auto& f=view.weather;
    const auto condition=text::Utf8(f.condition),status=text::Utf8(view.todoStatus);
    SYSTEMTIME now{};
    if(prefs.theme==calendar::Theme::Remaining)GetLocalTime(&now);
    const View state{
        Palette(w,h,prefs,view.materialReady),prefs.theme,prefs.boardView,widget_corner::Resolve(view.glassScope,-1.f),
        view.alignedEdges,view.keyboardFocus?view.focus:-1,view.hover,view.pressedNavigation,view.keyboardFocus?view.agendaFocus:-1,
        view.agendaScroll,view.boardScroll,view.boardDayScroll,view.boardUpcomingScroll,view.boardZoom,view.cellScroll,
        now.wHour*3600+now.wMinute*60+now.wSecond,view.agendaOpen,view.pickerVisible,view.todoAvailable&&view.todos,
        view.time!=nullptr,view.now,bridge::Span(status),{bridge::Span(condition),f.temperature,f.low,f.high,f.code,
        f.available&&!f.failed,f.isDay,f.hasRange}};
    if(agenda)*agenda={};
    Frame frame{view,agenda,{}};
    const Host host{state_->Canvas(),&frame};
    CalendarLayout l;
    Agenda out;
    lens_calendar_render(&host,&model,&state,&l,&out);
    if(outputLayout)*outputLayout=l;
    if(agenda){
        agenda->area=out.area;agenda->heading=out.heading;agenda->list=out.list;agenda->status=out.status;
        agenda->totalHeight=out.total;agenda->maxScroll=out.maximum;agenda->scroll=out.scroll;agenda->minZoom=out.minZoom;
        agenda->dayMaxScroll=out.day;agenda->upcomingMaxScroll=out.upcoming;agenda->cellMaxScroll=out.cells;
    }
    if(view.pickerVisible)lens_calendar_paint_shadow(state_->painter,l.picker,lens_calendar_shadow);
    return state_->Finish(bitmap);
}
bool CalendarRenderer::RenderPicker(const calendar::Preferences& prefs,const CalendarPickerRenderState& v,float width,float height,unsigned dpi,CalendarBitmap& bitmap) {
    if(!calendar::ValidPreferences(prefs)||!Initialize()) return false;
    if(!lens_calendar_paint_begin(state_->painter,width,height,dpi))return false;
    const auto canvas=state_->Canvas();
    const auto palette=Palette(width,height,prefs,v.materialReady);
    const bridge::Month month(v);
    bridge::lens_calendar_picker_draw(&canvas,&palette,&month);
    if(!state_->Finish(bitmap))return false;
    lens_calendar_composite(bitmap.pixels.data(),nullptr,bitmap.width,bitmap.height,dpi/96.f,-1.f,true);
    return true;
}
} // namespace lume::platform::windows
