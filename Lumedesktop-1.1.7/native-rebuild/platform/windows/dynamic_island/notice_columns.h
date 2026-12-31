#pragma once
#include "platform/windows/dynamic_island/island_hover.h"
// Native Lens presentation inspired by MoFeng2223/BrimDeck's notice columns,
// session grouping and visible-row batching. See the BrimDeck attribution in
// the release notices. This implementation owns no receiver, disk or network.
#include "platform/windows/dynamic_island/island_window.h"
#include "platform/windows/widget_ui/text_fit.h"
#include <algorithm>
#include <array>
#include <chrono>
#include <ctime>
#include <tuple>
#include <cwctype>
#include <map>
#include <unordered_set>
#include <cmath>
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
constexpr auto Bold=WidgetTextWeight::Semibold;
constexpr auto Normal=WidgetTextWeight::Normal;
constexpr auto Middle=WidgetTextAlign::Center;
constexpr auto Right=WidgetTextAlign::Right;
constexpr unsigned White=0xffffff,Blue=0x339dff;
inline bool Message(const Entry& e){return e.icon=="wechat"||e.icon=="qq"||e.icon=="ai";}
inline bool Previous(const Entry& e){
    return e.body==L"上次会话的正文未保留"||e.body==L"Message text was not retained from the previous session.";
}
inline bool HasText(const Entry& e){
    if(e.body.empty()||Previous(e))return false;
    if(!Message(e))return true;
    return e.body!=L"已关闭消息预览"&&e.body!=L"Message preview is off"&&
           e.body!=L"应用未提供消息正文"&&e.body!=L"The app did not provide message text."&&
           e.body!=L"收到一条新消息"&&e.body!=L"New message";
}
inline bool CanGroup(const Entry& e){
    if(Message(e)&&HasText(e)&&!e.conversation.empty())return true;
    if(!Message(e)||!HasText(e)||e.title.empty()||e.title==e.source||e.title==e.body)return false;
    for(auto title:{L"微信",L"微信通知",L"微信提醒",L"QQ",L"腾讯QQ",L"QQ 通知",L"QQ 通知提醒",
                    L"收到一条新消息",L"收到新消息",L"新消息",L"New message",L"WeChat",L"Weixin",
                    L"QQ notification",L"WeChat alert",L"You have a new message"})
        if(e.title==title)return false;
    return true;
}
// BrimDeck NoticeSearch: every term must occur, but different terms may
// match different fields. Never index or store copies of private content.
inline int Find(std::wstring_view field,std::wstring_view term){
    if(field.empty()||term.empty())return -1;
    return FindNLSStringEx(LOCALE_NAME_INVARIANT,FIND_FROMSTART|NORM_IGNORECASE,
        field.data(),static_cast<int>(field.size()),term.data(),static_cast<int>(term.size()),nullptr,nullptr,nullptr,0);
}
inline std::vector<std::wstring> Terms(std::wstring_view text){
    std::vector<std::wstring> result;
    while(!text.empty()){
        while(!text.empty()&&std::iswspace(text.front()))text.remove_prefix(1);
        std::size_t end=0;while(end<text.size()&&!std::iswspace(text[end]))++end;
        if(end)result.emplace_back(text.substr(0,end));
        text.remove_prefix(end);
    }
    return result;
}
inline std::wstring Preview(const Entry& e,bool english,const std::vector<std::wstring>& terms){
    if(e.body.empty())return Message(e)?(english?L"No preview available":L"未提供消息正文"):e.source;
    std::size_t start=e.body.size();
    for(const auto& term:terms){
        const int at=Find(e.body,term);
        if(at>=0)start=std::min(start,static_cast<std::size_t>(at));
    }
    start=start==e.body.size()||start<=9?0:start-6;
    if(start&&e.body[start]>=0xdc00&&e.body[start]<=0xdfff)--start;
    auto line=e.body.substr(start,160);
    if(!line.empty()&&line.back()>=0xd800&&line.back()<=0xdbff)line.pop_back();
    for(auto& ch:line)if(ch<32||ch==0x2028||ch==0x2029)ch=L' ';
    if(start)line.insert(0,L"…");
    return line;
}
inline std::wstring ShortTime(const Entry& e){
    const auto& t=e.time;
    return t.size()==16&&t[10]==L' '&&t[13]==L':'?t.substr(11):t;
}
inline std::wstring Age(const Entry& e,bool en,std::int64_t now){
    if(e.displayedAt<=0)return ShortTime(e);
    const auto delta=now-e.displayedAt;
    if(delta<60)return en?L"Now":L"刚刚";
    if(delta<3600)return std::to_wstring(delta/60)+(en?L"m ago":L" 分钟前");
    if(delta<86400)return std::to_wstring(delta/3600)+(en?L"h ago":L" 小时前");
    if(delta<604800)return std::to_wstring(delta/86400)+(en?L"d ago":L" 天前");
    return e.time.size()==16?e.time.substr(5,5):ShortTime(e);
}
// Use a small cached premultiplied bitmap so the glow is one draw call,
// including while scrolling or resizing the pane.
inline std::shared_ptr<const WidgetBitmap> Glow(std::uint32_t color){
    auto bitmap=std::make_shared<WidgetBitmap>();
    bitmap->width=128;bitmap->height=80;
    bitmap->pixels.reserve(128*80);
    for(int y=0;y<80;++y)for(int x=0;x<128;++x){
        const auto dx=(x-51.f)/76.f,dy=(y-37.f)/38.f;
        const float k=std::max(0.f,1-dx*dx-dy*dy);
        const auto a=static_cast<unsigned>(std::lround(44*k*k));
        auto channel=[=](int shift){return ((((color>>shift)&255)*a+127)/255)<<shift;};
        bitmap->pixels.push_back((a<<24)|channel(16)|channel(8)|channel(0));
    }
    return bitmap;
}
inline void Bell(WidgetCanvas& c,float cx,float a,bool unread){
    constexpr float y=14.f;
    c.AnnularSector(cx,y-1,4.4f,5.7f,270,180,White,a);
    for(const float s:{-1.f,1.f}){
        c.Line(cx+s*5,y-1,cx+s*5,y+2,White,a,1.3f);
        c.Line(cx+s*5,y+2,cx+s*6.45f,y+4.1f,White,a,1.3f);
    }
    c.Line(cx-6.4f,y+4.1f,cx+6.4f,y+4.1f,White,a,1.3f);
    c.Line(cx,y-7.3f,cx,y-6.7f,White,a,1.4f);
    c.AnnularSector(cx,y+5.3f,1.1f,2.35f,90,180,White,a);
    if(unread)c.Ellipse({cx+3.5f,y-8.6f,5.4f,5.4f},Blue,1.f);
}

enum class Kind { All, WeChat, QQ, AI, Unread, ReadAll, Select, Pick, Toggle, Back, Remove, Copy, Open, Search, CloseSearch, Split, Fold, More };
struct Action {WidgetRect box;Kind kind;Id id;};
struct Group {
    std::vector<const Entry*> items;
    const Entry& Head()const{return *items.front();}
    std::size_t DetailCount()const{
        return std::min<std::size_t>(items.size(),Head().icon=="ai"?1:3);
    }
    bool Contains(Id id)const{return id&&std::any_of(items.begin(),items.end(),[&](auto* e){return e->id==id;});}
};
struct Columns {
    Kind filter=Kind::All;
    std::array<int,3> limits{5,5,5};
    static constexpr float DefaultShare=.405f;
    float share=DefaultShare;
    bool folded=false,searching=false,menu=false;
    std::wstring query;
    std::vector<std::wstring> terms;
    WidgetRect field{};
    Id latest=0;
    void Search(std::wstring text){
        if(query==text)return;
        query=std::move(text);terms=Terms(query);
        listScroll=0;menu=false;ResetSelection();
    }
    bool Matches(const Entry& e)const{
        return std::all_of(terms.begin(),terms.end(),[&](const auto& word){
            return Find(e.title,word)>=0||Find(e.body,word)>=0||Find(e.source,word)>=0||Find(e.app,word)>=0;
        });
    }
    void Resize(float width,float x){
        const float inner=width-34;
        share=std::clamp((width-14-x)/inner,.28f,.6f);
    }
    bool unreadOnly=false;
    Id selected=0;
    float listScroll=0,detailScroll=0,listLimit=0,detailLimit=0,divider=0;
    // No history text is retained here, including after previews are disabled.
    IslandWindow::ReadMarkers read=std::make_shared<std::set<Id>>();
    std::vector<Action> actions;
    Id measuredHead=0;
    float measuredWidth=0;
    std::vector<float> heights;
    bool InFilter(const Entry& e)const{
        return filter==Kind::All||(filter==Kind::WeChat&&e.icon=="wechat")||(filter==Kind::QQ&&e.icon=="qq")||(filter==Kind::AI&&e.icon=="ai");
    }
    bool Unread(const Entry& e)const{return Message(e)&&e.id&&!Previous(e)&&!read->count(e.id);}
    bool HasUnread(const Rows& rows)const{
        return std::any_of(rows.begin(),rows.end(),[this](const Entry& e){return Unread(e);});
    }
    void ResetSelection(){menu=false;selected=0;detailScroll=detailLimit=0;actions.clear();}
    void Update(const Rows* rows,const Rows* previous=nullptr){
        actions.clear();heights.clear();measuredHead=0;
        if(!rows){*this={};return;}
        std::unordered_set<Id> present;
        for(const auto& item:*rows)present.insert(item.id);
        for(auto it=read->begin();it!=read->end();)if(!present.count(*it))it=read->erase(it);else ++it;
        const auto first=std::find_if(rows->begin(),rows->end(),[this](const auto& e){return InFilter(e)&&Matches(e);});
        const Id newest=first==rows->end()?0:first->id;
        // A richer replacement for a generic alert can keep its original
        // ID and move to the front, or update an already visible head.
        bool changed=newest&&(newest>latest||(newest!=latest&&present.count(latest)));
        if(previous&&newest&&newest==latest){
            const auto old=std::find_if(previous->begin(),previous->end(),[newest](const auto& e){return e.id==newest;});
            changed=old!=previous->end()&&(old->title!=first->title||old->body!=first->body);
        }
        if(changed){ResetSelection();listScroll=0;}
        else if(selected&&!present.count(selected))ResetSelection();
        latest=newest;
    }
    using GroupKey=std::tuple<std::string_view,std::wstring_view,std::wstring_view>;
    static GroupKey Key(const Entry& e){
        return {e.icon,e.app,e.conversation.empty()?e.title:e.conversation};
    }
    static bool Same(const Entry& a,const Entry& b){
        return a.id==b.id||(CanGroup(a)&&CanGroup(b)&&Key(a)==Key(b));
    }
    std::vector<Group> Groups(const Rows& rows)const{
        // Cap raw entries before search, unread filtering and grouping.
        const auto cap=filter==Kind::All?rows.size():static_cast<std::size_t>(std::clamp(limits[static_cast<unsigned>(filter)-1],1,15));
        std::vector<Group> groups;
        std::map<GroupKey,std::size_t> index;
        std::size_t used=0;
        for(const auto& row:rows){
            if(!InFilter(row))continue;
            if(++used>cap)break;
            if(!Matches(row))continue;
            if(CanGroup(row)){
                const auto [it,inserted]=index.try_emplace(Key(row),groups.size());
                if(!inserted){groups[it->second].items.push_back(&row);continue;}
            }
            groups.push_back({{&row}});
        }
        if(unreadOnly)groups.erase(std::remove_if(groups.begin(),groups.end(),[&](const auto& group){
            return !group.Contains(selected)&&!UnreadGroup(group);
        }),groups.end());
        return groups;
    }
    bool UnreadGroup(const Group& group)const{
        return std::any_of(group.items.begin(),group.items.end(),[&](auto* row){return Unread(*row);});
    }
    void Select(const Rows& rows,const Entry& e,bool resetScroll=true){
        selected=e.id;menu=false;
        if(resetScroll)detailScroll=0;
        if(Message(e))for(const auto& g:Groups(rows))if(g.Contains(e.id))for(auto* item:g.items)read->insert(item->id);
    }
    void ToggleGroup(const Rows& rows,const Entry& e){
        bool markRead=false;
        for(const auto& item:rows)if(Same(e,item)&&Unread(item))markRead=true;
        for(const auto& item:rows)if(Same(e,item)){
            if(markRead)read->insert(item.id);else read->erase(item.id);
        }
        if(unreadOnly&&markRead)ResetSelection();
    }
    void Choose(Kind k,const Rows& rows){
        ResetSelection();listScroll=0;
        if(k==Kind::ReadAll){for(const auto& g:Groups(rows))for(auto* row:g.items)if(Message(*row))read->insert(row->id);unreadOnly=false;}
        else if(k==Kind::Unread)unreadOnly=!unreadOnly;
        else {filter=k;unreadOnly=false;}
        const auto groups=Groups(rows);latest=groups.empty()?0:groups.front().Head().id;
    }
    void Scroll(float x,float dy){
        const bool left=x<divider;
        auto& offset=left?detailScroll:listScroll;
        offset=std::clamp(offset+dy,0.f,left?detailLimit:listLimit);
    }
    int Add(WidgetRect box,Kind kind,Id id=0,float slide=0){
        box.x+=slide;
        const int hit=FirstHit+static_cast<int>(actions.size());
        actions.push_back({box,kind,id});return hit;
    }
    void Filters(WidgetCanvas& c,float w,float y,float a,const IslandHover& hover,bool en,float slide=0){
        const float total=en?186.f:164.f;
        const float x=w-total-44;
        auto left=x;
        if(searching||!query.empty()){
            c.Rounded({left,y,total+30,28},8,White,.12f*a);
            field={left+9,y+3,total-3,22};
            Add(field,Kind::Search,0,slide);
            if(!searching)Label(c,query,field,12,.92f*a);
            const int hit=Add({left+total+5,y+1,24,26},Kind::CloseSearch,0,slide);
            const auto mid=left+total+17;
            for(float d:{-4.f,4.f})c.Line(mid-4,y+14+d,mid+4,y+14-d,White,(.64f+.36f*hover(hit))*a,1.3f);
            return;
        }
        c.Rounded({left,y,total,28},8,White,.06f*a);
        const std::wstring labels[]={en?L"All":L"全部",en?L"WeChat":L"微信",L"QQ",L"AI"};
        for(int i=0;i!=4;++i){
            const float width=i==1?(en?65.f:43.f):i==3?36.f:i==2?41.f:44.f;
            const auto k=static_cast<Kind>(i);
            const WidgetRect box{left,y,width,28};
            const auto hit=Add(box,k,0,slide);
            if(filter==k||hover(hit)>0)c.Rounded({left+2,y+2,width-4,24},6,White,(filter==k?.15f:.075f*hover(hit))*a);
            c.Text(labels[i],box,11.5f,White,(filter==k?.99f:.64f)*a,filter==k?Bold:Normal,Middle);
            left+=width;
        }
        field={x+9,y+3,total-3,22};
        const auto hit=Add({left+2,y,28,28},Kind::Search,0,slide);
        const auto ink=(.53f+.47f*hover(hit))*a;
        c.AnnularSector(left+15,y+13,4,5.25f,0,360,White,ink);
        c.Line(left+18,y+16,left+22,y+20,White,ink,1.3f);
    }
    static void Thumb(WidgetCanvas& c,WidgetRect box,float limit,float scroll,float a){
        if(limit<=0||box.height<15)return;
        const float h=std::max(16.f,box.height*box.height/(box.height+limit));
        c.Rounded({box.x+box.width-2,box.y+(box.height-h)*scroll/limit,2.4f,h},1.2f,0xb9c4d7,.34f*a);
    }
    static void Label(WidgetCanvas& c,const std::wstring& text,WidgetRect box,float size,float opacity,bool bold=false,WidgetTextAlign align=WidgetTextAlign::Left){
        const auto weight=bold?Bold:Normal;
        if(box.width<=0||box.height<=0)return;
        c.Text(FitWeightedText(c,text,box.width,size,weight),box,size,White,opacity,weight,align);
    }
    static void Symbol(WidgetCanvas& c,Kind k,float x,float y,float a,bool check=false){
        const auto line=[&](float x0,float y0,float x1,float y1){c.Line(x+x0,y+y0,x+x1,y+y1,White,a,1.2f);};
        if(check){line(-5,0,-1,4);line(-1,4,5,-4);}
        else if(k==Kind::Remove){
            line(-6,-4,6,-4);line(-2,-6,2,-6);line(-4,-2,-3,5);line(-3,5,3,5);line(3,5,4,-2);
            line(-1,-1,-1,3);line(1,-1,1,3);
        }else if(k==Kind::Copy){
            line(-5,-2,-5,5);line(-5,5,2,5);line(-2,-5,5,-5);line(5,-5,5,2);line(5,2,-2,2);line(-2,2,-2,-5);
        }else if(k==Kind::Back){line(2,-5,-3,0);line(-3,0,2,5);}
    }
    template<class Icon>
    void Draw(WidgetCanvas& c,const Rows& rows,float width,float height,float alpha,float slide,
              bool en,const IslandHover& hover,int copied,bool allowOpen,bool allowDelete,Icon icon){
        actions.clear();
        if(alpha<.01f||width<265||height<160)return;
        const bool dual=width>=540;
        const bool detailOnly=!dual&&selected!=0;
        const bool secondHeader=width<454;
        const float top=secondHeader?62.f:40.f;
        if(secondHeader)Filters(c,width,32,alpha,hover,en,slide);
        const bool rail=dual&&folded;
        // Match NoticeColumns' 40.5% default share and 228/170 DIP minima.
        const float inner=width-34;
        const float split=dual?width-14-(rail?53.f:std::clamp(inner*share,228.f,inner-170.f)):0;
        divider=detailOnly?width:split;
        const auto groups=Groups(rows);
        const Group* current=nullptr;
        for(const auto& group:groups)if(group.Contains(selected)){current=&group;break;}
        if(!current&&dual&&!groups.empty()){
            current=&groups.front();
            selected=current->Head().id;
            for(auto* e:current->items)if(Message(*e))read->insert(e->id);
        }
        const auto now=std::chrono::duration_cast<std::chrono::seconds>(std::chrono::system_clock::now().time_since_epoch()).count();
        if(dual){
            const float center=(top+height-14)*.5f;
            const auto toggle=Add({split-6,center-14,12,28},Kind::Fold,0,slide);
            const auto grip=rail?-2:Add({split-6,top,12,height-top-14},Kind::Split,0,slide);
            const float lit=rail?1.f:std::max(hover(grip),hover(toggle));
            c.Line(split,top,split,height-14,White,(.12f+.26f*lit)*alpha,1.f+.6f*lit);
            if(lit>0){
                c.Rounded({split-6,center-13,12,26},6,0x222224,alpha*lit);
                const float sign=rail?-1.f:1.f;
                for(float d:{-4.f,4.f})c.Line(split-sign*2,center+d,split+sign*2,center,White,.84f*alpha*lit,1.3f);
            }
            if(current&&Message(current->Head())){
                static const auto wechat=Glow(0x21ad83),qq=Glow(0x418ace),ai=Glow(0x8670d4);
                const auto& key=current->Head().icon;
                c.ImageBitmap(key=="qq"?qq:key=="ai"?ai:wechat,{1,top-10,split-8,height-top},alpha);
            }
        }
        // Only rows that intersect their viewport are shaped or hit-testable.
        if(!detailOnly){
            const float left=dual?split+7:12,right=width-15;
            const float gap=right-left;
            const float controls=en?108.f:82.f;
            const float rowTop=top+34;
            auto seconds=static_cast<std::time_t>(now);
            std::tm local{};
            localtime_s(&local,&seconds);
            local.tm_hour=local.tm_min=local.tm_sec=0;local.tm_isdst=-1;
            const auto midnight=std::mktime(&local);
            std::size_t count=0,today=0;
            for(const auto& g:groups)for(const auto row:g.items){
                ++count;
                if(row->displayedAt>=midnight)++today;
            }
            if(!rail){
                Label(c,en?L"Notifications":L"通知",{left+7,top,gap-controls-8,29},15,alpha,true);
                const float offset=en?108.f:43.f;
                if(gap-controls-offset>=40){
                    auto summary=std::to_wstring(count)+(en?L" items":L" 条");
                    if(today&&today==count&&gap-controls-offset>=84)
                        summary=en?std::to_wstring(today)+L" today":L"今天 "+summary;
                    Label(c,summary,{left+offset,top,gap-controls-offset,29},11.5f,.57f*alpha);
                }
                const WidgetRect unread{right-controls,top+2,controls-48,25};
                const WidgetRect allRead{right-48,top+2,24,25},more{right-24,top+2,24,25};
                const auto unreadHit=Add(unread,Kind::Unread,0,slide);
                const auto allHit=Add(allRead,Kind::ReadAll,0,slide);
                const auto moreHit=Add(more,Kind::More,0,slide);
                if(unreadOnly||hover(unreadHit)>0)c.Rounded(unread,7,Blue,(unreadOnly?.23f:.12f*hover(unreadHit))*alpha);
                if(hover(allHit)>0)c.Rounded(allRead,7,White,.1f*alpha*hover(allHit));
                if(hover(moreHit)>0||menu)c.Rounded(more,7,White,.1f*alpha*(menu?1.f:hover(moreHit)));
                c.Text(en?L"Unread":L"未读",unread,11,unreadOnly?0x80c6ff:White,.67f*alpha,Normal,Middle);
                const float x=right-36,y=top+14;
                c.Line(x-5,y,x-2,y+3,White,.65f*alpha,1.1f);
                c.Line(x-2,y+3,x+4,y-3,White,.65f*alpha,1.1f);
                c.Line(x+1,y+3,x+5,y-1,White,.65f*alpha,1.1f);
                for(const auto dx:{-4.f,0.f,4.f})c.Ellipse({right-13+dx,y-1,2,2},White,.65f*alpha);
            }else Label(c,std::to_wstring(count),{left,top,gap,29},12,.68f*alpha,true,Middle);
            WidgetRect viewport{left,rowTop,gap,std::max(0.f,height-rowTop-16)};
            listLimit=std::max(0.f,RowStep*static_cast<float>(groups.size())-2-viewport.height);
            listScroll=std::clamp(listScroll,0.f,listLimit);
            if(groups.empty()){
                c.Text(rail?L"—":!terms.empty()?(en?L"No matches":L"没有匹配的通知"):unreadOnly?(en?L"No unread messages":L"暂无未读消息"):(en?L"No notifications":L"暂无通知"),
                       {left,rowTop+viewport.height*.42f,gap,22},12,White,.55f*alpha,Normal,Middle);
            }else if(c.PushClip(viewport)){
                const auto start=static_cast<std::size_t>(listScroll/RowStep);
                const float bottom=viewport.y+viewport.height;
                for(auto i=start;i<groups.size();++i){
                    const float y=rowTop+static_cast<float>(i)*RowStep-listScroll;
                    if(y>=bottom)break;
                    const auto& group=groups[i];const auto& e=group.Head();
                    const WidgetRect row{left,y,gap-(listLimit>0?9.f:0.f),RowStep};
                    const float y0=std::max(viewport.y,row.y),y1=std::min(bottom,row.y+row.height);
                    if(y1<=y0)continue;
                    const int hit=Add({row.x,y0,row.width,y1-y0},Kind::Select,e.id,slide);
                    if(&group==current||hover(hit)>0)c.Rounded(row,10,White,(&group==current?.135f:.075f*hover(hit))*alpha);
                    icon(e,row.x+8,y+13,24,alpha);
                    if(UnreadGroup(group)){
                        c.Ellipse({row.x+26,y+10,8,8},0,alpha);
                        c.Ellipse({row.x+27.5f,y+11.5f,5,5},Blue,alpha);
                    }
                    if(rail)continue;
                    const float labelX=row.x+42,span=row.width-50;
                    const auto meta=(group.items.size()>1?std::to_wstring(group.items.size())+(en?L" · ":L" 条 · "):L"")+Age(e,en,now);
                    const float stamp=std::min(span*.49f,c.MeasureText(meta,11.f)+2);
                    Label(c,e.title,{labelX,y+7,span-stamp-4,20},13.f,alpha,true);
                    Label(c,meta,{labelX+span-stamp,y+7,stamp,20},11,.58f*alpha,false,Right);
                    Label(c,Preview(e,en,terms),{labelX,y+24,span,20},12.f,.67f*alpha);
                }
                c.PopClip();Thumb(c,viewport,listLimit,listScroll,alpha);
            }
        }
        if(!current){
            detailLimit=0;
            if(dual)c.Text(en?L"Select a notification":L"选择一条通知查看详情",{20,height*.49f,split-40,23},13,
                            White,.47f*alpha,Normal,Middle);
            return;
        }
        const auto& head=current->Head();
        const auto& items=current->items;
        // Only the detail panel is shortened. Keep the entire group in
        // the list for counts, search, unread state and retention.
        const auto shown=current->DetailCount();
        const auto& identity=head.app.empty()?head.source:head.app;
        const float left=20,right=divider-20,span=right-left;
        const float footer=height-47;
        const bool tight=height<277||secondHeader||shown==3;
        const float iconSize=tight?32.f:52.f;
        const float iconY=top+(tight?23.f:38.f);
        float heading=left;
        if(!dual){
            const WidgetRect back{left-5,top-2,28,25};
            const int backHit=Add(back,Kind::Back,0,slide);
            if(hover(backHit)>0)c.Rounded(back,7,White,.12f*alpha*hover(backHit));
            Symbol(c,Kind::Back,back.x+12,back.y+12,alpha);
            heading+=24;
        }
        const bool hasUnread=UnreadGroup(*current);
        Label(c,shown>1?(items.size()>shown?(en?L"Latest ":L"最近 "):L"")+std::to_wstring(shown)+(en?L" messages":L" 条消息"):
            en?L"Latest":L"最新",{heading,top,span*.45f,21},11,.68f*alpha,true);
        if(Message(head)&&!Previous(head)){
            const WidgetRect toggle{right-(en?95.f:73.f),top-1,en?95.f:73.f,23};
            const int hit=Add(toggle,Kind::Toggle,head.id,slide);
            if(hover(hit)>0)c.Rounded(toggle,6,White,.12f*alpha*hover(hit));
            c.Text(hasUnread?(en?L"Mark read":L"标为已读"):(en?L"Mark unread":L"标为未读"),
                   toggle,10.8f,White,.67f*alpha,Normal,Right);
        }else Label(c,L"Windows",{right-79,top,79,21},11,.52f*alpha,false,Right);
        icon(head,left,iconY,iconSize,alpha);
        const float textX=left+iconSize+20;
        Label(c,identity+L" · "+Age(head,en,now),{textX,iconY+(tight?-2.f:4.f),right-textX,17},12.f,.61f*alpha);
        Label(c,head.title,{textX,iconY+(tight?13.f:21.f),right-textX,tight?22.f:29.f},tight?14.f:20.f,alpha,true);
        const float y0=iconY+iconSize+(tight?7.f:19.f);
        const WidgetRect box{left,y0,span,std::max(1.f,footer-y0-10)};
        const float textWidth=span-14;
        const bool group=shown>1;
        float total=0;
        // On repeated paints, scroll and hover do not need fresh DirectWrite
        // layouts. Update() invalidates measurements before replacing the rows.
        if(measuredHead!=head.id||measuredWidth!=textWidth||heights.size()!=shown){
            measuredHead=head.id;measuredWidth=textWidth;heights.clear();
            for(std::size_t i=0;i<shown;++i){
                const auto* entry=items[i];
                const auto& line=entry->body.empty()?entry->title:entry->body;
                heights.push_back(std::max(19.f,c.MeasureWrappedText(line,textWidth,14.f)));
            }
        }
        for(const auto size:heights)total+=size+(group?30.f:0.f);
        detailLimit=std::max(0.f,total-box.height);
        detailScroll=std::clamp(detailScroll,0.f,detailLimit);
        const Entry* active=&head;
        for(std::size_t i=0;i<shown;++i)if(items[i]->id==selected)active=items[i];
        if(c.PushClip(box)){
            float y=y0-detailScroll;
            const float bottom=y0+box.height;
            for(std::size_t i=0;i<shown;++i){
                const auto& entry=*items[i];
                const auto end=y+heights[i]+(group?30.f:0.f);
                if(y>=bottom)break;
                if(end>y0){
                    if(group){
                        const auto from=std::max(y0,y),to=std::min(end-4,bottom);
                        if(to>from){
                            const auto hit=Add({left,from,span-6,to-from},Kind::Pick,entry.id,slide);
                            if(&entry==active||hover(hit)>0)c.Rounded({left,y,span-6,end-y-5},7,White,(&entry==active?.07f:.04f*hover(hit))*alpha);
                        }
                        Label(c,entry.time,{left+5,y+1,textWidth,16},10,.56f*alpha);
                    }
                    const auto& body=entry.body.empty()?entry.title:entry.body;
                    c.WrappedText(body,{left+(group?5.f:0.f),y+(group?19.f:0.f),textWidth,heights[i]},14.f,
                                  White,(!Message(entry)||HasText(entry)?.94f:.59f)*alpha);
                }
                y=end;
            }
            c.PopClip();Thumb(c,box,detailLimit,detailScroll,alpha);
        }
        auto action=[&](Kind kind,float x,bool enabled){
            const WidgetRect b{x,footer,32,32};
            const auto hit=enabled?Add(b,kind,active->id,slide):-2;
            c.Rounded(b,16,White,(.07f+.10f*hover(hit))*alpha);
            Symbol(c,kind,x+16,footer+16,(enabled?.91f:.3f)*alpha,enabled&&copied==hit);
        };
        action(Kind::Remove,left,allowDelete);
        action(Kind::Copy,left+40,HasText(*active));
        if(allowOpen&&active->icon!="ai"){
            const WidgetRect open{right-82,footer,82,32};
            const auto hit=Add(open,Kind::Open,active->id,slide);
            c.Rounded(open,16,White,(.98f-.16f*hover(hit))*alpha);
            c.Text(Message(*active)?(en?L"Open app":L"打开应用"):(en?L"Open":L"打开"),
                   open,12,0x101217,alpha,Bold,Middle);
        }
    }
};
} // namespace lume::platform::windows::notice_columns
