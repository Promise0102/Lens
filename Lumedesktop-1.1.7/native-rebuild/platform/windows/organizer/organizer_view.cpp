#include "platform/windows/organizer/organizer_view.h"
#include "platform/windows/organizer/organizer_motion.h"
#include "platform/windows/organizer/organizer_text.h"
#include <algorithm>
#include <cmath>
#include <numeric>

namespace lume::platform::windows {
namespace {
bool Contains(WidgetRect r,float x,float y){
    return r.width>0&&r.height>0&&x>=r.x&&y>=r.y&&x<r.x+r.width&&y<r.y+r.height;
}
bool Intersects(WidgetRect a,WidgetRect b){
    return a.width>0&&a.height>0&&b.width>0&&b.height>0&&
        a.x<b.x+b.width&&a.x+a.width>b.x&&a.y<b.y+b.height&&a.y+a.height>b.y;
}
bool IsAutomaticNewEntriesCollection(const organizer::Collection& collection){
    return collection.id==organizer::NewEntriesDefaultCollectionId||
        collection.title==organizer::NewEntriesFallbackTitle;
}
std::vector<std::size_t> Visible(const organizer::Collection& collection,const OrganizerViewState& view){
    if(view.filtered)return view.visible;
    if(!view.order.empty())return view.order;
    std::vector<std::size_t> result(collection.items.size());
    std::iota(result.begin(),result.end(),0);
    return result;
}
void Outline(WidgetCanvas& canvas,WidgetRect r,float radius,float alpha,float thickness,std::uint32_t rgb=0xffffff){
    // Stroke the original SVG shape without filling its transparent interior.
    constexpr float pi=3.14159265358979323846f;
    const float cx[]={r.x+r.width-radius,r.x+r.width-radius,r.x+radius,r.x+radius};
    const float cy[]={r.y+radius,r.y+r.height-radius,r.y+r.height-radius,r.y+radius};
    float firstX=0,firstY=0,previousX=0,previousY=0;
    for(unsigned corner=0;corner<4;++corner)for(unsigned step=0;step<=12;++step){
        const float angle=(-.5f+static_cast<float>(corner)*.5f+static_cast<float>(step)/24)*pi;
        const float x=cx[corner]+std::cos(angle)*radius,y=cy[corner]+std::sin(angle)*radius;
        if(!corner&&!step){firstX=x;firstY=y;}
        else canvas.Line(previousX,previousY,x,y,rgb,alpha,thickness);
        previousX=x;previousY=y;
    }
    canvas.Line(previousX,previousY,firstX,firstY,rgb,alpha,thickness);
}
// Measure with the same DirectWrite face and size used for painting. A single
// long word is elided rather than leaving one letter stranded on another line.
std::size_t Boundary(const std::wstring& text,std::size_t i){
    if(i&&i<text.size()&&text[i]>=0xdc00&&text[i]<=0xdfff)--i;
    return i;
}
std::wstring ShortName(WidgetCanvas& canvas,const std::wstring& text,float width,float size,
                       WidgetTextWeight weight=WidgetTextWeight::Normal){
    if(canvas.MeasureText(text,size,weight)<=width)return text;
    std::size_t low=0,high=text.size();
    while(low<high){
        const auto mid=low+(high-low+1)/2;
        if(canvas.MeasureText(text.substr(0,Boundary(text,mid))+L"…",size,weight)<=width)low=mid;
        else high=mid-1;
    }
    auto prefix=text.substr(0,Boundary(text,low));
    while(!prefix.empty()&&prefix.back()==L' ')prefix.pop_back();
    return prefix+L"…";
}
void Name(WidgetCanvas& canvas,const std::wstring& text,WidgetRect r,float size,WidgetTextAlign align,
          bool centerVertically,WidgetTextWeight weight=WidgetTextWeight::Normal){
    if(r.width<=0||r.height<=0)return;
    if(centerVertically&&canvas.MeasureText(text,size,weight)<=r.width){
        canvas.Text(text,r,size,0xffffff,1,weight,align);
        return;
    }
    const float textHeight=canvas.MeasureWrappedText(text,r.width,size,weight,align);
    if(centerVertically)r.y+=std::max(0.f,(r.height-textHeight)/2);
    canvas.WrappedText(text,r,size,0xffffff,1,weight,align,textHeight>r.height);
}
constexpr float HeaderNameHeight=22.f;
constexpr float GridNameHeight=OrganizerLabelLineHeight*2;
float GridNameTop(float scale){return 52.5f*scale+3;}
void Fallback(WidgetCanvas& canvas,WidgetRect r,organizer::ItemKind kind){
    const auto rgb=kind==organizer::ItemKind::Folder?0xe9c366u:0xe6edf9u;
    canvas.Rounded({r.x+r.width*.16f,r.y+r.height*.08f,r.width*.68f,r.height*.84f},r.width*.14f,rgb,.95f);
    if(kind!=organizer::ItemKind::Folder)for(unsigned row=0;row<3;++row)
        canvas.Line(r.x+r.width*.32f,r.y+r.height*(.37f+row*.15f),
            r.x+r.width*(row==2?.55f:.68f),r.y+r.height*(.37f+row*.15f),0x8b9aba,.95f,1.5f);
}
WidgetRect IconBounds(WidgetRect r,bool collapsed,bool list,float scale=1,float lift=0,const WidgetRect* viewport=nullptr,
    float iconScale=1,bool showNames=true){
    WidgetRect icon=collapsed?WidgetRect{r.x+6,r.y+6,40,40}:
        list?WidgetRect{r.x+9,r.y+(r.height-24*iconScale)/2,24*iconScale,24*iconScale}:
        WidgetRect{r.x+(r.width-44*iconScale)/2,r.y+(showNames?8.5f*iconScale:0.f),44*iconScale,44*iconScale};
    const float growth=icon.width*(scale-1);
    icon.x-=growth/2;icon.y-=growth/2+lift;icon.width+=growth;icon.height+=growth;
    // 整格可见时只约束图标绘制范围；部分行和浮动拖动项仍按真实位置裁切。
    if(viewport&&(scale!=1||lift!=0)&&r.x>=viewport->x&&r.y>=viewport->y&&
        r.x+r.width<=viewport->x+viewport->width&&r.y+r.height<=viewport->y+viewport->height&&
        icon.width<=viewport->width&&icon.height<=viewport->height){
        icon.x=std::clamp(icon.x,viewport->x,viewport->x+viewport->width-icon.width);
        icon.y=std::clamp(icon.y,viewport->y,viewport->y+viewport->height-icon.height);
    }
    return icon;
}
void CountBadge(WidgetCanvas& canvas,WidgetRect icon,std::size_t count,WidgetRect clip){
    if(!count||clip.width<24||clip.height<20)return;
    const auto text=std::to_wstring(count);
    const float width=std::min(clip.width,std::max(24.f,canvas.MeasureText(text,11,WidgetTextWeight::Semibold)+12));
    const WidgetRect badge{std::clamp(icon.x+icon.width-10,clip.x,clip.x+clip.width-width),
        std::clamp(icon.y+icon.height-12,clip.y,clip.y+clip.height-20),width,20};
    canvas.Rounded(badge,7,0x246de0,.98f);
    Outline(canvas,{badge.x+.5f,badge.y+.5f,badge.width-1,badge.height-1},6.5f,.65f,1);
    canvas.Text(text,badge,11,0xffffff,1,WidgetTextWeight::Semibold,WidgetTextAlign::Center);
}
}
OrganizerCaption OrganizerLabel(WidgetCanvas& canvas,std::wstring text,float width){
    for(auto& c:text)if(c<32||c==0x2028||c==0x2029)c=L' ';
    constexpr auto size=OrganizerLabelSize;
    if(canvas.MeasureText(text,size)<=width)return {std::move(text),{}};
    // Prefer complete words, Chinese characters and CamelCase boundaries. Stop
    // as soon as the first line fills, even for extremely long filenames.
    std::size_t split=0;
    for(std::size_t i=1;i<text.size();++i){
        if(Boundary(text,i)!=i)continue;
        const auto a=text[i-1],b=text[i];
        const bool camel=(a>=L'a'&&a<=L'z'&&b>=L'A'&&b<=L'Z');
        if(a!=L' '&&b!=L' '&&a!=L'-'&&a!=L'_'&&!camel&&a<0x2e80&&b<0x2e80)continue;
        if(canvas.MeasureText(text.substr(0,i),size)>width)break;
        if(b==L' ')continue;
        if(i+2>=text.size()&&b<128&&a!=L' ')continue;
        // Balance CJK names such as 网易云 / 音乐 rather than a four-character
        // first line and one stray final character.
        if(split&&i+1==text.size()&&a>=0x2e80&&b>=0x2e80&&
           canvas.MeasureText(text.substr(split),size)<=width)break;
        split=i;
    }
    if(!split)return {ShortName(canvas,text,width,size),{}};
    auto top=text.substr(0,split),bottom=text.substr(split);
    while(!top.empty()&&top.back()==L' ')top.pop_back();
    return {std::move(top),ShortName(canvas,bottom,width,size)};
}
// Estimate the hit area independently of a canvas; long names get a tooltip.
float OrganizerTabWidth(const std::wstring& name){
    float text=0;
    for(const auto c:name){
        if(c>=0xdc00&&c<=0xdfff)continue;
        text+=c>=0x2e80?13.f:(c==L' '?3.6f:(c>=L'A'&&c<=L'Z')?8.4f:7.f);
    }
    return std::max(56.f,text+24);
}
OrganizerLayout LayoutOrganizer(float width,float height,const organizer::Collection& collection,const OrganizerViewState& view){
    OrganizerLayout result;
    result.collapsed=collection.mode==organizer::Mode::Collapsed&&!view.temporaryExpanded&&!view.folding;
    const float topTitle=result.collapsed?(height-HeaderNameHeight)/2:8.f+(1-view.unfold)*3.f;
    result.header={0,0,width,result.collapsed?height:static_cast<float>(OrganizerHeaderHeight)};
    const WidgetRect titleSpace{14,topTitle,std::max(0.f,width-28),HeaderNameHeight};
    result.title=titleSpace;
    result.title.width=std::min(titleSpace.width,OrganizerTabWidth(OrganizerWide(collection.title)));
    if(view.tabs.size()>1){
        result.tabStrip=titleSpace;
        if(view.liftedTab){
            // Only show an insertion strip during deliberate long-press reorder.
            float x=0;
            for(const auto& name:view.tabs){
                const float w=std::min(OrganizerTabWidth(name),titleSpace.width);
                result.tabs.push_back({titleSpace.x+x,topTitle,w,HeaderNameHeight});x+=w+4;
            }
            result.maxTabScroll=std::max(0.f,x-4-titleSpace.width);
            const float scroll=std::clamp(view.tabScroll,0.f,result.maxTabScroll);
            for(auto& tab:result.tabs)tab.x-=scroll;
            if(view.activeTab<result.tabs.size())result.title=result.tabs[view.activeTab];
        }else{
            // The active title alone can be lifted. All other space remains a
            // window drag area, including where the old search button used to be.
            const auto active=std::min(view.activeTab,view.tabs.size()-1);
            result.tabs.resize(view.tabs.size());
            result.title.width=std::min(titleSpace.width,OrganizerTabWidth(view.tabs[active]));
            result.tabs[active]=result.title;
        }
    }
    if(result.collapsed)return result;
    const auto indices=Visible(collection,view);
    if(view.searchOpen)result.searchInput={20,39,std::max(0.f,width-40),26};
    const float top=view.searchOpen?74.f:static_cast<float>(OrganizerHeaderHeight);
    constexpr float bottomMargin=13;
    result.viewport={12,top,std::max(0.f,width-24),std::max(0.f,height-top-bottomMargin)};
    const bool list=collection.layout==organizer::Layout::List;
    const float iconScale=static_cast<float>(std::clamp(collection.iconScale,50,120))/100;
    const float cellWidth=list?result.viewport.width:
        std::min(result.viewport.width,44.f*iconScale);
    const float cellHeight=list?std::max(42.f,42.f*iconScale):
        collection.showNames?GridNameTop(iconScale)+GridNameHeight+3:44.f*iconScale;
    const float gap=static_cast<float>(collection.iconSpacing)*(list?.5f:1.f);
    // Keep existing column counts at saved window widths. Reuse horizontal
    // slack for names rather than squeezing another tiny column into the panel.
    const float oldWidth=std::max(0.f,width-42);
    const std::size_t columns=list?1:std::max<std::size_t>(1,std::min<std::size_t>(indices.size(),
        static_cast<std::size_t>(std::max(1.f,std::floor((oldWidth+gap)/(cellWidth+gap))))));
    const auto rows=(indices.size()+columns-1)/columns;
    const float contentHeight=rows?static_cast<float>(rows)*(cellHeight+gap)-gap:0;
    result.maxScroll=std::max(0.f,contentHeight+6-result.viewport.height);
    const float scroll=std::clamp(view.scroll,0.f,result.maxScroll);
    const float gridWidth=static_cast<float>(columns)*cellWidth+static_cast<float>(columns-1)*gap;
    const float gridLeft=list?result.viewport.x:result.viewport.x+std::max(0.f,(result.viewport.width-gridWidth)/2);
    for(std::size_t i=0;i<indices.size();++i){
        const float x=gridLeft+static_cast<float>(i%columns)*(cellWidth+gap);
        const float y=top+static_cast<float>(i/columns)*(cellHeight+gap)-scroll;
        const WidgetRect cell{x,y,cellWidth,cellHeight};
        result.cells.push_back({indices[i],cell});
    }
    return result;
}
std::vector<LumeMaterialPanel> OrganizerSearchPanels(const OrganizerLayout& layout,const OrganizerViewState& view){
    // Ctrl+F retains keyboard search. There is no persistent glass lens.
    if(layout.collapsed||view.unfold<=0.f||!view.searchOpen)return {};
    const auto input=layout.searchInput;
    const float height=input.height+4;
    return {{input.x-6,input.y-2,input.width+12,height,height/2}};
}
void DrawOrganizer(WidgetCanvas& canvas,float width,float height,const organizer::Collection& collection,
    std::optional<std::size_t> hover,const OrganizerImage& image,const OrganizerViewState& view,const OrganizerMotionFrame* motion){
    const auto layout=LayoutOrganizer(width,height,collection,view);
    if(view.mergeTarget||(layout.collapsed&&view.dropTarget)){
        // 另一个收纳拖到这里松手即合并为标签。
        const float inset=layout.collapsed?2.f:8.f,radius=layout.collapsed?8.f:18.f;
        canvas.Rounded({inset,inset,width-2*inset,height-2*inset},radius,0x8bc8ff,.10f);
        Outline(canvas,{inset+.5f,inset+.5f,width-2*inset-1,height-2*inset-1},radius-.5f,.85f,1.6f);
    }
    if(view.liftedTab&&!layout.tabs.empty()){
        // Renaming covers the whole strip with a translucent editor.
        if(!view.titleEditing&&canvas.PushClip(layout.tabStrip)){
            for(std::size_t i=0;i<layout.tabs.size()&&i<view.tabs.size();++i){
                const auto r=layout.tabs[i];
                const bool active=i==view.activeTab,lifted=view.liftedTab&&*view.liftedTab==i;
                const bool hot=(view.hoverTab&&*view.hoverTab==i)||(view.dropTab&&*view.dropTab==i);
                if(lifted)canvas.Rounded(r,9,0x8bc8ff,.30f);
                else if(active||hot)canvas.Rounded(r,9,0xffffff,active?.16f:.08f);
                if(lifted||(view.dropTab&&*view.dropTab==i))
                    Outline(canvas,{r.x+.5f,r.y+.5f,r.width-1,r.height-1},8.5f,lifted?.95f:.8f,lifted?1.6f:1.2f);
                Name(canvas,view.tabs[i],{r.x+10,r.y,r.width-20,r.height},13,WidgetTextAlign::Center,true);
            }
            if(view.tabInsert){
                // Insertion bar between tabs where the lifted tab will land.
                const auto slot=std::min(*view.tabInsert,layout.tabs.size());
                const auto& edge=slot<layout.tabs.size()?layout.tabs[slot]:layout.tabs.back();
                const float x=slot<layout.tabs.size()?edge.x-2.f:edge.x+edge.width+1.f;
                canvas.Rounded({x-1.5f,edge.y+3,3,edge.height-6},1.5f,0x8bc8ff,1);
            }
            canvas.PopClip();
        }
    }else{
        const WidgetRect title{layout.title.x,layout.title.y,width-28,layout.title.height};
        if(!view.titleEditing){
            const auto label=OrganizerWide(collection.title);
            const auto shown=ShortName(canvas,label,title.width,13,WidgetTextWeight::Semibold);
            canvas.Text(shown,title,13,0xffffff,.98f,WidgetTextWeight::Semibold,WidgetTextAlign::Left);
        }
    }
    // A folded organizer is only its title/tab bar. Ignore any motion frame
    // retained from the expanded view and never ask for item icons here.
    if(layout.collapsed)return;
    if(view.searchOpen){
        if(!view.searchEditing){
            if(view.query.empty())canvas.Text(L"搜索名称或关键词",layout.searchInput,12,0xffffff,.6f,false,WidgetTextAlign::Center);
            else canvas.Text(OrganizerWide(view.query),layout.searchInput,12,0xffffff,1,false,WidgetTextAlign::Center);
        }
    }
    if(layout.cells.empty()&&!layout.collapsed){
        if(view.filtered)canvas.Text(L"没有找到匹配的项目",{29,layout.viewport.y+30,width-58,16},12,0xffffff,.7f,false,WidgetTextAlign::Center);
        else{
            const float center=(height+20)/2;
            Outline(canvas,{width/2-16,center-43.5f,32,32},10,.5f,1.3f);
            canvas.Line(width/2-7,center-27.5f,width/2+7,center-27.5f,0xffffff,.5f,1.3f);
            canvas.Line(width/2,center-34.5f,width/2,center-20.5f,0xffffff,.5f,1.3f);
            if(IsAutomaticNewEntriesCollection(collection)){
                canvas.Text(L"自动收纳桌面新项目",{24,center+8.5f,width-48,19},14,0xffffff,.83f,WidgetTextWeight::Medium,WidgetTextAlign::Center);
                canvas.Text(L"开启“自动收纳新图标”后，新出现的桌面项目会自动收集到这里",{24,center+36.5f,width-48,15},11,0xffffff,.5f,false,WidgetTextAlign::Center);
            }else{
                canvas.Text(L"把图标放进来",{24,center+8.5f,width-48,19},14,0xffffff,.83f,WidgetTextWeight::Medium,WidgetTextAlign::Center);
                canvas.Text(L"拖入快捷方式、文件或文件夹",{24,center+36.5f,width-48,15},11,0xffffff,.5f,false,WidgetTextAlign::Center);
            }
        }
    }
    if(!canvas.PushClip(layout.viewport))return;
    const bool list=collection.layout==organizer::Layout::List;
    const float iconScale=static_cast<float>(std::clamp(collection.iconScale,50,120))/100;
    if(motion){
        if(motion->external&&motion->feedback>0){
            canvas.Rounded(layout.viewport,8,0x8bc8ff,.10f*motion->feedback);
            const auto v=layout.viewport;
            Outline(canvas,{v.x+1,v.y+1,v.width-2,v.height-2},7,.8f*motion->feedback,1.5f);
        }
        for(const auto& slot:motion->slots){
            if(!Intersects(slot,layout.viewport))continue;
            canvas.Rounded(slot,8,0x8bc8ff,.075f*motion->feedback);
            Outline(canvas,{slot.x+2,slot.y+2,slot.width-4,slot.height-4},7,.45f*motion->feedback,1.2f);
        }
    }
    const auto drawCell=[&](std::size_t index,WidgetRect r,float scale,float lift,bool floating,bool showName=true){
        if(index>=collection.items.size())return;
        // Shell extraction belongs to OrganizerIconCache, never this paint path.
        const auto icon=IconBounds(r,layout.collapsed,list,scale,lift,
            motion&&!floating?&layout.viewport:nullptr,iconScale,collection.showNames);
        if(!Intersects(r,layout.viewport)&&(!motion||!Intersects(icon,layout.viewport)))return;
        const bool selected=std::find(view.selection.begin(),view.selection.end(),index)!=view.selection.end();
        const bool hot=hover&&*hover==index,chosen=selected||(view.selected&&*view.selected==index);
        const auto& item=collection.items[index];
        // As on the Windows desktop: a pale tile under the pointer, a stronger
        // blue one with an edge when selected. A dragged icon carries none.
        // Leave room for the lifted icon and all lines of its label.
        if((hot||chosen)&&!floating){
            WidgetRect tile{r.x+1,r.y+1,r.width-2,r.height-2};
            if(!list&&!layout.collapsed){
                const float top=r.y+2.34f*iconScale-8;
                tile={r.x-4,top,r.width+8,r.y+r.height-1-top};
                // A fully visible first row keeps its whole outline: the icon is
                // held inside the viewport there anyway (IconBounds).
                const auto v=layout.viewport;
                if(r.y>=v.y&&tile.y<v.y+1){tile.height-=v.y+1-tile.y;tile.y=v.y+1;}
            }
            const auto rgb=chosen?0x99d1ffu:0xcce8ffu;
            canvas.Rounded(tile,5,rgb,chosen?(hot?.4f:.32f):.18f);
            Outline(canvas,tile,5,chosen?.62f:.35f,1,rgb);
        }
        if(!canvas.ImageBitmap(image?image(item):nullptr,icon))Fallback(canvas,icon,item.kind);
        if(layout.collapsed||!showName||!collection.showNames)return;
        if(list){
            const WidgetRect label{r.x+21+24*iconScale,r.y+1,r.width-38-24*iconScale,r.height-2};
            canvas.Text(ShortName(canvas,OrganizerWide(item.name),label.width,12),label,12,0xffffff,1);
        }else{
            const auto margin=std::max(0.f,std::min(r.x-layout.viewport.x,
                layout.viewport.x+layout.viewport.width-r.x-r.width));
            const auto extra=std::min(margin,std::min(7.f,std::max(0.f,(static_cast<float>(collection.iconSpacing)-2)/2)));
            WidgetRect label{r.x-extra,r.y+GridNameTop(iconScale),r.width+2*extra,OrganizerLabelLineHeight};
            const auto lines=OrganizerLabel(canvas,OrganizerWide(item.name),label.width);
            canvas.Text(lines.first,label,OrganizerLabelSize,0xffffff,.98f,false,WidgetTextAlign::Center);
            if(!lines.second.empty()){
                label.y+=OrganizerLabelLineHeight;
                canvas.Text(lines.second,label,OrganizerLabelSize,0xffffff,.98f,false,WidgetTextAlign::Center);
            }
        }
    };
    if(motion){
        const auto primary=std::find_if(motion->cells.rbegin(),motion->cells.rend(),[](const auto& cell){return cell.floating;});
        // 浮动项最后绘制；移动名称但仅对图标应用缩放/抬升。
        for(const bool floating:{false,true}){
            if(floating&&motion->marquee){
                const auto r=*motion->marquee;
                canvas.Rounded(r,2,0x8bc8ff,.13f);
                Outline(canvas,r,2,.8f,1);
            }
            for(const auto& cell:motion->cells){
                if(cell.floating!=floating)continue;
                const auto r=cell.bounds;
                const bool companion=floating&&primary!=motion->cells.rend()&&cell.index!=primary->index;
                drawCell(cell.index,r,cell.scale,cell.lift,floating,!companion);
            }
        }
        if(motion->external&&motion->feedback>0){
            const auto v=layout.viewport;
            CountBadge(canvas,{v.x+v.width-34,v.y+8,20,20},motion->count,v);
        }else if(motion->count>1){
            if(primary!=motion->cells.rend())CountBadge(canvas,
                IconBounds(primary->bounds,layout.collapsed,list,primary->scale,primary->lift,nullptr,iconScale,collection.showNames),
                motion->count,layout.viewport);
        }
    }else for(const auto& cell:layout.cells){
        drawCell(cell.index,cell.bounds,1,0,false);
    }
    canvas.PopClip();
}
OrganizerHit HitOrganizer(float width,float height,const organizer::Collection& collection,float x,float y,const OrganizerViewState& view){
    const auto layout=LayoutOrganizer(width,height,collection,view);
    if(!layout.tabs.empty()){
        if(Contains(layout.tabStrip,x,y)){
            for(std::size_t i=0;i<layout.tabs.size();++i)
                if(Contains(layout.tabs[i],x,y))return {OrganizerHit::Kind::Tab,i};
            // Empty strip space still drags the window like the old title.
            return {OrganizerHit::Kind::Header,0};
        }
    }else if(Contains(layout.title,x,y))return {OrganizerHit::Kind::Title,0};
    if(Contains(layout.header,x,y))return {OrganizerHit::Kind::Header,0};
    if(!Contains(layout.viewport,x,y))return {};
    for(const auto& cell:layout.cells){
        if(!Intersects(cell.bounds,layout.viewport))continue;
        if(Contains(cell.bounds,x,y))return {OrganizerHit::Kind::Item,cell.index};
    }
    return {};
}
}
