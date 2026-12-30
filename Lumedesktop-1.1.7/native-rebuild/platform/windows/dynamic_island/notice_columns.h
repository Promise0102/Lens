#pragma once
// Native Lens presentation inspired by MoFeng2223/BrimDeck's notice columns,
// session grouping and visible-row batching. See the BrimDeck attribution in
// the release notices. This implementation owns no receiver, disk or network.
#include "platform/windows/dynamic_island/island_window.h"
#include "platform/windows/widget_ui/text_fit.h"
#include <algorithm>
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
constexpr float Width=720.f,Height=310.f,RowStep=45.f;
constexpr int FirstHit=170;
constexpr auto Bold=WidgetTextWeight::Semibold;
constexpr auto Normal=WidgetTextWeight::Normal;
constexpr auto Middle=WidgetTextAlign::Center;
constexpr auto Right=WidgetTextAlign::Right;
constexpr unsigned White=0xffffff,Blue=0x339dff;
inline bool Message(const Entry& e){return e.icon=="wechat"||e.icon=="qq";}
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
    if(!Message(e)||!HasText(e)||e.title.empty()||e.title==e.source||e.title==e.body)return false;
    for(auto title:{L"微信",L"微信通知",L"微信提醒",L"QQ",L"腾讯QQ",L"QQ 通知",L"QQ 通知提醒",
                    L"收到一条新消息",L"收到新消息",L"新消息",L"New message",L"WeChat",L"Weixin",
                    L"QQ notification",L"WeChat alert",L"You have a new message"})
        if(e.title==title)return false;
    return true;
}
inline std::wstring Preview(const Entry& e,bool english){
    auto line=(e.body.empty()?(Message(e)?(english?L"No preview available":L"未提供消息正文"):e.source):e.body).substr(0,96);
    if(!line.empty()&&line.back()>=0xd800&&line.back()<=0xdbff)line.pop_back();
    for(auto& ch:line)if(ch<32||ch==0x2028||ch==0x2029)ch=L' ';
    return line;
}
inline std::wstring ShortTime(const Entry& e){
    const auto& t=e.time;
    return t.size()==16&&t[10]==L' '&&t[13]==L':'?t.substr(11):t;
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

enum class Kind { All, WeChat, QQ, Unread, ReadAll, Select, Pick, Toggle, Back, Remove, Copy, Open };
struct Action {WidgetRect box;Kind kind;Id id;};
struct Group {
    std::vector<const Entry*> items;
    const Entry& Head()const{return *items.front();}
    bool Contains(Id id)const{return id&&std::any_of(items.begin(),items.end(),[&](auto* e){return e->id==id;});}
};
struct Columns {
    Kind filter=Kind::All;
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
        return filter==Kind::All||(filter==Kind::WeChat&&e.icon=="wechat")||(filter==Kind::QQ&&e.icon=="qq");
    }
    bool Unread(const Entry& e)const{return Message(e)&&e.id&&!Previous(e)&&!read->count(e.id);}
    bool HasUnread(const Rows& rows)const{
        return std::any_of(rows.begin(),rows.end(),[this](const Entry& e){return Unread(e);});
    }
    void ResetSelection(){selected=0;detailScroll=detailLimit=0;actions.clear();}
    void Update(const Rows* rows){
        actions.clear();heights.clear();measuredHead=0;
        if(!rows){*this={};return;}
        const auto gone=[&](Id id){return std::none_of(rows->begin(),rows->end(),[id](const auto& e){return e.id==id;});};
        for(auto it=read->begin();it!=read->end();){if(gone(*it))it=read->erase(it);else ++it;}
        if(selected&&gone(selected))ResetSelection();
    }
    static bool Same(const Entry& a,const Entry& b){
        return a.id==b.id||(CanGroup(a)&&CanGroup(b)&&a.icon==b.icon&&a.title==b.title);
    }
    std::vector<Group> Groups(const Rows& rows)const{
        std::vector<Group> groups;
        for(const auto& row:rows){
            if(!InFilter(row))continue;
            const auto group=std::find_if(groups.begin(),groups.end(),[&](const auto& g){return Same(g.Head(),row);});
            if(group==groups.end())groups.push_back({{&row}});
            else group->items.push_back(&row);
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
        selected=e.id;
        if(resetScroll)detailScroll=0;
        if(Message(e))for(const auto& item:rows)if(Same(e,item))read->insert(item.id);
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
        if(k==Kind::ReadAll){for(const auto& row:rows)if(Message(row)&&InFilter(row))read->insert(row.id);unreadOnly=false;}
        else if(k==Kind::Unread)unreadOnly=!unreadOnly;
        else {filter=k;unreadOnly=false;}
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
    void Filters(WidgetCanvas& c,float w,float y,float a,int hover,bool en,float slide=0){
        const float total=en?166.f:146.f;
        float left=w-total-17;
        c.Rounded({left,y,total,24},8,White,.06f*a);
        const std::wstring labels[]={en?L"All":L"全部",en?L"WeChat":L"微信",L"QQ"};
        for(int i=0;i!=3;++i){
            const float width=i==1?(en?70.f:50.f):48.f;
            const auto k=static_cast<Kind>(i);
            const WidgetRect box{left,y,width,24};
            const auto hit=Add(box,k,0,slide);
            if(filter==k||hit==hover)c.Rounded({left+2,y+2,width-4,20},6,White,(filter==k?.15f:.075f)*a);
            c.Text(labels[i],box,11.5f,White,(filter==k?.99f:.66f)*a,filter==k?Bold:Normal,Middle);
            left+=width;
        }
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
              bool en,int hover,int copied,bool allowOpen,bool allowDelete,Icon icon){
        actions.clear();
        if(alpha<.01f||width<265||height<160)return;
        const bool dual=width>=540;
        const bool detailOnly=!dual&&selected!=0;
        const bool secondHeader=width<390;
        const float top=secondHeader?62.f:34.f;
        if(secondHeader)Filters(c,width,32,alpha,hover,en,slide);
        const float split=dual?std::clamp(width*.59f,280.f,width-251.f):0;
        divider=detailOnly?width:split;
        const auto groups=Groups(rows);
        const Group* current=nullptr;
        for(const auto& group:groups)if(group.Contains(selected)){current=&group;break;}
        if(!current&&dual&&!groups.empty())current=&groups.front();
        if(dual){
            c.Line(split,top+3,split,height-14,White,.12f*alpha,1);
            if(current&&Message(current->Head())){
                const auto tint=current->Head().icon=="qq"?0x298ee1u:0x21978eu;
                if(c.PushClip({1,top,split-3,height-top-6})){
                    for(int n=0;n<8;++n){
                        const float d=static_cast<float>(n)*14;
                        c.Ellipse({-100+d,top-120+d,530-2*d,380-2*d},tint,.012f*alpha);
                    }
                    c.PopClip();
                }
            }
        }
        // Only rows that intersect their viewport are shaped or hit-testable.
        if(!detailOnly){
            const float left=dual?split+8:12,right=width-13;
            const float gap=right-left;
            const float controls=en?144.f:118.f;
            const float rowTop=top+34;
            std::size_t count=0;
            for(const auto& g:groups)count+=g.items.size();
            Label(c,en?L"Notifications":L"通知",{left+7,top,gap-controls-10,29},14,alpha,true);
            if(gap>(en?313:221)){
                const auto offset=en?104.f:42.f;
                const auto suffix=en?L" items":L" 条";
                Label(c,std::to_wstring(count)+suffix,{left+offset,top,gap-controls-offset,29},10,.59f*alpha);
            }
            const WidgetRect unread{right-controls,top+2,controls*.45f,25};
            const WidgetRect allRead{unread.x+unread.width+3,top+2,controls-unread.width-3,25};
            const auto unreadHit=Add(unread,Kind::Unread,0,slide);
            const auto allHit=Add(allRead,Kind::ReadAll,0,slide);
            if(unreadOnly||hover==unreadHit)c.Rounded(unread,7,Blue,(unreadOnly?.23f:.12f)*alpha);
            if(hover==allHit)c.Rounded(allRead,7,White,.1f*alpha);
            c.Text(en?L"Unread":L"未读",unread,11,unreadOnly?0x80c6ff:White,.83f*alpha,Normal,Middle);
            c.Text(en?L"Read all":L"全部已读",allRead,11,White,.73f*alpha,Normal,Middle);
            WidgetRect viewport{left,rowTop,gap,std::max(0.f,height-rowTop-16)};
            listLimit=std::max(0.f,RowStep*static_cast<float>(groups.size())-2-viewport.height);
            listScroll=std::clamp(listScroll,0.f,listLimit);
            if(groups.empty()){
                c.Text(unreadOnly?(en?L"No unread messages":L"暂无未读消息"):(en?L"No notifications":L"暂无通知"),
                       {left,rowTop+viewport.height*.42f,gap,22},12,White,.55f*alpha,Normal,Middle);
            }else if(c.PushClip(viewport)){
                const auto start=static_cast<std::size_t>(listScroll/RowStep);
                const float bottom=viewport.y+viewport.height;
                for(auto i=start;i<groups.size();++i){
                    const float y=rowTop+static_cast<float>(i)*RowStep-listScroll;
                    if(y>=bottom)break;
                    const auto& group=groups[i];const auto& e=group.Head();
                    const WidgetRect row{left,y,gap-(listLimit>0?6.f:0.f),RowStep-2};
                    const float y0=std::max(viewport.y,row.y),y1=std::min(bottom,row.y+row.height);
                    if(y1<=y0)continue;
                    const int hit=Add({row.x,y0,row.width,y1-y0},Kind::Select,e.id,slide);
                    if(&group==current||hit==hover)c.Rounded(row,10,White,(&group==current?.135f:.075f)*alpha);
                    icon(e,row.x+8,y+12,22,alpha);
                    if(UnreadGroup(group))c.Ellipse({row.x+26,y+9,6,6},Blue,alpha);
                    const float labelX=row.x+40,span=row.width-49;
                    const auto meta=(group.items.size()>1?std::to_wstring(group.items.size())+(en?L" · ":L" 条 · "):L"")+ShortTime(e);
                    const float stamp=std::min(span*.49f,c.MeasureText(meta,10.f)+2);
                    Label(c,e.title,{labelX,y+3,span-stamp-4,20},12.8f,alpha,true);
                    Label(c,meta,{labelX+span-stamp,y+3,stamp,20},10,.58f*alpha,false,Right);
                    Label(c,Preview(e,en),{labelX,y+22,span,20},11.5f,.65f*alpha);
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
        const auto& identity=head.source;
        const float left=20,right=divider-17,span=right-left;
        const float footer=height-45;
        const bool tight=height<277||secondHeader;
        const float iconSize=tight?32.f:44.f;
        const float iconY=top+(tight?23.f:31.f);
        float heading=left;
        if(!dual){
            const WidgetRect back{left-5,top-2,28,25};
            const int backHit=Add(back,Kind::Back,0,slide);
            if(backHit==hover)c.Rounded(back,7,White,.12f*alpha);
            Symbol(c,Kind::Back,back.x+12,back.y+12,alpha);
            heading+=24;
        }
        const bool hasUnread=UnreadGroup(*current);
        Label(c,items.size()>1?std::to_wstring(items.size())+(en?L" messages":L" 条消息"):
            en?L"Latest":L"最新",{heading,top,span*.45f,21},11,.68f*alpha,true);
        if(Message(head)&&!Previous(head)){
            const WidgetRect toggle{right-(en?95.f:73.f),top-1,en?95.f:73.f,23};
            const int hit=Add(toggle,Kind::Toggle,head.id,slide);
            if(hit==hover)c.Rounded(toggle,6,White,.12f*alpha);
            c.Text(hasUnread?(en?L"Mark read":L"标为已读"):(en?L"Mark unread":L"标为未读"),
                   toggle,10.8f,White,.67f*alpha,Normal,Right);
        }else Label(c,L"Windows",{right-79,top,79,21},11,.52f*alpha,false,Right);
        icon(head,left,iconY,iconSize,alpha);
        const float textX=left+iconSize+12;
        Label(c,identity+L"  ·  "+head.time,{textX,iconY-2,right-textX,17},10.7f,.65f*alpha);
        Label(c,head.title,{textX,iconY+13,right-textX,iconSize-10},tight?14.f:17.5f,alpha,true);
        const float y0=iconY+iconSize+(tight?7.f:12.f);
        const WidgetRect box{left,y0,span,std::max(1.f,footer-y0-10)};
        const float textWidth=span-14;
        const bool group=items.size()>1;
        float total=0;
        // On repeated paints, scroll and hover do not need fresh DirectWrite
        // layouts. Update() invalidates measurements before replacing the rows.
        if(measuredHead!=head.id||measuredWidth!=textWidth||heights.size()!=items.size()){
            measuredHead=head.id;measuredWidth=textWidth;heights.clear();
            for(const auto* entry:items){
                const auto& line=entry->body.empty()?entry->title:entry->body;
                heights.push_back(std::max(19.f,c.MeasureWrappedText(line,textWidth,13.f)));
            }
        }
        for(const auto size:heights)total+=size+(group?30.f:0.f);
        detailLimit=std::max(0.f,total-box.height);
        detailScroll=std::clamp(detailScroll,0.f,detailLimit);
        const Entry* active=&head;
        for(const auto* item:items)if(item->id==selected)active=item;
        if(c.PushClip(box)){
            float y=y0-detailScroll;
            const float bottom=y0+box.height;
            for(std::size_t i=0;i<items.size();++i){
                const auto& entry=*items[i];
                const auto end=y+heights[i]+(group?30.f:0.f);
                if(y>=bottom)break;
                if(end>y0){
                    if(group){
                        const auto from=std::max(y0,y),to=std::min(end-4,bottom);
                        if(to>from){
                            const auto hit=Add({left,from,span-6,to-from},Kind::Pick,entry.id,slide);
                            if(&entry==active||hover==hit)c.Rounded({left,y,span-6,end-y-5},7,White,(&entry==active?.07f:.04f)*alpha);
                        }
                        Label(c,entry.time,{left+5,y+1,textWidth,16},10,.56f*alpha);
                    }
                    const auto& body=entry.body.empty()?entry.title:entry.body;
                    c.WrappedText(body,{left+(group?5.f:0.f),y+(group?19.f:0.f),textWidth,heights[i]},13.f,
                                  White,(!Message(entry)||HasText(entry)?.94f:.59f)*alpha);
                }
                y=end;
            }
            c.PopClip();Thumb(c,box,detailLimit,detailScroll,alpha);
        }
        auto action=[&](Kind kind,float x,bool enabled){
            const WidgetRect b{x,footer,30,30};
            const auto hit=enabled?Add(b,kind,active->id,slide):-2;
            c.Rounded(b,15,White,(hover==hit?.17f:.07f)*alpha);
            Symbol(c,kind,x+15,footer+15,(enabled?.91f:.3f)*alpha,enabled&&copied==hit);
        };
        action(Kind::Remove,left,allowDelete);
        action(Kind::Copy,left+38,HasText(*active));
        if(allowOpen){
            const WidgetRect open{right-91,footer,91,30};
            const auto hit=Add(open,Kind::Open,active->id,slide);
            c.Rounded(open,15,White,(hover==hit?.82f:.98f)*alpha);
            c.Text(Message(*active)?(en?L"Open app":L"打开应用"):(en?L"Open":L"打开"),
                   open,12,0x101217,alpha,Bold,Middle);
        }
    }
};
} // namespace lume::platform::windows::notice_columns
