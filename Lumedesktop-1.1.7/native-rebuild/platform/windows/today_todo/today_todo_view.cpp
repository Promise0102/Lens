#include "platform/windows/today_todo/today_todo_view.h"
#include "platform/windows/widget_ui/widget_paint.h"
#include "core/widget/widget_bridge.h"
namespace lume::platform::windows {
namespace {
using widget::bridge::Str;
using widget::bridge::Text;
struct Row{Str title;unsigned color;bool done,projected;};
struct Rows{const CalendarTodoView& todos;const std::vector<std::size_t>& indices;};
struct List{const Rows* rows;std::size_t count;Row (*get)(const Rows*,std::size_t);};
List Items(const Rows& rows){
    return {&rows,rows.indices.size(),[](const Rows* v,std::size_t i) noexcept -> Row {
        const auto& row=v->todos.Snapshot().tasks[v->indices[i]];
        return {Text(row.title),TodoColorRgb(row.color),row.completed,row.projected};
    }};
}
extern "C" {
void lens_today_reset(TodayLayout*,calendar::Date,calendar::Date,Str,Str,std::uint64_t,std::uint64_t);
std::size_t lens_today_total(List);
bool lens_today_scroll(TodayLayout*,std::size_t,float,bool);
float lens_today_height(const TodayLayout*,std::size_t,bool);
int lens_today_hit(const TodayLayout*,std::size_t,float,float,bool);
void lens_today_draw(const widget_paint::Panel*,TodayLayout*,List,bool,widget_paint::Wide);
}
}
void TodayTodoView::Update(todo::RepositorySnapshot snapshot,const todo::ILocalTimePort& time,todo::Millis now){
    const auto local=time.ToLocal(now);const auto date=local?local->date:calendar::Date{};
    lens_today_reset(&layout_,date_,date,Text(Scope().accountKey),Text(snapshot.scope.accountKey),Scope().generation,snapshot.scope.generation);
    date_=date;
    todos_.Update(std::move(snapshot),&time);
    if(local)todos_.PrepareDays({date_});
    rows_=local?todos_.ForDay(date_):std::vector<std::size_t>{};
    Scroll(0);
}
std::size_t TodayTodoView::Completed()const{return lens_today_total(Items({todos_,rows_}));}
void TodayTodoView::Draw(WidgetCanvas& c,float w,float h){
    layout_.width=w;layout_.height=h;
    const auto canvas=widget_paint::Surface(c);
    lens_today_draw(&canvas,&layout_,Items({todos_,rows_}),Writable(),widget_paint::Borrow(error_));
}
int TodayTodoView::Hit(float x,float y)const{return lens_today_hit(&layout_,Count(),x,y,false);}
TodayTodoAction TodayTodoView::ActionAt(float x,float y)const{
    return lens_today_hit(&layout_,Count(),x,y,true)<0?TodayTodoAction::None:TodayTodoAction::Toggle;
}
float TodayTodoView::MaximumScroll()const{return lens_today_height(&layout_,Count(),true);}
float TodayTodoView::VisibleHeight()const{return lens_today_height(&layout_,Count(),false);}
bool TodayTodoView::Scroll(float delta,bool absolute){return lens_today_scroll(&layout_,Count(),delta,absolute);}
std::optional<todo::TaskView> TodayTodoView::TaskAt(int hit)const{
    if(hit<0||static_cast<std::size_t>(hit)>=rows_.size())return {};
    return todos_.Snapshot().tasks[rows_[static_cast<std::size_t>(hit)]];
}
}
