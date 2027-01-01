#pragma once
#include "platform/windows/dynamic_island/island_hover.h"
// Native Lens presentation inspired by MoFeng2223/BrimDeck's notice columns,
// session grouping and visible-row batching. See the BrimDeck attribution in
// the release notices. This implementation owns no receiver, disk or network.
#include "platform/windows/dynamic_island/island_window.h"
#include "platform/windows/dynamic_island/island_paint.h"
#include <algorithm>
#include <array>
#include <ctime>
#include <cstdint>
#include <set>
#include <string>
#include <string_view>
#include <vector>

namespace lume::platform::windows::notice_columns {
using Entry = IslandHistoryEntry;
using Rows = std::vector<Entry>;
using Id = std::uint64_t;
constexpr float Width=760.f,Height=330.f,RowStep=50.f;
constexpr int FirstHit=170;
inline unsigned Channel(const Entry& e){return e.icon=="wechat"?1:e.icon=="qq"?2:e.icon=="ai"?3:0;}
inline bool Message(const Entry& e){return Channel(e)!=0;}
extern "C" bool lens_island_has_text(bool message,island_paint::Text title,island_paint::Text body) noexcept;
inline bool HasText(const Entry& e){return lens_island_has_text(Message(e),island_paint::View(e.title),island_paint::View(e.body));}
// Use a small cached premultiplied bitmap so the glow is one draw call,
// including while scrolling or resizing the pane.
extern "C" void lens_island_inbox_glow(unsigned color,std::uint32_t* pixels) noexcept;
inline std::shared_ptr<const WidgetBitmap> Glow(std::uint32_t color){
    auto bitmap=std::make_shared<WidgetBitmap>();
    bitmap->width=128;bitmap->height=80;
    bitmap->pixels.resize(128*80);
    lens_island_inbox_glow(color,bitmap->pixels.data());
    return bitmap;
}
enum class Kind { All, WeChat, QQ, AI, Unread, ReadAll, Select, Pick, Toggle, Back, Remove, Copy, Open, Search, CloseSearch, Split, Fold, More };
struct Action {WidgetRect box;Kind kind;Id id;};
static_assert(sizeof(Action)==32);
extern "C" int lens_island_history_hit(const Action*,std::size_t,float x,float y) noexcept;
using island_paint::Text;
using island_paint::View;
struct Controls {
    void* ctx;
    int (*add)(void*,WidgetRect,Kind,Id) noexcept;
    Text query;
    IslandHover hover;
    Kind filter;
    float slide,alpha;
    bool english,searching;
};
struct Metrics {
    WidgetRect field{};
    float listScroll=0,detailScroll=0,listLimit=0,detailLimit=0,divider=0,measuredWidth=0;
    static constexpr std::size_t DetailRows=15;
    std::array<Id,DetailRows> measuredIds{};
    float heights[DetailRows]{};
};
struct Model {
    Id latest=0,selected=0;
    std::array<int,3> limits{5,5,5};
    Kind filter=Kind::All;
    static constexpr float DefaultShare=.405f;
    float share=DefaultShare;
    bool unreadOnly=false,menu=false,folded=false;
};
enum class Change:unsigned { Clear, Mark, Unmark, Copy };
enum class Op:unsigned { Update, Select, Pick, Toggle, Choose, Copy, Unread };
enum class Gesture:unsigned { Reset, Search, Resize, Scroll };
struct Raw {
    Id id;
    std::int64_t displayed;
    Text source,title,body,time,app,conversation;
    unsigned channel;
    bool read;
};
struct Feed {
    void* ctx;
    std::size_t count,previous;
    Text query;
    Raw (*row)(void*,std::size_t,bool) noexcept;
    int (*find)(Text,Text) noexcept;
    void (*apply)(void*,Change,Id) noexcept;
};
struct Frame {
    Controls controls;
    void* ctx;
    void (*icon)(void*,std::size_t,WidgetRect,float) noexcept;
    const void* (*glow)(unsigned) noexcept;
    std::int64_t now,midnight;
    int copied;
    float width,height;
    bool allowOpen,allowDelete;
};
static_assert(sizeof(Controls)==72&&sizeof(Metrics)==224&&sizeof(Model)==40);
static_assert(sizeof(Raw)==120&&sizeof(Feed)==64&&sizeof(Frame)==128);
extern "C" {
WidgetRect lens_island_filters(island_paint::Canvas,const Controls*,float width,float y,Text clock) noexcept;
void lens_island_history_view(Model*,Metrics*,Gesture,float x=0,float value=0) noexcept;
bool lens_island_history(const Feed*,Model*,Metrics*,Op,Id) noexcept;
void lens_island_history_draw(island_paint::Canvas,const Feed*,Model*,Metrics*,const Frame*) noexcept;
void lens_island_inbox_fallback(island_paint::Canvas,float x,float y,float alpha,unsigned kind) noexcept;
}
// Only the OS collation service, immutable history snapshot and shared marker
// storage live on this side. No copied message is retained after a request.
struct Source {
    const Rows& rows;
    std::set<Id>& marks;
    const Rows* previous=nullptr;
    std::wstring* copy=nullptr;
    Feed Borrow(std::wstring_view query){
        return {this,rows.size(),previous?previous->size():0,View(query),
            [](void* ctx,std::size_t i,bool old)noexcept->Raw{
                auto& s=*static_cast<Source*>(ctx);
                const auto& e=(old?*s.previous:s.rows)[i];
                return {e.id,e.displayedAt,View(e.source),View(e.title),View(e.body),View(e.time),View(e.app),
                    View(e.conversation),Channel(e),s.marks.count(e.id)!=0};
            },
            [](Text field,Text term)noexcept->int{
                return FindNLSStringEx(LOCALE_NAME_INVARIANT,FIND_FROMSTART|NORM_IGNORECASE,
                    field.ptr,static_cast<int>(field.size),term.ptr,static_cast<int>(term.size),nullptr,nullptr,nullptr,0);
            },
            [](void* ctx,Change op,Id id)noexcept{
                auto& s=*static_cast<Source*>(ctx);
                switch(op){
                case Change::Clear:s.marks.clear();break;
                case Change::Mark:s.marks.insert(id);break;
                case Change::Unmark:s.marks.erase(id);break;
                case Change::Copy:
                    if(!s.copy||id>=s.rows.size())return;
                    if(!s.copy->empty())*s.copy+=L"\r\n";
                    *s.copy+=s.rows[id].body;break;
                }
            }};
    }
};
struct Columns : Metrics, Model {
    bool searching=false;
    std::wstring query;
    IslandWindow::ReadMarkers read=std::make_shared<std::set<Id>>();
    std::vector<Action> actions;
    void Search(std::wstring text){
        if(query==text)return;
        query=std::move(text);actions.clear();lens_island_history_view(this,this,Gesture::Search);
    }
    void Resize(float width,float x){lens_island_history_view(this,this,Gesture::Resize,x,width);}
    void ResetSelection(){actions.clear();lens_island_history_view(this,this,Gesture::Reset);}
    bool Run(const Rows& rows,Op op,Id id=0,const Rows* previous=nullptr,std::wstring* copy=nullptr){
        Source source{rows,*read,previous,copy};
        const auto feed=source.Borrow(query);
        return lens_island_history(&feed,this,this,op,id);
    }
    bool HasUnread(const Rows& rows){return Run(rows,Op::Unread);}
    void Update(const Rows* rows,const Rows* previous=nullptr){
        if(!rows){*this={};return;}
        actions.clear();Run(*rows,Op::Update,0,previous);
    }
    void Select(const Rows& rows,const Entry& e,bool resetScroll=true){
        Run(rows,resetScroll?Op::Select:Op::Pick,e.id);
    }
    void ToggleGroup(const Rows& rows,const Entry& e){
        Run(rows,Op::Toggle,e.id);if(!selected)actions.clear();
    }
    void Choose(Kind k,const Rows& rows){
        actions.clear();Run(rows,Op::Choose,static_cast<Id>(k));
    }
    void Copy(const Rows& rows,Id id,std::wstring& output){Run(rows,Op::Copy,id,nullptr,&output);}
    void Scroll(float x,float dy){lens_island_history_view(this,this,Gesture::Scroll,x,dy);}
    Controls Header(float a,const IslandHover& hover,bool en,float slide) {
        return {&actions,[](void* ctx,WidgetRect box,Kind kind,Id id) noexcept{
            auto& values=*static_cast<std::vector<Action>*>(ctx);
            const int hit=FirstHit+static_cast<int>(values.size());
            values.push_back({box,kind,id});return hit;
        },View(query),hover,filter,slide,a,en,searching};
    }
    void Filters(WidgetCanvas& c,float w,float y,float a,const IslandHover& hover,bool en,Text clock){
        const auto controls=Header(a,hover,en,0);
        field=lens_island_filters(island_paint::Paint(c),&controls,w,y,clock);
    }
    template<class Icon>
    void Draw(WidgetCanvas& c,const Rows& rows,float width,float height,float alpha,float slide,
              bool en,const IslandHover& hover,int copied,bool allowOpen,bool allowDelete,Icon icon){
        actions.clear();
        if(alpha<.01f||width<265||height<160)return;
        const auto now=std::time(nullptr);
        std::tm local{};localtime_s(&local,&now);
        local.tm_hour=local.tm_min=local.tm_sec=0;local.tm_isdst=-1;
        Source source{rows,*read};
        const auto feed=source.Borrow(query);
        struct Icons {const Rows& rows;Icon& draw;};
        Icons icons{rows,icon};
        const Frame frame{Header(alpha,hover,en,slide),&icons,
            [](void* ctx,std::size_t i,WidgetRect r,float opacity) noexcept{
                auto& s=*static_cast<Icons*>(ctx);
                s.draw(s.rows[i],r.x,r.y,r.width,opacity);
            },
            [](unsigned channel) noexcept ->const void*{
                static const auto wechat=Glow(0x21ad83),qq=Glow(0x418ace),ai=Glow(0x8670d4);
                return island_paint::Image(channel==2?qq:channel==3?ai:wechat);
            },
            now,std::mktime(&local),copied,width,height,allowOpen,allowDelete};
        // Callback storage is disjoint from the borrowed model and metrics.
        lens_island_history_draw(island_paint::Paint(c),&feed,this,this,&frame);
    }
};
} // namespace lume::platform::windows::notice_columns
