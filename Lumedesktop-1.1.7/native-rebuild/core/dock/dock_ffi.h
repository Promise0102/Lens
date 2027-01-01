#pragma once
#include "core/dock/dock_model.h"

// Borrowed inputs and index-only results shared with rust/lens-core/src/dock.rs.
namespace lume::dock::ffi {
template<class T> struct View { const T* data; std::size_t len; };
template<class T> View<T> Span(const std::vector<T>& v){return {v.data(),v.size()};}
using Text=View<char>;
inline Text Bytes(std::string_view s){return {s.data(),s.size()};}
struct Window { Text key; std::uint64_t handle; };
struct App { Text key; bool thumbnails; };
struct Options {
    int position;
    bool launcher,start,manager,open,running,preview,animation,center,tray;
};
struct Candidate { Text key,search,name; };
struct Row { int kind; bool active; std::size_t source,program; };
struct Plan { const Row* rows; std::size_t len; };
struct Page { std::size_t start,end; };
enum class Action:unsigned { Append, PinAt, Move, Unpin };
struct Edit { Change change; int position; std::size_t slot; };
static_assert(sizeof(Options)==16&&offsetof(Options,tray)==12);
static_assert(sizeof(Row)==8+2*sizeof(std::size_t)&&offsetof(Row,source)==8);
static_assert(sizeof(Edit)==8+sizeof(std::size_t)&&sizeof(Text)==2*sizeof(std::size_t));
static_assert(static_cast<int>(Kind::NotificationArea)==9&&static_cast<int>(Change::Limit)==3);
constexpr int Animate=10;
extern "C" {
Plan lens_dock_windows(View<Window>,Text,bool,bool) noexcept;
std::uint64_t lens_dock_activate(View<std::uint64_t>,std::uint64_t) noexcept;
Text lens_dock_entry_name(Text) noexcept;
Plan lens_dock_members(std::size_t,bool,void*,bool(*)(void*,std::size_t) noexcept) noexcept;
Plan lens_dock_recyclable(View<Text>,Text,bool,const void*,bool(*)(const void*,std::size_t) noexcept) noexcept;
bool lens_dock_program_target(Text,bool) noexcept;
Plan lens_dock_icons(View<View<wchar_t>>,std::size_t) noexcept;
unsigned lens_dock_icon_pixels(unsigned,int,int) noexcept;
int lens_dock_artwork(Kind,Text) noexcept;
bool lens_dock_cover(Text,Text) noexcept;
Plan lens_dock_compose(const Options*,View<Text>,View<App>,Text,View<View<Text>>) noexcept;
Plan lens_dock_launchpad(View<Candidate>,std::size_t,std::size_t,View<Text>,View<Text>,View<Text>) noexcept;
Plan lens_dock_filter(Text,View<Text>) noexcept;
Plan lens_dock_moved(std::size_t,std::size_t,std::size_t) noexcept;
void lens_dock_release(Plan) noexcept;
int lens_dock_pages(std::size_t) noexcept;
Page lens_dock_page(std::size_t,int) noexcept;
bool lens_dock_movable(Kind) noexcept;
bool lens_dock_shortcut(unsigned) noexcept;
Edit lens_dock_edit(Action,std::size_t,int,std::size_t,std::size_t) noexcept;
}
// Session transactions extend the model operations in dock_model.cpp.
enum class SessionEdit : unsigned {
    CreateFirst=22, DeleteAndRestore, UnpinGroup, DropInto, DropOut, DropPins, Recycled,
    PlacePin, PlaceManager, RevealManager, SetManager, ArrangeLaunchpad, FlatMenu
};
struct SessionArgs {
    std::string_view id{},entry{};
    const std::vector<std::string>& paths={};
    std::size_t from=0,slot=0;
    const std::vector<std::string>& desktop={};
    bool* limited=nullptr;
};
Change EditSession(Preferences&,const TextKey&,SessionEdit,const SessionArgs&);
std::vector<std::string> PreviewPaths(const Collection&,const TextKey&);
struct Status {
    View<Text> names;
    Text material,load,error;
    std::size_t visible,missing,cached,pinned,added,removed;
    int selected;
    bool running,layers,registered,applied,saved;
};
struct Files {
    void* context;
    bool (*access)(void*,unsigned,Text,Text) noexcept;
};
extern "C" int lens_dock_files(const Files*,bool) noexcept;
extern "C" int lens_dock_middle_message(Text) noexcept;
std::string State(const Preferences&,const Status&);
bool UpdateSettings(Preferences&,std::size_t,std::size_t);
class Rows {
    Plan data;
public:
    explicit Rows(Plan rows):data(rows){}
    Rows(const Rows&)=delete;
    Rows& operator=(const Rows&)=delete;
    ~Rows(){lens_dock_release(data);}
    const Row* begin()const{return data.rows;}
    const Row* end()const{return data.len?data.rows+data.len:data.rows;}
    std::size_t size()const{return data.len;}
};
}
