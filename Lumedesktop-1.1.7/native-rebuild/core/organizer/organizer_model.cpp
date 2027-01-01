#include "core/organizer/organizer_ffi.h"
#include <algorithm>
#include <utility>

namespace lume::organizer {
namespace ffi {
namespace {
Entry Row(const Item& i,bool application=false){
    return {Bytes(i.id),Bytes(i.path),Bytes(i.name),i.kind,i.desktop,application};
}
struct Input {
    std::vector<Tab> tabs;
    std::vector<std::vector<Entry>> items;
    std::vector<std::vector<Text>> dismissed;
    std::vector<Text> ignored;

    Model Borrow(const State* source,const Collection* single,bool full,bool removing){
        const auto size=single?1:source?source->collections.size():0;
        tabs.reserve(size);items.resize(size);dismissed.resize(size);
        for(std::size_t n=0;n<size;++n){
            const auto& c=single?*single:source->collections[n];
            if(full){
                items[n].reserve(c.items.size());
                for(const auto& i:c.items)items[n].push_back(Row(i));
            }
            if(full||removing)dismissed[n]=Strings(c.dismissed);
            tabs.push_back({Bytes(c.id),Bytes(c.title),Bytes(c.parent),Bytes(c.active),
                Span(items[n]),Span(dismissed[n]),c.bounds.value_or(Bounds{}),c.mode,c.layout,
                c.accent,c.desktopRole,c.iconScale,c.iconSpacing,c.glassSlot,c.bounds.has_value(),
                c.enabled,c.locked,c.frosted,c.transparent,c.acrylic,c.showNames,c.windowHidden});
        }
        if(!source)return {Span(tabs),{},{},false,false,false,true,false,false,false};
        const auto& fresh=source->newEntries;
        if(full||removing)ignored=Strings(fresh.ignored);
        return {Span(tabs),Bytes(fresh.collection),Span(ignored),source->manualOnly,
            source->applicationsRetired,source->filesRetired,fresh.enabled,fresh.seeded,
            fresh.defaultTabsMerged,fresh.replacementCollection};
    }
};
struct Context {
    const Args& args;
    State result{};
    std::string text{},scratch{};
    bool failed=false;
};

Text Normalize(void* ptr,Text value) noexcept{
    auto& context=*static_cast<Context*>(ptr);
    try{
        context.scratch=(*context.args.key)(std::string_view(value.data,value.len));
        return Bytes(context.scratch);
    }catch(...){context.failed=true;return {};}
}
bool File(void* ptr,FileAction action,Text name,Text data,Text* output) noexcept{
    auto& context=*static_cast<Context*>(ptr);
    if(context.failed)return false;
    try{
        auto& files=*context.args.files;
        const auto path=Copy(name);
        switch(action){
            case FileAction::Exists:return files.Exists(path);
            case FileAction::Read:
                if(!files.ReadBounded(path,MaxStateBytes,context.scratch))return false;
                *output=Bytes(context.scratch);return true;
            case FileAction::Write:return files.Write(path,Copy(data));
            case FileAction::Rename:return files.Rename(path,Copy(data));
            case FileAction::Remove:return files.Remove(path);
        }
    }catch(...){context.failed=true;}
    return false;
}
bool Emit(void* ptr,const Model* model,Text text) noexcept{
    auto& context=*static_cast<Context*>(ptr);
    if(context.failed)return false;
    try{
        context.text=Copy(text);
        if(!model)return true;
        auto& result=context.result;
        result.manualOnly=model->manual;result.applicationsRetired=model->applicationsRetired;
        result.filesRetired=model->filesRetired;
        result.newEntries={model->enabled,model->seeded,Copy(model->inbox),model->merged,
            model->replacement,Unpack(model->ignored)};
        result.collections.reserve(model->tabs.len);
        for(const auto& tab:model->tabs){
            auto& c=result.collections.emplace_back();
            c.id=Copy(tab.id);c.title=Copy(tab.title);c.parent=Copy(tab.parent);c.active=Copy(tab.active);
            if(tab.positioned)c.bounds=tab.bounds;
            c.mode=tab.mode;c.layout=tab.layout;c.accent=tab.accent;c.desktopRole=tab.role;
            c.iconScale=tab.scale;c.iconSpacing=tab.spacing;c.glassSlot=tab.slot;
            c.enabled=tab.enabled;c.locked=tab.locked;c.frosted=tab.frosted;c.transparent=tab.transparent;
            c.acrylic=tab.acrylic;c.showNames=tab.names;c.windowHidden=tab.hidden;
            c.dismissed=Unpack(tab.dismissed);c.items.reserve(tab.items.len);
            for(const auto& i:tab.items)c.items.push_back({Copy(i.id),Copy(i.path),Copy(i.name),i.kind,i.desktop});
        }
        return true;
    }catch(...){context.failed=true;return false;}
}
bool WriteText(void* output,Text t) noexcept{
    try{*static_cast<std::string*>(output)=Copy(t);return true;}catch(...){return false;}
}
std::optional<std::string> Transform(TextAction action,std::string_view s,ItemKind kind=ItemKind::File){
    std::string out;
    if(!lens_organizer_text(action,Bytes(s),kind,&out,WriteText))return {};
    return out;
}
bool IncludesItems(Action action,const Args& args){
    switch(action){
        case Action::Validate:case Action::Encode:case Action::Decode:case Action::Load:case Action::Save:
        case Action::Prune:case Action::DeleteTab:case Action::Add:case Action::MoveItems:case Action::Scan:case Action::Recycled:return true;
        case Action::Edit:return args.operation==WindowOperation::Remove;
        default:return false;
    }
}
void KeepItems(Collection& next,Collection& old){
    next.items=std::move(old.items);next.dismissed=std::move(old.dismissed);
}
}
Reply Run(Action action,const State* source,State* target,const Args& args,Collection* single){
    const auto full=IncludesItems(action,args);
    Input input;Context context{args};Request request;
    const bool removing=action==Action::RemoveItem||action==Action::RemoveFrom||action==Action::Dismiss;
    auto* focus=action==Action::RemoveFrom?Find(*target,args.id):action==Action::RemoveItem?single:nullptr;
    request.model=input.Borrow(source,single,full,removing);
    request.id=Bytes(args.id);request.arg=Bytes(args.arg);
    if(args.text&&action==Action::Edit)request.selected=Bytes(*args.text);
    request.positioned=args.bounds.has_value();request.bounds=args.bounds.value_or(Bounds{});
    request.index=args.index;request.operation=args.operation;
    request.parameter=args.parameter;request.page=args.page;request.plan=args.plan;
    std::vector<Text> ids;
    if(args.ids){ids=Strings(*args.ids);request.ids=Span(ids);}
    std::vector<Entry> rows;
    if(focus){
        const auto id=single?args.id:args.arg;
        const auto it=std::find_if(focus->items.begin(),focus->items.end(),[&](const auto& i){return i.id==id;});
        if(it!=focus->items.end()){
            request.index=static_cast<std::size_t>(it-focus->items.begin());
            rows.push_back(Row(*it));
        }
    }
    if(args.items){
        rows.reserve(args.items->size());for(const auto& i:*args.items)rows.push_back(Row(i));
    }
    if(args.snapshot){
        request.complete=args.snapshot->complete;
        if(request.complete){
            rows.reserve(args.snapshot->entries.size());
            for(const auto& e:args.snapshot->entries)rows.push_back(Row(e.item,e.application));
        }
    }
    request.batch=Span(rows);request.context=&context;request.emit=Emit;
    if(args.key&&*args.key)request.key=Normalize;
    if(args.files)request.file=File;
    const auto reply=lens_organizer_run(action,&request);
    if(context.failed)return {Change::Invalid,false,false,LoadState::Failed,0,0};
    if(reply.status!=Change::Changed)return reply;
    if(removing){
        // Plan indices are valid for the borrowed snapshot. Record the path
        // before erasing its source in case the caller supplied a view into it.
        if(reply.dismiss<=request.model.tabs.len){
            auto& paths=single?single->dismissed:reply.dismiss==target->collections.size()
                ?target->newEntries.ignored:target->collections[reply.dismiss].dismissed;
            if(focus)paths.push_back(focus->items[reply.count].path);
            else paths.emplace_back(args.id);
        }
        if(focus)focus->items.erase(focus->items.begin()+static_cast<std::ptrdiff_t>(reply.count));
        return reply;
    }
    if(args.text)*args.text=std::move(context.text);
    auto& next=context.result;
    if(single&&!next.collections.empty()){
        auto& updated=next.collections.front();
        if(!full)KeepItems(updated,*single);
        *single=std::move(updated);
    }
    if(target){
        // Window and tab edits borrow only metadata, even for very large groups.
        // Preserve addresses when a caller holds a Collection& across an edit.
        if(!full){
            for(auto& c:next.collections)if(auto* old=Find(*target,c.id))KeepItems(c,*old);
            next.newEntries.ignored=std::move(target->newEntries.ignored);
        }
        if(target->collections.size()==next.collections.size()){
            std::move(next.collections.begin(),next.collections.end(),target->collections.begin());
            target->newEntries=std::move(next.newEntries);
            target->applicationsRetired=next.applicationsRetired;target->filesRetired=next.filesRetired;
            target->manualOnly=next.manualOnly;
        }else *target=std::move(next);
    }
    return reply;
}
}
using namespace ffi;

State Defaults(){State s;Run(Action::Default,nullptr,&s);return s;}
bool ValidId(std::string_view id){return lens_organizer_id(Bytes(id));}
bool ValidBounds(const Bounds& bounds){return lens_organizer_bounds(bounds);}
std::optional<std::string> NormalizeLocalPath(std::string_view path){return Transform(TextAction::Path,path);}
std::optional<std::string> SanitizeTitle(std::string_view title){return Transform(TextAction::Title,title);}
std::string DisplayName(std::string_view path,ItemKind kind){return Transform(TextAction::Display,path,kind).value_or("");}
bool Valid(const State& state,const TextKey& key){
    Args a;a.key=&key;return Run(Action::Validate,&state,nullptr,a).status==Change::Changed;
}

// These accessors return pointers into host-owned vectors, never Rust storage.
const Collection* Find(const State& state,std::string_view id){
    for(const auto& c:state.collections)if(c.id==id)return &c;
    return nullptr;
}
Collection* Find(State& state,std::string_view id){
    return const_cast<Collection*>(Find(std::as_const(state),id));
}
const Collection* Host(const State& state,std::string_view id){
    const auto* c=Find(state,id);return c&&!c->parent.empty()?Find(state,c->parent):c;
}
std::vector<const Collection*> Tabs(const State& state,std::string_view id){
    const auto* host=Find(state,id);
    if(!host||!host->parent.empty())return {};
    std::vector<const Collection*> tabs{host};
    for(const auto& c:state.collections)if(c.parent==id)tabs.push_back(&c);
    return tabs;
}
const Collection* ActiveTab(const State& state,std::string_view id){
    const auto* host=Find(state,id);
    if(!host||!host->parent.empty())return nullptr;
    const auto* tab=host->active.empty()?nullptr:Find(state,host->active);
    return tab&&tab->parent==id?tab:host;
}
bool WindowVisible(const Collection& c){return lens_organizer_visible(Bytes(c.id),Bytes(c.parent),c.windowHidden,c.enabled);}
bool IsArchived(const State& s,const Collection& c){
    return lens_organizer_archived(s.manualOnly,Bytes(s.newEntries.collection),Bytes(c.id),c.desktopRole);
}
const Collection* FirstWindow(const State& s){
    const auto i=Run(Action::FirstWindow,&s,nullptr).count;
    return i<s.collections.size()?&s.collections[i]:nullptr;
}
bool HasVisibleWindow(const State& s){return Run(Action::HasVisible,&s,nullptr).count!=0;}
std::size_t WindowCount(const State& s){return Run(Action::WindowCount,&s,nullptr).count;}
std::size_t CategoryCount(const State& s){return Run(Action::CategoryCount,&s,nullptr).count;}
void UseCustomWindows(State& s){Update(Action::Custom,s);}
void SyncGroups(State& s){Update(Action::SyncGroups,s);}
bool PruneClosedEmpty(State& s){return Update(Action::Prune,s).status==Change::Changed;}
Change MergeGroup(State& s,std::string_view src,std::string_view dst){return Update(Action::Merge,s,{src,dst}).status;}
Change ActivateTab(State& s,std::string_view host,std::string_view tab){
    auto* h=Find(s,host);const auto* t=Find(s,tab);
    if(!h||!t)return Change::Invalid;
    Text next;
    const auto result=lens_organizer_activate(Bytes(h->id),Bytes(h->parent),Bytes(h->active),Bytes(t->id),Bytes(t->parent),&next);
    if(result==Change::Changed)h->active=Copy(next);
    return result;
}
Change DetachTab(State& s,std::string_view id,Bounds pos){return Update(Action::Detach,s,{id,{},pos}).status;}
Change MoveTab(State& s,std::string_view id,std::size_t to){return Update(Action::MoveTab,s,{id,{},{},to}).status;}
Change DeleteTab(State& s,std::string_view id){return Update(Action::DeleteTab,s,{id}).status;}
Change EditWindow(State& s,WindowOperation op,const std::string& id,std::string_view title,Bounds pos,std::string& selected){
    Args a{id,title,pos};a.operation=op;a.text=&selected;return Update(Action::Edit,s,a).status;
}
Change MoveItems(State& s,std::string_view src,std::string_view dst,const std::vector<std::string>& ids,const TextKey& key){
    Args a{src,dst};a.ids=&ids;a.key=&key;return Update(Action::MoveItems,s,a).status;
}
Change AddItems(Collection& c,const std::vector<Item>& items,const TextKey& key){
    Args a;a.items=&items;a.key=&key;return Run(Action::Add,nullptr,nullptr,a,&c).status;
}
Change RemoveItem(Collection& c,std::string_view id){return Run(Action::RemoveItem,nullptr,nullptr,{id},&c).status;}
Change RemoveItem(State& s,std::string_view group,std::string_view id){return Update(Action::RemoveFrom,s,{group,id}).status;}
void DismissDesktopPath(State& s,const std::string& path){Update(Action::Dismiss,s,{path});}
Change Rename(Collection& c,std::string_view title){return Run(Action::Rename,nullptr,nullptr,{title},&c).status;}
Change Reset(Collection& c){return Run(Action::Reset,nullptr,nullptr,{},&c).status;}
Change CreateCollection(State& s,std::string id,std::string_view title,std::optional<Bounds> bounds){
    return Update(Action::Create,s,{id,title,bounds}).status;
}
Change RemoveCollection(State& s,std::string_view id){return Update(Action::Remove,s,{id}).status;}
Change Reorder(Collection& c,const std::vector<std::string>& ids){
    std::vector<Text> current;current.reserve(c.items.size());
    for(const auto& item:c.items)current.push_back(Bytes(item.id));
    std::vector<std::size_t> order(current.size());
    const auto status=lens_organizer_reorder(Span(current),Span(Strings(ids)),order.data());
    if(status==Change::Changed){
        std::vector<Item> next;next.reserve(order.size());
        for(const auto i:order)next.push_back(std::move(c.items[i]));
        c.items=std::move(next);
    }
    return status;
}
bool HasSearchTerms(std::string_view query,const TextKey& key){return key&&lens_organizer_terms(Bytes(key(query)));}
std::vector<std::size_t> Search(const Collection& c,std::string_view query,const TextKey& key){
    if(!key)return {};
    std::vector<Text> names;names.reserve(c.items.size());
    for(const auto& item:c.items)names.push_back(Bytes(item.name));
    std::vector<std::size_t> matches(names.size());
    Args a;a.key=&key;Context context{a};
    matches.resize(lens_organizer_search(Bytes(key(query)),Span(names),&context,Normalize,matches.data()));
    if(context.failed)return {};
    return matches;
}
}
