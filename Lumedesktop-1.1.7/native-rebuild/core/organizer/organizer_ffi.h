#pragma once
#include "core/organizer/desktop_organization.h"
#include "core/organizer/organizer_store.h"

// Borrowed descriptors for rust/lens-core/src/organizer/ffi.rs. All buffers
// remain in their allocating runtime. No descriptor survives a call.
namespace lume::organizer::ffi {
template<class T> struct View {
    const T* data=nullptr;
    std::size_t len=0;
    const T* begin()const{return data;}
    const T* end()const{return len?data+len:data;}
};
template<class T> View<T> Span(const std::vector<T>& values){return {values.data(),values.size()};}
using Text=View<char>;
inline Text Bytes(std::string_view s){return {s.data(),s.size()};}
inline std::string Copy(Text t){return t.len?std::string(t.data,t.len):std::string{};}
inline std::vector<Text> Strings(const std::vector<std::string>& values){
    std::vector<Text> rows;rows.reserve(values.size());
    for(const auto& s:values)rows.push_back(Bytes(s));
    return rows;
}
inline std::vector<std::string> Unpack(View<Text> rows){
    std::vector<std::string> values;values.reserve(rows.len);
    for(auto s:rows)values.push_back(Copy(s));
    return values;
}

struct Entry { Text id,path,name;ItemKind kind;bool desktop,application; };
struct Tab {
    Text id,title,parent,active;
    View<Entry> items;
    View<Text> dismissed;
    Bounds bounds;
    Mode mode;
    Layout layout;
    Accent accent;
    DesktopRole role;
    int scale,spacing,slot;
    bool positioned,enabled,locked,frosted,transparent,acrylic,names,hidden;
};
struct Model {
    View<Tab> tabs;
    Text inbox;
    View<Text> ignored;
    bool manual,applicationsRetired,filesRetired,enabled,seeded,merged,replacement;
};
enum class Action {
    Default, Desktop, Validate, Encode, Decode, Load, Save, Create, Remove,
    Merge, Detach, MoveTab, SyncGroups, Custom, Prune, DeleteTab,
    Edit, Add, RemoveItem, RemoveFrom, Dismiss, MoveItems, Rename, Reset,
    Ensure, Restore, Scan, FirstWindow, HasVisible, WindowCount, CategoryCount,
    MergeDrop,MoveSlot,DetachDrop,CloseWindow,Setting,Shown,Instance,Snapshot,Message,Recycled,Runtime
};
enum class Setting : std::size_t {
    Enable,Disable,Liquid,Frosted,Acrylic,Transparent,NamesOn,NamesOff,Reset,Scale,Spacing,
    ResetVisible,Lock,Bounds,Collapse,Expand,List,Icons
};
struct Live {Text id;int material;bool transparent;};
struct Page {View<Live> live;View<std::size_t> counts;LoadState load;bool applied,saved;};
enum class WindowStep : unsigned char { Retire,Stop,Show };
struct WindowPlan {WindowStep steps[MaxStoredCollections];bool enabled;};
enum class FileAction{Exists,Read,Write,Rename,Remove};
using Key=Text(*)(void*,Text);
using Write=bool(*)(void*,Text);
struct Request {
    Model model{};
    Text id{},arg{},selected{};
    View<Text> ids{};
    View<Entry> batch{};
    Bounds bounds{};
    std::size_t index=0;
    WindowOperation operation=WindowOperation::Create;
    bool positioned=false,complete=false;
    void* context=nullptr;
    Key key=nullptr;
    bool (*emit)(void*,const Model*,Text)=nullptr;
    bool (*file)(void*,FileAction,Text,Text,Text*)=nullptr;
    unsigned parameter=0;
    const Page* page=nullptr;
    WindowPlan* plan=nullptr;
};
struct Reply {
    Change status;
    bool limited,activate;
    LoadState load;
    std::size_t count,dismiss;
};
struct Args{
    std::string_view id{},arg{};
    std::optional<Bounds> bounds{};
    std::size_t index=0;
    WindowOperation operation=WindowOperation::Create;
    std::string* text=nullptr;
    const TextKey* key=nullptr;
    const std::vector<Item>* items=nullptr;
    const std::vector<std::string>* ids=nullptr;
    const DesktopSnapshot* snapshot=nullptr;
    settings::IFileStore* files=nullptr;
    unsigned parameter=0;
    const Page* page=nullptr;
    WindowPlan* plan=nullptr;
};
Reply Run(Action,const State*,State*,const Args& args={},Collection* single=nullptr);
inline Reply Update(Action action,State& state,const Args& args={}){
    return Run(action,&state,&state,args);
}
enum class TextAction{Path,Title,Display};
static_assert(sizeof(Text)==2*sizeof(std::size_t)&&sizeof(Bounds)==16);
static_assert(sizeof(Entry)==3*sizeof(Text)+8&&sizeof(Model)==3*sizeof(Text)+8);
static_assert(offsetof(Tab,positioned)==6*sizeof(Text)+44);
static_assert(static_cast<int>(Change::Limit)==3&&static_cast<int>(WindowOperation::Detach)==5);
static_assert(static_cast<int>(Action::CategoryCount)==30&&static_cast<int>(Action::Runtime)==41);
static_assert(static_cast<int>(Setting::Icons)==17&&sizeof(WindowPlan)==72);
static_assert(sizeof(Live)==sizeof(Text)+8&&sizeof(Page)==2*sizeof(Text)+8);
extern "C" {
Reply lens_organizer_run(Action,const Request*) noexcept;
bool lens_organizer_id(Text) noexcept;
bool lens_organizer_bounds(Bounds) noexcept;
bool lens_organizer_text(TextAction,Text,ItemKind,void*,Write) noexcept;
Change lens_organizer_activate(Text,Text,Text,Text,Text,Text*) noexcept;
bool lens_organizer_visible(Text,Text,bool,bool) noexcept;
bool lens_organizer_archived(bool,Text,Text,DesktopRole) noexcept;
bool lens_organizer_terms(Text) noexcept;
std::size_t lens_organizer_search(Text,View<Text>,void*,Key,std::size_t*) noexcept;
Change lens_organizer_reorder(View<Text>,View<Text>,std::size_t*) noexcept;
}
}
