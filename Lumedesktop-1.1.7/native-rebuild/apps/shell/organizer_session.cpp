#include "apps/shell/organizer_session.h"
#include "platform/windows/widget_ui/ui_font.h"
#include "platform/windows/widget_ui/direct_write_text.h"
#include "platform/windows/widget_ui/direct_write_edit.h"
#include "platform/windows/local_settings_file_store.h"
#include "platform/windows/organizer/organizer_view.h"
#include "platform/windows/organizer/organizer_text.h"
#include "platform/windows/organizer/organizer_icons.h"
#include "platform/windows/organizer/shell_drag.h"
#include "platform/windows/organizer/organizer_icon_protocol.h"
#include "platform/windows/organizer/organizer_icon_client.h"
#include "platform/windows/organizer/organizer_drop_target.h"
#include "platform/windows/organizer/organizer_motion.h"
#include "platform/windows/organizer/desktop_organizer_source.h"
#include "core/organizer/organizer_interaction.h"
#include "platform/windows/widget_ui/native_widget_window.h"
#include "platform/windows/widget_ui/LumeWidgetMenu.h"
#include "platform/windows/widget_ui/layered_surface.h"
#include "platform/windows/widget_ui/desktop_level.h"
#include <shellapi.h>
#include <shellscalingapi.h>
#include <shlobj.h>
#include <objbase.h>
#include <windowsx.h>
#include <objidl.h>
#include <gdiplus.h>
#include <filesystem>
#include <algorithm>
#include <atomic>
#include <cmath>
#include <map>
#include <optional>
#include <utility>
#include "core/organizer/organizer_ffi.h"
#include <array>

namespace lume::shell {
using namespace platform::windows;
using organizer::ffi::Setting;
namespace {
// The feature supplies the stricter expanded/collapsed tracking sizes through
// WM_GETMINMAXINFO; this envelope also permits mode changes on the same HWND.
constexpr int ExpandedMinWidth=120;
constexpr int ExpandedMinHeight=216;
constexpr int ExpandedMaxWidth=1200;
constexpr int ExpandedMaxHeight=720;
constexpr int DefaultWidth=420,DefaultHeight=392;
constexpr widget::Limits Limits{DefaultWidth,DefaultHeight,ExpandedMinWidth,OrganizerCollapsedHeight,ExpandedMaxWidth,ExpandedMaxHeight,true};
constexpr UINT SearchEditor=43101,TitleEditor=43102,CheckFocus=43103;
constexpr UINT PresentEditorMessage=WM_APP+0x6b1;
constexpr UINT_PTR EditorCaretTimer=43104;
constexpr UINT_PTR MotionTimer=43105;
constexpr UINT_PTR DropHoverTimer=43107;
constexpr UINT_PTR IconRetryTimer=43108;
// Long-press a tab to lift it out of its group; release on the strip reorders
// it, outside the window detaches it, over another collection's header moves
// it into that group. While the press is held, small hand movement does not start moving the whole window.
constexpr UINT_PTR TabPressTimer=43106;
constexpr wchar_t TabGhostClass[]=L"LumeOrganizerTabGhost";
// Icons dragged out over the desktop follow the pointer here, as on the Dock.
constexpr wchar_t RemoveGhostClass[]=L"LumeOrganizerDragIcon";
// Posted to the surviving target so a merge never destroys the window whose
// message handler is still on the stack.
constexpr UINT MergeCommand=43107;
struct EditorDib {
    HDC dc=nullptr;HBITMAP bitmap=nullptr;HGDIOBJ previous=nullptr;std::uint32_t* pixels=nullptr;
    EditorDib(int width,int height){
        dc=CreateCompatibleDC(nullptr);if(!dc)return;
        BITMAPINFO info{};info.bmiHeader.biSize=sizeof(BITMAPINFOHEADER);
        info.bmiHeader.biWidth=width;info.bmiHeader.biHeight=-height;
        info.bmiHeader.biPlanes=1;info.bmiHeader.biBitCount=32;
        void* bits=nullptr;bitmap=CreateDIBSection(dc,&info,DIB_RGB_COLORS,&bits,nullptr,0);
        if(bitmap){previous=SelectObject(dc,bitmap);pixels=static_cast<std::uint32_t*>(bits);}
    }
    ~EditorDib(){if(previous)SelectObject(dc,previous);if(bitmap)DeleteObject(bitmap);if(dc)DeleteDC(dc);}
    EditorDib(const EditorDib&)=delete;
    EditorDib& operator=(const EditorDib&)=delete;
};
std::string PathKey(std::string_view text){return OrganizerPathKey(text);}
std::wstring Wide(std::string_view text){return OrganizerWide(text);}
bool ItemHit(OrganizerHit hit){return hit.kind==OrganizerHit::Kind::Item;}
bool SameHit(OrganizerHit a,OrganizerHit b){return a.kind==b.kind&&a.index==b.index;}
bool SameShellParent(const std::vector<std::string>& paths){
    if(paths.size()<2)return true;
    const auto first=std::filesystem::path(Wide(paths.front())).parent_path().lexically_normal().wstring();
    if(first.empty())return false;
    return std::all_of(paths.begin()+1,paths.end(),[&](const auto& path){
        const auto parent=std::filesystem::path(Wide(path)).parent_path().lexically_normal().wstring();
        return !parent.empty()&&CompareStringOrdinal(first.c_str(),-1,parent.c_str(),-1,TRUE)==CSTR_EQUAL;
    });
}
std::wstring WindowText(HWND hwnd){
    const auto length=GetWindowTextLengthW(hwnd);
    if(length<0||length>1024)return {};
    std::wstring value(static_cast<std::size_t>(length)+1,L'\0');
    value.resize(static_cast<std::size_t>(GetWindowTextW(hwnd,value.data(),length+1)));
    return value;
}
std::string CreateUuid(){
    GUID guid{};if(FAILED(CoCreateGuid(&guid)))return {};
    wchar_t text[40]{};if(!StringFromGUID2(guid,text,40))return {};
    const std::wstring value(text);
    return OrganizerUtf8(std::wstring_view(value).substr(1,value.size()-2));
}
namespace shelf {
using namespace organizer::ffi;
using Indices=void(*)(void*,View<std::size_t>) noexcept;
struct Keyboard{
    std::size_t selected,count;unsigned key;
    bool ctrl,shift,alt,drag,pressed,search,temporary,collapsed,title,selection,filtered;
};
enum class Key{Pass,Handled,Cancel,CloseSearch,Collapse,Expand,SelectAll,Find,Menu,Rename,Open,Remove,Cycle,Tab,Focus,Move,Reveal};
struct Navigation{Key action;bool title;std::size_t target;};
enum class Menu{Ignore,Close,Create,Collapse,Expand,List,Icons,Liquid,Frosted,Reset,Settings,Lock,Remove,RemoveMany,Recycle,Transparent,Acrylic};
static_assert(sizeof(Keyboard)==32&&sizeof(Navigation)==16);
static_assert(LumeWidgetMenu::OrganizerRemoveIcon==13&&LumeWidgetMenu::OrganizerDeleteIcon==14&&
    LumeWidgetMenu::OrganizerMaterialNone==93&&LumeWidgetMenu::AcrylicCommand==1461);
enum class TabDrop{None,Merge,Move,Detach};
enum class Effect:unsigned{Edit,Runtime,Capture,Save,Revert,RestoreSelections,Stop,Commit};
enum class Status:unsigned{Ok,Invalid,Limit,Runtime,Save,Rollback};
enum class Batch:unsigned{Ok,Invalid,Missing,Runtime};
struct Placement{int x,y,width,height;UINT dpi;int font,weight,padding;};
struct Setup{UINT limit;bool centered,select;BYTE background;};
static_assert(sizeof(Setup)==8&&organizer::MaxTitleLength==80);
struct Frame{Text hint;UINT interval;float size;BYTE ink[2],background[2];bool visible,caret;};
enum class EditorKey:unsigned{Pass,Save,Cancel,Close,First,Blur};
struct EditorInput{EditorKey key;bool ime,filter,paint,commit;};
struct Request{bool visible,post;};
enum class Focus:unsigned{Ignore,Clear,Close,Collapse};
using HitKind=OrganizerHit::Kind;
struct Insertion{std::size_t index;int hint;};
enum class Wheel:unsigned{Ignore,Back,Next,Tabs,Items};
struct Scroll{Wheel action;float offset;};
struct Press{UINT hold;bool clear,closeSearch,consume,marquee,title,collapse;};
enum class Drag:unsigned{Wait,Move,Cancel,Start,Continue,Lift};
struct Movement{
    std::size_t tabs;HitKind kind;DWORD elapsed;UINT dpi;int dx,dy,sx,sy;
    bool lifted,locked,filtered,dragging;
};
struct Click{
    HitKind kind;DWORD now,last,timeout;int dx,dy,sx,sy;
    bool native,moved,matched,same,collapsed,other,collapse,modified;
};
enum class ClickAction:unsigned{Pass,Ignore,Focus,Open,Edit,Activate,Expand};
struct ClickResult{ClickAction action;bool remember,select,activate;};
struct Tip{HitKind kind;bool names,pressed,marquee,dropping,editor,menu,captured;};
struct Retry{UINT interval,attempts;bool poll,stop;};
enum class Fold:unsigned{Stay,Finish,Strip,Previous,Live};
struct FoldPlan{Fold target;float from;};
struct MotionInput{
    WidgetRect viewport;OrganizerPoint point;float scroll,maxScroll,progress;
    bool pointer,collapsed,drag,external,marquee,folding,active,suspended;
};
struct MotionPlan{float scroll;UINT interval;bool preview,marquee;};
struct WindowSize{int width,height,minWidth,minHeight,maxWidth,maxHeight;};
struct TabChange{bool changed,save,cancel;};
struct FilterPlan{float scroll;bool clear;};
struct DropHover{std::size_t index;bool stop,expand;};
static_assert(sizeof(MotionInput)==44&&sizeof(MotionPlan)==12&&sizeof(WindowSize)==24);
static_assert(sizeof(TabChange)==3&&sizeof(FilterPlan)==8&&sizeof(DropHover)==16&&organizer::MaxStateBytes==32*1024*1024);
static_assert(sizeof(Insertion)==16&&sizeof(Scroll)==8&&sizeof(Press)==12&&sizeof(Movement)==40);
static_assert(sizeof(Click)==40&&sizeof(ClickResult)==8&&sizeof(Tip)==12&&sizeof(Retry)==12&&sizeof(FoldPlan)==8);
static_assert(WHEEL_DELTA==120&&static_cast<int>(HitKind::Item)==1&&static_cast<int>(HitKind::Title)==2&&
    static_cast<int>(HitKind::Tab)==4&&static_cast<int>(HitKind::Header)==5);
enum class Title:unsigned{Ignore,Invalid,Rename};
enum class ItemOp:unsigned{Start,CloseSearch,Ask,Remove,Failure};
struct Context{std::size_t index;bool item,category,select,paint;};
enum class ItemMenu:unsigned{System,SystemOne,Shell,ShellOne};
enum class MenuSource:unsigned{System,Shell,Category};
enum class MenuResult:unsigned{Ignore,Remove,Open,Retry,Activate};
struct Label{Text prefix;UINT command;bool enabled;};
static_assert(sizeof(Label)==24&&sizeof(Context)==16&&LumeWidgetMenu::OrganizerOpenSystemItem==40);
enum class Recycle:unsigned{Allowed,Confirm,Live,Perform,Release,Commit,Report,EditFailure};
static_assert(sizeof(Frame)==32&&sizeof(Placement)==32&&sizeof(EditorInput)==8&&sizeof(Request)==2);
static_assert(WM_KEYDOWN==0x100&&WM_CHAR==0x102&&WM_IME_ENDCOMPOSITION==0x10e&&EM_REPLACESEL==0xc2&&
    EM_SETSEL==0xb1&&WM_CUT==0x300&&WM_UNDO==0x304&&WM_MOUSEMOVE==0x200&&VK_RETURN==13&&VK_ESCAPE==27);
static_assert(FW_SEMIBOLD==600&&FW_NORMAL==400);
struct Slot{int index;bool eligible,inherit;};
struct Intake{
    void* ctx;
    Text (*key)(void*,Text) noexcept;
    unsigned (*collect)(void*,Text,bool) noexcept;
};
static_assert(static_cast<int>(WidgetMaterialState::TransparentFallback)==3&&static_cast<int>(organizer::LoadState::Failed)==3);
static_assert(OrganizerCollapsedWidth==260&&OrganizerCollapsedHeight==44&&DefaultWidth==420&&DefaultHeight==392);
static_assert(sizeof(Slot)==8&&sizeof(organizer::Bounds)==16&&sizeof(OrganizerCell)==24);
static_assert(static_cast<int>(organizer::Change::Changed)==2&&organizer::MaxGlassSlot==15);
static_assert(ExpandedMinWidth==120&&ExpandedMinHeight==216&&ExpandedMaxWidth==1200&&ExpandedMaxHeight==720);
extern "C" {
Navigation lens_organizer_key(const Keyboard*,View<std::size_t>) noexcept;
Menu lens_organizer_menu(UINT,bool,bool) noexcept;
void lens_organizer_viewport(View<OrganizerCell>,WidgetRect,std::size_t,const void*,Text(*)(const void*,std::size_t) noexcept,void*,Indices) noexcept;
float lens_organizer_tab_scroll(float,float,View<WidgetRect>,std::size_t,WidgetRect) noexcept;
std::size_t lens_organizer_cycle(std::size_t,std::size_t,bool) noexcept;
UINT lens_organizer_drop_delay(bool,Text,Text,bool,Text) noexcept;
TabDrop lens_organizer_tab_drop(bool,bool,bool) noexcept;
bool lens_organizer_exported(bool,Text,Text,bool) noexcept;
void lens_organizer_drag_items(View<Text>,View<Text>,void*,Indices) noexcept;
bool lens_organizer_commit_order(bool,View<std::size_t>,View<Text>,View<Text>) noexcept;
bool lens_organizer_editor(std::uint32_t*,View<std::uint32_t>,UINT,UINT,UINT,bool) noexcept;
bool lens_organizer_export(std::uint32_t*,View<std::uint32_t>,std::size_t) noexcept;
Status lens_organizer_apply(void*,int(*)(void*,Effect) noexcept) noexcept;
void lens_organizer_slots(Slot*,std::size_t) noexcept;
organizer::Bounds lens_organizer_stored(organizer::Bounds,organizer::Bounds,bool) noexcept;
organizer::Bounds lens_organizer_next_window(organizer::Bounds,bool,RECT,UINT,bool,RECT,View<RECT>) noexcept;
WidgetRect lens_organizer_reveal(float,float,RECT,int,int,UINT,float) noexcept;
float lens_organizer_fold(float,bool,ULONGLONG) noexcept;
MotionPlan lens_organizer_motion_tick(const MotionInput*,float) noexcept;
float lens_organizer_elapsed(ULONGLONG,ULONGLONG,bool) noexcept;
WindowSize lens_organizer_window_size(int,int,bool,bool) noexcept;
TabChange lens_organizer_tab_change(Text,Text,bool,bool,bool) noexcept;
FilterPlan lens_organizer_filter_focus(std::size_t,std::size_t,View<std::size_t>,bool,bool,float,float) noexcept;
DropHover lens_organizer_drop_hover(bool,ULONGLONG,ULONGLONG,bool,Text,Text,View<Text>) noexcept;
bool lens_organizer_drop_files(void*,UINT,std::size_t,std::size_t(*)(void*,UINT,UINT) noexcept) noexcept;
float lens_organizer_scroll_to(View<OrganizerCell>,WidgetRect,std::size_t,float,float) noexcept;
void lens_organizer_selected(View<Text>,View<Text>,std::size_t,void*,Indices) noexcept;
Insertion lens_organizer_insert_tab(OrganizerPoint,WidgetRect,View<WidgetRect>,bool,bool) noexcept;
Scroll lens_organizer_wheel(WidgetRect,OrganizerPoint,bool,bool,bool,int,OrganizerPoint,OrganizerPoint) noexcept;
Press lens_organizer_press(HitKind,bool,std::size_t,bool,bool,bool,bool) noexcept;
Drag lens_organizer_move_pointer(const Movement*) noexcept;
ClickResult lens_organizer_click(const Click*) noexcept;
bool lens_organizer_can_tip(const Tip*) noexcept;
HitKind lens_organizer_pointer_hit(HitKind,bool,bool,bool) noexcept;
Retry lens_organizer_icon_retry(bool,bool,bool,bool,bool,UINT) noexcept;
FoldPlan lens_organizer_fold_plan(bool,bool,bool,bool,bool,float) noexcept;
float lens_organizer_radius(float,float,bool,bool,float) noexcept;
Setup lens_organizer_editor_setup(bool) noexcept;
Placement lens_organizer_editor_placement(bool,float,WidgetRect,WidgetRect,UINT) noexcept;
Frame lens_organizer_editor_frame(bool,bool,bool,bool,UINT,UINT,UINT,bool) noexcept;
EditorInput lens_organizer_editor_input(UINT,WPARAM,bool,bool) noexcept;
Request lens_organizer_editor_request(bool,bool,bool,bool,bool,bool) noexcept;
Focus lens_organizer_focus(bool,bool,bool,bool,bool,bool,bool) noexcept;
Title lens_organizer_commit_title(Text,Text,void*,void(*)(void*,Text) noexcept) noexcept;
Context lens_organizer_context(View<Text>,View<Text>,std::size_t,std::size_t,bool,bool,HitKind,std::size_t) noexcept;
ItemMenu lens_organizer_item_menu(std::size_t,bool,bool,bool) noexcept;
MenuResult lens_organizer_menu_result(MenuSource,UINT,std::size_t,bool,bool) noexcept;
Label lens_organizer_category(std::size_t,std::size_t) noexcept;
void lens_organizer_open(void*,bool(*)(void*,ItemOp,Text,Text) noexcept,bool,bool,Text) noexcept;
std::size_t lens_organizer_lookup(View<Text>,Text,bool) noexcept;
bool lens_organizer_keep_focus(std::size_t,std::size_t,std::size_t) noexcept;
void lens_organizer_recycle(void*,std::size_t(*)(void*,Recycle,Text,Text) noexcept,bool,bool,View<Text>) noexcept;
void lens_organizer_preview(View<OrganizerCell>,WidgetRect,View<std::size_t>,OrganizerPoint,void*,Indices) noexcept;
WidgetRect lens_organizer_marquee(View<OrganizerCell>,WidgetRect,OrganizerPoint,OrganizerPoint,void*,Indices) noexcept;
Batch lens_organizer_paths(View<Text>,View<Text>,std::size_t,const Intake*) noexcept;
}
void Receive(void* context,View<std::size_t> values) noexcept {
    auto& out=*static_cast<std::vector<std::size_t>*>(context);
    try{out.assign(values.begin(),values.end());}catch(...){out.clear();}
}
struct Paths {
    std::string key;
    std::vector<organizer::Item> items;
    bool failed=false;
    static Text Normalize(void* ctx,Text path)noexcept{
        auto& self=*static_cast<Paths*>(ctx);
        try{
            self.key=PathKey(std::string_view(path.data,path.len));
            return Bytes(self.key);
        }catch(...){self.failed=true;return {};}
    }
    static unsigned Collect(void* ctx,Text path,bool shortcut)noexcept{
        try{
            auto text=Copy(path);
            const auto attributes=GetFileAttributesW(Wide(text).c_str());
            if(attributes==INVALID_FILE_ATTRIBUTES)return static_cast<unsigned>(Batch::Missing);
            const auto kind=(attributes&FILE_ATTRIBUTE_DIRECTORY)?organizer::ItemKind::Folder:
                shortcut?organizer::ItemKind::Shortcut:organizer::ItemKind::File;
            auto id=CreateUuid();
            if(id.empty())return static_cast<unsigned>(Batch::Runtime);
            static_cast<Paths*>(ctx)->items.push_back({std::move(id),std::move(text),{},kind});
            return static_cast<unsigned>(Batch::Ok);
        }catch(...){return static_cast<unsigned>(Batch::Runtime);}
    }
};
struct Reference{Text id,path;bool desktop;};
struct Destination{View<Text> dismissed;organizer::DesktopRole role;};
struct Removal{std::size_t index,dismiss;};
struct BatchRemove{
    View<Destination> tabs;
    View<Reference> items;
    View<Text> selected,ignored;
    std::size_t source;
    bool manual,enabled;
};
static_assert(sizeof(Reference)==40&&sizeof(Destination)==24&&sizeof(BatchRemove)==80);
extern "C" void lens_organizer_remove_batch(const BatchRemove*,void*,void(*)(void*,View<Removal>) noexcept) noexcept;
void RemoveReferences(organizer::State& state,const std::string& id,const std::vector<std::string>& ids){
    auto* source=organizer::Find(state,id);if(!source)return;
    auto& items=source->items;
    std::vector<Reference> rows;rows.reserve(items.size());
    for(const auto& item:items)rows.push_back({Bytes(item.id),Bytes(item.path),item.desktop});
    std::vector<Destination> tabs;
    std::vector<std::vector<Text>> dismissed;
    dismissed.reserve(state.collections.size());
    for(const auto& c:state.collections){
        dismissed.push_back(Strings(c.dismissed));
        tabs.push_back({Span(dismissed.back()),c.desktopRole});
    }
    const auto selected=Strings(ids),ignored=Strings(state.newEntries.ignored);
    const BatchRemove batch{Span(tabs),Span(rows),Span(selected),Span(ignored),
        static_cast<std::size_t>(source-state.collections.data()),state.manualOnly,state.newEntries.enabled};
    std::vector<Removal> result;
    result.reserve(ids.size());
    lens_organizer_remove_batch(&batch,&result,[](void* out,View<Removal> changes) noexcept{
        static_cast<std::vector<Removal>*>(out)->assign(changes.begin(),changes.end());
    });
    if(result.empty())return;
    // Apply only after all borrowed paths have returned to native ownership.
    std::vector<bool> removed(items.size());
    for(const auto& change:result){
        removed[change.index]=true;
        if(change.dismiss==SIZE_MAX)continue;
        auto& paths=change.dismiss==tabs.size()?state.newEntries.ignored:state.collections[change.dismiss].dismissed;
        paths.push_back(items[change.index].path);
    }
    std::size_t keep=0;
    for(std::size_t i=0;i<items.size();++i){
        if(removed[i])continue;
        if(keep!=i)items[keep]=std::move(items[i]);
        ++keep;
    }
    items.resize(keep);
}
} // namespace shelf
// The organizer holds desktop icons: it stays above every other widget (and
// below the Dock), so a clicked clock or player never covers its icons.
WidgetWindowPorts Shelf(WidgetWindowPorts ports,std::function<float(float,float)> radius,
    std::function<std::optional<WidgetRect>(float,float)> reveal,std::function<void(bool)> visibility){
    ports.contentVisibilityChanged=std::move(visibility);
    ports.shelf=true;ports.glassScope=lume::platform::windows::glass_scope::Organizer;ports.cornerRadius=std::move(radius);ports.revealBounds=std::move(reveal);return ports;
}
}
std::vector<std::wstring> detail::OrganizerIconPathsForViewport(const organizer::Collection& collection,
    const OrganizerLayout& layout){
    static_assert(MaxIconPaths==256&&MaxOrganizerViewportIconPaths==52*32);
    std::vector<std::size_t> indices;
    shelf::lens_organizer_viewport(shelf::Span(layout.cells),layout.viewport,collection.items.size(),&collection,
        [](const void* source,std::size_t i)noexcept{
            return shelf::Bytes(static_cast<const organizer::Collection*>(source)->items[i].path);
        },&indices,shelf::Receive);
    std::vector<std::wstring> paths;paths.reserve(indices.size());
    for(const auto i:indices)paths.push_back(Wide(collection.items[i].path));
    return paths;
}
struct OrganizerSession::Impl {
    struct Entry {
        Entry(Impl& owner,std::string id):owner(owner),id(std::move(id)),window(owner.instance,L"Lens · 图标收纳",Limits,Shelf(WidgetWindowPorts{
            [this](WidgetCanvas& canvas,float w,float h){
                if(const auto* c=Collection()){
                    const auto now=GetTickCount64();
                    const float dt=shelf::lens_organizer_elapsed(now,lastMotionTick,false);
                    lastMotionTick=now;
                    const auto layout=LayoutOrganizer(w,h,*c,view);
                    const auto& frame=motion.Update(*c,layout,pointer,
                        interaction.Dragged(),dragPrimary,dragOffset,dt,reducedMotion,externalDrop,externalCount,marquee);
                    missingIcons=false;
                    DrawOrganizer(canvas,w,h,*c,hover,[this](const auto& item){
                        auto image=icons.Find(Wide(item.path));
                        if(!image)missingIcons=true;
                        return image;
                    },view,&frame);
                    ScheduleMotion(layout);
                }
            },
            [this](WidgetAction action,const auto& bounds){this->owner.Native(*this,action,bounds);},
            [this]{iconUpdatePosted=false;window.Paint();PlanIconRetry(window.ContentVisible());},
            [this]{if(!this->owner.stopped&&!this->owner.applying)this->owner.Publish(false);},
            [this](HWND hwnd,UINT message,WPARAM w,LPARAM l){return Event(hwnd,message,w,l);},
            [this](float w,float h){
                const auto* c=Collection();if(!c)return std::vector<LumeMaterialPanel>{};
                auto panels=OrganizerSearchPanels(LayoutOrganizer(w,h,*c,view),view);
                if(const auto pane=RevealBounds(w,h)){
                    // Material subpanels are independent lenses, so withhold one
                    // until its full bounds are inside the opening glass body.
                    panels.erase(std::remove_if(panels.begin(),panels.end(),[&](const auto& p){
                        return p.x+p.width>pane->width||p.y+p.height>pane->height;
                    }),panels.end());
                }
                return panels;
            },
            [this](float x,float y){
                const auto* c=Collection();if(!c)return false;
                if(Collapsed())return true;
                const auto b=window.Bounds();const auto p=ContentPoint(x,y);
                return HitOrganizer(static_cast<float>(b.width),static_cast<float>(b.height),*c,p.x,p.y,view).kind!=OrganizerHit::Kind::None;
            },false,true,false,{}
        },[this](float width,float height){
            return shelf::lens_organizer_radius(width,height,Collapsed(),view.folding,view.unfold);
        },[this](float w,float h){return RevealBounds(w,h);},[this](bool visible){
                if(!visible)PauseMotion();
                PlanIconRetry(visible);
            })){}
        ~Entry(){Stop();}
        // id names the host collection that owns this window; Collection() is
        // the visible tab whose items are shown and edited.
        organizer::Collection* Collection(){
            const auto* c=organizer::ActiveTab(owner.state,id);return c?organizer::Find(owner.state,c->id):nullptr;
        }
        const organizer::Collection* Collection()const{return organizer::ActiveTab(owner.state,id);}
        std::string ContentId()const{const auto* c=Collection();return c?c->id:id;}
        // Header region in screen pixels, used as the merge drop zone.
        bool HeaderContains(POINT screen)const{
            const auto hwnd=window.Handle();RECT r{};
            if(!hwnd||!IsWindowVisible(hwnd)||!GetWindowRect(hwnd,&r)||!PtInRect(&r,screen))return false;
            if(Collapsed())return true;
            const auto dpi=GetDpiForWindow(hwnd);
            return screen.y<r.top+MulDiv(OrganizerHeaderHeight,static_cast<int>(dpi?dpi:96),96);
        }
        bool WindowContains(POINT screen)const{
            const auto hwnd=window.Handle();RECT r{};
            return hwnd&&IsWindowVisible(hwnd)&&GetWindowRect(hwnd,&r)&&PtInRect(&r,screen);
        }
        void SyncTabs(){
            const auto tabs=organizer::Tabs(owner.state,id);
            const auto* active=Collection();
            view.tabs.clear();view.activeTab=0;
            if(tabs.size()>1)for(std::size_t i=0;i<tabs.size();++i){
                view.tabs.push_back(Wide(tabs[i]->title));
                if(tabs[i]==active)view.activeTab=i;
            }
            if(view.liftedTab&&*view.liftedTab>=view.tabs.size())view.liftedTab.reset();
            if(view.dropTab&&*view.dropTab>=view.tabs.size())view.dropTab.reset();
            const auto layout=Layout();
            view.tabScroll=shelf::lens_organizer_tab_scroll(view.tabScroll,layout.maxTabScroll,
                shelf::Span(layout.tabs),view.activeTab,layout.tabStrip);
        }
        const organizer::Collection* Host()const{return organizer::Find(owner.state,id);}
        bool Locked()const{const auto* h=Host();return h&&h->locked;}
        void Activate(std::size_t index){
            const auto tab=TabId(index);if(tab.empty())return;
            if(tab==ContentId()){window.Paint();return;}
            FinishTitle(true);
            const bool ok=owner.Apply([&](auto& state){organizer::ActivateTab(state,id,tab);});
            owner.Publish(!ok);
        }
        void CycleTab(bool back){
            const auto index=shelf::lens_organizer_cycle(view.tabs.size(),view.activeTab,back);
            if(index!=SIZE_MAX)Activate(index);
        }
        // Reposition independent windows freely. Holding Shift over a header
        // explicitly opts into combining those windows as a set of tabs.
        void MoveWindow(HWND hwnd,LPARAM l){
            KillTimer(hwnd,TabPressTimer);view.liftedTab.reset();HideTabGhost();
            pressed.reset();ReleaseCapture();POINT point{GET_X_LPARAM(l),GET_Y_LPARAM(l)};ClientToScreen(hwnd,&point);
            windowMoving=true;
            SendMessageW(hwnd,WM_NCLBUTTONDOWN,HTCAPTION,MAKELPARAM(point.x,point.y));
            windowMoving=false;
            POINT cursor{};GetCursorPos(&cursor);
            owner.EndMergeHighlight();
            if(GetKeyState(VK_SHIFT)&0x8000)
                if(const auto* target=owner.MergeTargetAt(*this,cursor))owner.RequestMerge(id,target->id,false);
        }
        std::string TabId(std::size_t index)const{
            const auto tabs=organizer::Tabs(owner.state,id);
            return index<tabs.size()?tabs[index]->id:std::string{};
        }
        bool Collapsed()const{const auto* c=Collection();return c&&c->mode==organizer::Mode::Collapsed&&!view.temporaryExpanded;}
        std::optional<WidgetRect> RevealBounds(float w,float h)const{
            if(view.unfold>=1.f)return {};
            const HWND hwnd=window.Handle();POINT origin{};
            if(!hwnd||!ClientToScreen(hwnd,&origin))return {};
            return shelf::lens_organizer_reveal(w,h,foldedRect,origin.x,origin.y,GetDpiForWindow(hwnd),view.unfold);
        }
        OrganizerPoint ContentPoint(float x,float y)const{
            if(view.unfold<1.f){
                const auto b=window.Bounds();
                if(const auto pane=RevealBounds(static_cast<float>(b.width),static_cast<float>(b.height)))
                    return {x-pane->x,y-pane->y};
            }
            return {x,y};
        }
        OrganizerLayout Layout()const{
            const auto* c=Collection();const auto b=window.Bounds();
            return c?LayoutOrganizer(static_cast<float>(b.width),static_cast<float>(b.height),*c,view):OrganizerLayout{};
        }
        std::vector<std::string> ItemIds(bool visibleOnly=false)const{
            const auto* c=Collection();if(!c||(visibleOnly&&Collapsed()))return {};
            std::vector<std::string> ids;
            if(visibleOnly&&view.filtered){
                ids.reserve(view.visible.size());
                for(const auto index:view.visible)if(index<c->items.size())ids.push_back(c->items[index].id);
            }else{
                ids.reserve(c->items.size());
                for(const auto& item:c->items)ids.push_back(item.id);
            }
            return ids;
        }
        std::vector<shelf::Text> ItemKeys()const{
            std::vector<shelf::Text> ids;
            if(const auto* c=Collection()){
                ids.reserve(c->items.size());
                for(const auto& item:c->items)ids.push_back(shelf::Bytes(item.id));
            }
            return ids;
        }
        std::optional<std::size_t> FindItem(const std::string& itemId,bool restore=false)const{
            const auto index=shelf::lens_organizer_lookup(shelf::Span(ItemKeys()),shelf::Bytes(itemId),restore);
            return index==SIZE_MAX?std::nullopt:std::optional<std::size_t>{index};
        }
        void SelectionIndices(std::vector<std::size_t>& indices,std::size_t fallback=SIZE_MAX)const{
            const auto selected=shelf::Strings(interaction.Selected());
            shelf::lens_organizer_selected(shelf::Span(ItemKeys()),shelf::Span(selected),fallback,&indices,shelf::Receive);
        }
        void SyncSelection(){
            view.selection.clear();
            if(!interaction.Selected().empty())SelectionIndices(view.selection);
        }
        void ClearSelection(){
            interaction.Clear();view.selected.reset();view.selection.clear();hover.reset();titleFocused=false;
        }
        void SelectFocus(std::size_t index,bool control=false,bool shift=false,bool preserve=false){
            const auto* c=Collection();if(!c||index>=c->items.size())return;
            interaction.Select(ItemIds(true),c->items[index].id,control,shift,preserve);
            view.selected=index;
            if(control&&!interaction.IsSelected(c->items[index].id)){
                view.selected.reset();
                if(!interaction.Selected().empty())view.selected=FindItem(interaction.Selected().back(),true);
            }
            SyncSelection();
        }
        OrganizerPoint ClientPoint(HWND hwnd,LPARAM l)const{
            const auto dpi=GetDpiForWindow(hwnd);const float scale=96.f/(dpi?dpi:96);
            return ContentPoint(static_cast<float>(GET_X_LPARAM(l))*scale,static_cast<float>(GET_Y_LPARAM(l))*scale);
        }
        bool InViewport(OrganizerPoint p)const{
            const auto r=Layout().viewport;
            return p.x>=r.x&&p.x<r.x+r.width&&p.y>=r.y&&p.y<r.y+r.height;
        }
        shelf::MotionPlan MotionTick(const OrganizerLayout& layout,float elapsed)const{
            const shelf::MotionInput input{layout.viewport,pointer.value_or(OrganizerPoint{}),view.scroll,layout.maxScroll,view.unfold,
                pointer.has_value(),pointer&&Collapsed(),interaction.Dragging(),externalDrop,marquee.has_value(),view.folding,motion.Active(),!window.ContentVisible()};
            return shelf::lens_organizer_motion_tick(&input,elapsed);
        }
        void PauseMotion(){
            if(motionTimer&&window.Handle())KillTimer(window.Handle(),MotionTimer);
            motionTimer=false;
            lastMotionTick=lastScrollTick=0;
        }
        void ScheduleMotion(const OrganizerLayout& layout){
            const auto hwnd=window.Handle();if(!hwnd)return;
            const auto plan=MotionTick(layout,shelf::lens_organizer_elapsed(0,0,true));
            if(plan.interval&&!motionTimer)motionTimer=SetTimer(hwnd,MotionTimer,plan.interval,nullptr)!=0;
            else if(!plan.interval&&motionTimer)PauseMotion();
        }
        void RefreshMotionSettings(){
            BOOL enabled=TRUE;
            if(SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION,0,&enabled,0))reducedMotion=!enabled;
        }
        void ConfigureFold(bool folded,const widget::Preferences& strip){
            const auto hwnd=window.Handle();
            using shelf::Fold;
            const auto plan=shelf::lens_organizer_fold_plan(reducedMotion,hwnd&&IsWindowVisible(hwnd),
                folded,wasFolded,view.folding,view.unfold);
            if(plan.target!=Fold::Stay){
                // Reverse a transition from the last presented frame.
                std::optional<RECT> rect;
                if(plan.target==Fold::Strip)rect=window.PlacementFor(strip);
                else if(plan.target==Fold::Previous)rect=foldedRect;
                else if(plan.target==Fold::Live){RECT live{};if(GetWindowRect(hwnd,&live))rect=live;}
                if(rect&&!motionTimer)motionTimer=SetTimer(hwnd,MotionTimer,16,nullptr)!=0;
                if(rect&&motionTimer){
                    foldFrom=plan.from;foldedRect=*rect;view.unfold=foldFrom;view.folding=folded;unfoldStart=GetTickCount64();
                }else{view.folding=false;view.unfold=1.f;}
            }
            wasFolded=folded;
        }
        void PreviewDrag(OrganizerPoint point){
            if(!interaction.Dragging()||view.filtered)return;
            // Hit the original slots even while the preview is moving.
            auto order=std::move(view.order);
            view.order.clear();
            const auto layout=Layout();
            shelf::lens_organizer_preview(shelf::Span(layout.cells),layout.viewport,shelf::Span(view.selection),
                point,&order,shelf::Receive);
            view.order=std::move(order);
        }
        void CancelDrag(){
            HideRemoveGhost();
            interaction.EndDrag();view.order.clear();dragPrimary.clear();dragOriginal.clear();marquee.reset();marqueeBase.clear();
            pressed.reset();dragging=false;lastClick=0;
            if(GetCapture()==window.Handle())ReleaseCapture();
            window.Paint();
        }
        void CommitDrag(bool inside){
            HideRemoveGhost();
            const auto* c=Collection();
            std::vector<std::string> preview;
            if(c){
                std::vector<shelf::Text> ids;ids.reserve(c->items.size());
                for(const auto& item:c->items)ids.push_back(shelf::Bytes(item.id));
                const auto original=shelf::Strings(dragOriginal);
                if(shelf::lens_organizer_commit_order(inside,shelf::Span(view.order),shelf::Span(ids),shelf::Span(original))){
                    preview.reserve(view.order.size());
                    for(const auto index:view.order)preview.push_back(c->items[index].id);
                }
            }
            const auto focus=c&&view.selected&&*view.selected<c->items.size()?c->items[*view.selected].id:std::string{};
            interaction.EndDrag();view.order.clear();dragPrimary.clear();dragOriginal.clear();pressed.reset();dragging=false;
            if(GetCapture()==window.Handle())ReleaseCapture();
            bool ok=true;
            const auto content=ContentId();
            if(!preview.empty())
                ok=owner.Apply([&](auto& state){organizer::Reorder(*organizer::Find(state,content),preview);});
            if(const auto index=FindItem(focus,true))view.selected=index;
            SyncSelection();window.Paint();owner.Publish(!ok);
        }
        void DropFeedback(const OrganizerDropFeedback& feedback){
            if(stopping||owner.stopped)return;
            externalDrop=feedback.phase!=OrganizerDropFeedback::Phase::Leave&&feedback.supported;
            externalCount=externalDrop?feedback.count:0;
            view.dropTarget=externalDrop;
            const auto dpi=GetDpiForWindow(window.Handle());const float scale=96.f/(dpi?dpi:96);
            if(externalDrop){
                pointer=ContentPoint(feedback.point.x*scale,feedback.point.y*scale);
                const auto b=window.Bounds();const auto* c=Collection();
                const auto hit=c?HitOrganizer(static_cast<float>(b.width),static_cast<float>(b.height),*c,pointer->x,pointer->y,view):OrganizerHit{};
                view.dropTab=hit.kind==OrganizerHit::Kind::Tab?std::optional<std::size_t>(hit.index):std::nullopt;
                const auto target=view.dropTab?TabId(*view.dropTab):ContentId();
                const auto delay=shelf::lens_organizer_drop_delay(Collapsed(),shelf::Bytes(target),shelf::Bytes(ContentId()),
                    dropHoverPending,shelf::Bytes(dropHoverTarget));
                if(!delay){KillTimer(window.Handle(),DropHoverTimer);dropHoverPending=false;dropHoverTarget.clear();}
                else if(delay!=UINT_MAX){
                    dropHoverTarget=target;dropHoverPending=true;
                    dropHoverDue=GetTickCount64()+delay;
                    SetTimer(window.Handle(),DropHoverTimer,delay,nullptr);
                }
            }else{
                KillTimer(window.Handle(),DropHoverTimer);dropHoverPending=false;dropHoverTarget.clear();
                pointer.reset();view.dropTab.reset();
                if(dropExpanded){dropExpanded=false;CollapseTemporary();}
            }
            window.Paint();
        }
        void MarqueeSelection(OrganizerPoint point){
            if(!marquee)return;
            auto start=ClientPoint(window.Handle(),MAKELPARAM(pressPoint.x,pressPoint.y));
            start.y+=marqueeStartScroll-view.scroll;
            const auto layout=Layout();
            std::vector<std::size_t> indices;
            marquee=shelf::lens_organizer_marquee(shelf::Span(layout.cells),layout.viewport,start,point,&indices,shelf::Receive);
            std::vector<std::string> selected=marqueeBase;
            if(const auto* c=Collection())for(const auto index:indices)
                if(index<c->items.size())selected.push_back(c->items[index].id);
            interaction.SelectAll(selected);SyncSelection();
            if(!view.selection.empty())view.selected=view.selection.back();else view.selected.reset();
        }
        void RevealSelection(){
            if(!view.selected||Collapsed())return;
            const auto previousScroll=view.scroll;
            const auto layout=Layout();
            view.scroll=shelf::lens_organizer_scroll_to(shelf::Span(layout.cells),layout.viewport,
                *view.selected,view.scroll,layout.maxScroll);
            if(view.scroll!=previousScroll)RefreshIcons();
        }
        void Filter(){
            const auto* c=Collection();if(!c)return;
            view.filtered=organizer::HasSearchTerms(view.query,OrganizerSearchKey);
            if(view.filtered)view.visible=organizer::Search(*c,view.query,OrganizerSearchKey);
            else view.visible.clear();
            const bool compact=Collapsed();
            const auto filter=shelf::lens_organizer_filter_focus(view.selected.value_or(SIZE_MAX),c->items.size(),
                shelf::Span(view.visible),view.filtered,compact,view.scroll,compact?0.f:Layout().maxScroll);
            if(filter.clear)view.selected.reset();
            interaction.Reconcile(ItemIds(true));SyncSelection();
            view.scroll=filter.scroll;
        }
        bool Configure(){
            auto* c=Collection();if(!c)return false;
            HideNameTip();
            const auto change=shelf::lens_organizer_tab_change(shelf::Bytes(shownId),shelf::Bytes(c->id),
                interaction.Dragging(),marquee.has_value(),interaction.Dragging()&&ItemIds()!=dragOriginal);
            if(change.cancel)CancelDrag();
            if(change.changed){
                if(change.save){FinishTitle(false);CloseSearch();}
                interaction.Clear();view.selected.reset();view.selection.clear();view.order.clear();
                if(change.save)tabScrollPositions[shownId]=view.scroll;
                view.scroll=tabScrollPositions[c->id];hover.reset();shownId=c->id;
            }
            const auto* host=organizer::Find(owner.state,id);if(!host)return false;
            widget::Preferences p=widget::Defaults(Limits);p.enabled=true;p.locked=host->locked;p.frosted=host->frosted;p.transparent=host->transparent;p.acrylic=host->acrylic;
            if(host->bounds){p.placed=true;p.x=host->bounds->x;p.y=host->bounds->y;p.width=host->bounds->width;p.height=host->bounds->height;}
            if(!p.placed&&window.Handle()){
                const auto at=window.PreferredBounds();p.placed=at.placed;p.x=at.x;p.y=at.y;
            }
            const auto compact=shelf::lens_organizer_window_size(p.width,p.height,true,false);
            auto strip=p;strip.width=compact.width;strip.height=compact.height;
            RefreshMotionSettings();
            const bool folded=Collapsed();
            ConfigureFold(folded,strip);
            const auto size=shelf::lens_organizer_window_size(p.width,p.height,folded,view.folding);
            p.width=size.width;p.height=size.height;
            if(!window.Configure(p)||!window.Start())return false;
            SyncTabs();Filter();
            if(dropWindow!=window.Handle()){
                // Retry registration on the next Configure if OLE refused it.
                if(dropTarget.Attach(window.Handle(),[this](const auto& feedback){DropFeedback(feedback);},
                    [this](const auto& paths,POINT point){
                        const auto dpi=GetDpiForWindow(window.Handle());const float scale=96.f/(dpi?dpi:96);
                        const auto b=window.Bounds();const auto* c=Collection();
                        const auto client=ContentPoint(point.x*scale,point.y*scale);
                        const auto hit=c?HitOrganizer(static_cast<float>(b.width),static_cast<float>(b.height),*c,client.x,client.y,view):OrganizerHit{};
                        const auto target=hit.kind==OrganizerHit::Kind::Tab?TabId(hit.index):ContentId();
                        const bool ok=owner.AddPaths(target,paths);
                        if(ok&&owner.exporting)owner.exportDropCollection=target;
                        owner.Publish(!ok);return ok;
                    },true))
                    dropWindow=window.Handle();
            }
            PositionEditor();
            if(!RefreshIcons())return false;
            // Start() painted before the tab strip and visible indices were
            // initialized. Commit that completed state before reporting ready.
            return window.Paint();
        }
        void PlanIconRetry(bool visible,bool tick=false){
            const auto hwnd=window.Handle();if(!hwnd)return;
            const auto plan=shelf::lens_organizer_icon_retry(visible,missingIcons,stopping||owner.stopped,
                iconRetryArmed,tick,iconRetryChecks);
            if(plan.poll)icons.RetryMissing();
            iconRetryChecks=plan.attempts;
            if(plan.stop){
                if(iconRetryArmed)KillTimer(hwnd,IconRetryTimer);
                iconRetryArmed=false;
            }
            if(plan.interval)iconRetryArmed=SetTimer(hwnd,IconRetryTimer,plan.interval,nullptr)!=0;
        }
        bool RefreshIcons(unsigned dpi=0){
            const auto* c=Collection();if(!c||!window.Handle()||stopping)return false;
            const auto paths=detail::OrganizerIconPathsForViewport(*c,Layout());
            const auto receiver=window.Handle();
            return icons.SetPaths(paths,[this,receiver]{
                if(!iconUpdatePosted.exchange(true)&&
                    !PostMessageW(receiver,NativeWidgetWindow::UpdateMessage,0,0))iconUpdatePosted=false;
            },OrganizerIconPixelsForDpi(MulDiv(static_cast<int>(dpi?dpi:GetDpiForWindow(receiver)),c->iconScale,100)));
        }
        void Stop(){
            stopping=true;dropTarget.Detach();dropWindow=nullptr;HideTabGhost();HideRemoveGhost();
            if(nameTip&&IsWindow(nameTip))DestroyWindow(nameTip);
            nameTip=nullptr;nameTipHit={};nameTipText.clear();
            if(window.Handle()){KillTimer(window.Handle(),MotionTimer);KillTimer(window.Handle(),TabPressTimer);KillTimer(window.Handle(),DropHoverTimer);}
            PlanIconRetry(false);missingIcons=false;
            shownId.clear();wasFolded=false;
            motionTimer=false;motion.Reset();interaction.Clear();interaction.EndDrag();pointer.reset();marquee.reset();
            externalDrop=false;externalCount=0;lastMotionTick=lastScrollTick=0;dragPrimary.clear();
            dropHoverPending=false;dropHoverTarget.clear();dropExpanded=false;view.dropTarget=false;view.dropTab.reset();
            DestroyEditor();icons.Stop();window.Stop();iconUpdatePosted=false;
            view={};hover.reset();pressed.reset();lastClick=0;stopping=false;
        }
        void DestroyEditor(){
            const auto old=editor;editor=nullptr;
            if(old&&IsWindow(old)){KillTimer(old,EditorCaretTimer);DestroyWindow(old);}
            if(font){DeleteObject(font);font=nullptr;}
            view.titleEditing=false;view.searchEditing=false;composing=false;
            editorDpi=0;editorCaretInterval=0;editorPaintPending=false;editorPainting=false;editorCaretVisible=true;
        }
        void RequestEditorPaint(bool resetCaret=false,bool tick=false){
            const auto request=shelf::lens_organizer_editor_request(editor!=nullptr,editorPainting,
                editorPaintPending,editorCaretVisible,resetCaret,tick);
            editorCaretVisible=request.visible;
            if(request.post)editorPaintPending=PostMessageW(editor,PresentEditorMessage,0,0)!=FALSE;
        }
        bool PresentEditor(){
            if(!editor||editorPainting)return false;
            RECT rect{};GetClientRect(editor,&rect);const int width=rect.right,height=rect.bottom;
            if(width<=0||height<=0)return false;
            EditorDib black(width,height),white(width,height);if(!black.pixels||!white.pixels)return false;
            const auto frame=shelf::lens_organizer_editor_frame(editorKind==TitleEditor,GetFocus()==editor,
                composing,GetWindowTextLengthW(editor)==0,editorDpi,GetCaretBlinkTime(),editorCaretInterval,editorCaretVisible);
            const auto hint=Wide(shelf::Copy(frame.hint));
            editorCaretVisible=frame.visible;
            if(frame.interval!=editorCaretInterval){
                KillTimer(editor,EditorCaretTimer);editorCaretInterval=frame.interval;
                if(frame.interval)SetTimer(editor,EditorCaretTimer,frame.interval,nullptr);
            }
            editorPainting=true;
            // As with the native todo inputs, retain the real EDIT HWND and
            // derive foreground alpha from its black/white WM_PRINTCLIENT passes.
            for(int pass=0;pass<2;++pass){
                auto& dib=pass?white:black;editorBackground=frame.background[pass];
                FillRect(dib.dc,&rect,static_cast<HBRUSH>(GetStockObject(pass?WHITE_BRUSH:BLACK_BRUSH)));
                CallWindowProcW(editorProcedure,editor,WM_PRINTCLIENT,reinterpret_cast<WPARAM>(dib.dc),PRF_CLIENT|PRF_ERASEBKGND);
                if(!hint.empty()){
                    RECT text{};SendMessageW(editor,EM_GETRECT,0,reinterpret_cast<LPARAM>(&text));
                    text.top=rect.top;text.bottom=rect.bottom;
                    const BYTE channel=frame.ink[pass];
                    direct_write::Style style;style.size=frame.size;
                    direct_write::Draw(dib.dc,hint,text,RGB(channel,channel,channel),style);
                }
                GUITHREADINFO caret{};caret.cbSize=sizeof(caret);
                if(frame.caret&&GetGUIThreadInfo(GetCurrentThreadId(),&caret)&&caret.hwndCaret==editor)
                    FillRect(dib.dc,&caret.rcCaret,static_cast<HBRUSH>(GetStockObject(WHITE_BRUSH)));
            }
            editorPainting=false;GdiFlush();
            const auto count=static_cast<std::size_t>(width)*height;
            if(!shelf::lens_organizer_editor(black.pixels,{white.pixels,count},
                static_cast<UINT>(width),static_cast<UINT>(height),editorDpi,editorKind==TitleEditor))return false;
            POINT origin{};SIZE size{width,height};BLENDFUNCTION blend{AC_SRC_OVER,0,255,AC_SRC_ALPHA};
            return UpdateLayeredWindow(editor,nullptr,nullptr,&size,black.dc,&origin,0,&blend,ULW_ALPHA)!=FALSE;
        }
        void PositionEditor(){
            if(!editor||!window.Handle())return;
            const auto layout=Layout();
            const auto pos=shelf::lens_organizer_editor_placement(editorKind==TitleEditor,layout.header.width,
                layout.searchInput,layout.title,GetDpiForWindow(window.Handle()));
            POINT origin{pos.x,pos.y};
            ClientToScreen(window.Handle(),&origin);
            SetWindowPos(editor,nullptr,origin.x,origin.y,pos.width,pos.height,SWP_NOACTIVATE|SWP_NOZORDER);
            if(editorDpi!=pos.dpi){
                editorDpi=pos.dpi;
                const auto replacement=CreateFontW(pos.font,0,0,0,pos.weight,FALSE,FALSE,FALSE,DEFAULT_CHARSET,
                    // Subpixel ClearType assumes an opaque known background;
                    // grayscale coverage stays neutral over the live glass.
                    OUT_DEFAULT_PRECIS,CLIP_DEFAULT_PRECIS,ANTIALIASED_QUALITY,DEFAULT_PITCH,ui_font::Family(L"整理"));
                if(replacement){
                    SendMessageW(editor,WM_SETFONT,reinterpret_cast<WPARAM>(replacement),FALSE);
                    if(font)DeleteObject(font);
                    font=replacement;
                }
                const int padding=pos.padding;
                SendMessageW(editor,EM_SETMARGINS,EC_LEFTMARGIN|EC_RIGHTMARGIN,MAKELPARAM(padding,padding));
            }
            RequestEditorPaint();
        }
        bool BeginEditor(UINT kind){
            if(!window.Handle())return false;
            view.unfold=1.f; // The separate edit HWND uses the settled layout.
            if(editor&&editorKind==kind){SetFocus(editor);return true;}
            FinishTitle(true);DestroyEditor();editorKind=kind;
            auto* c=Collection();if(!c)return false;
            const auto setup=shelf::lens_organizer_editor_setup(kind==TitleEditor);
            const auto text=kind==TitleEditor?Wide(c->title):Wide(view.query);
            editorBackground=setup.background;
            // An owned popup EDIT is composited separately from UpdateLayeredWindow.
            // It supplies standard selection, clipboard, accessibility and IME.
            editor=CreateWindowExW(WS_EX_TOOLWINDOW|WS_EX_LAYERED,L"EDIT",text.c_str(),
                WS_POPUP|ES_AUTOHSCROLL|(setup.centered?ES_CENTER:0),0,0,1,1,window.Handle(),nullptr,owner.instance,nullptr);
            if(!editor){owner.error="editor";return false;}
            window_layer::Register(editor,window_layer::Kind::Editor,window.Handle());
            if(!direct_write_edit::Attach(editor)){DestroyWindow(editor);editor=nullptr;owner.error="editor";return false;}
            SetPropW(editor,L"LumeOrganizerEditor",reinterpret_cast<HANDLE>(this));
            editorProcedure=reinterpret_cast<WNDPROC>(SetWindowLongPtrW(editor,GWLP_WNDPROC,reinterpret_cast<LONG_PTR>(EditProcedure)));
            SendMessageW(editor,EM_SETLIMITTEXT,setup.limit,0);
            view.titleEditing=kind==TitleEditor;view.searchEditing=kind==SearchEditor;PositionEditor();
            if(!PresentEditor()){DestroyEditor();owner.error="editor";return false;}
            ShowWindow(editor,SW_SHOW);desktop_level::KeepAbove(editor,window.Handle());SetFocus(editor);
            if(setup.select)SendMessageW(editor,EM_SETSEL,0,-1);
            window.Paint();return true;
        }
        static LRESULT CALLBACK EditProcedure(HWND hwnd,UINT message,WPARAM w,LPARAM l){
            auto* e=reinterpret_cast<Entry*>(GetPropW(hwnd,L"LumeOrganizerEditor"));
            if(!e)return DefWindowProcW(hwnd,message,w,l);
            const auto original=e->editorProcedure;
            if(message==PresentEditorMessage){e->editorPaintPending=false;e->PresentEditor();return 0;}
            if(message==WM_TIMER&&w==EditorCaretTimer){e->RequestEditorPaint(false,true);return 0;}
            if(message==WM_PAINT){PAINTSTRUCT paint{};BeginPaint(hwnd,&paint);EndPaint(hwnd,&paint);e->RequestEditorPaint();return 0;}
            if(message==WM_ERASEBKGND)return 1;
            using shelf::EditorKey;
            const auto input=shelf::lens_organizer_editor_input(message,w,e->editorKind==TitleEditor,e->composing);
            e->composing=input.ime;
            switch(input.key){
            case EditorKey::Save:case EditorKey::Cancel:case EditorKey::Close:case EditorKey::First:
                if(input.key==EditorKey::Save||input.key==EditorKey::Cancel)e->FinishTitle(input.key==EditorKey::Save);
                else{
                    e->CloseSearch();
                    const auto* c=e->Collection();
                    if(input.key==EditorKey::First&&c&&!c->items.empty())e->view.selected=0;
                }
                if(e->window.Handle()){SetFocus(e->window.Handle());e->window.Paint();}
                return 0;
            case EditorKey::Blur:
                if(input.commit)e->FinishTitle(true);
                if(e->window.Handle())PostMessageW(e->window.Handle(),WM_COMMAND,CheckFocus,0);
                if(!IsWindow(hwnd))return 0;
                break;
            case EditorKey::Pass:break;
            }
            const auto result=CallWindowProcW(original,hwnd,message,w,l);
            if(message==WM_NCDESTROY){KillTimer(hwnd,EditorCaretTimer);RemovePropW(hwnd,L"LumeOrganizerEditor");return result;}
            if(e->editor==hwnd&&input.filter){
                e->view.query=OrganizerUtf8(WindowText(hwnd));e->view.scroll=0;e->pressed.reset();e->Filter();e->RefreshIcons();e->window.Paint();
            }
            if(e->editor==hwnd&&input.paint)e->RequestEditorPaint(true);
            return result;
        }
        void FinishTitle(bool commit){
            if(!editor||editorKind!=TitleEditor)return;
            const auto text=OrganizerUtf8(WindowText(editor));
            DestroyEditor();
            if(commit){
                const auto* c=Collection();
                const auto content=ContentId();
                std::string title;
                if(c)switch(shelf::lens_organizer_commit_title(shelf::Bytes(c->title),shelf::Bytes(text),&title,
                    [](void* dst,shelf::Text value) noexcept {
                        try{*static_cast<std::string*>(dst)=shelf::Copy(value);}catch(...){}
                    })){
                case shelf::Title::Rename:
                    if(!title.empty())owner.Publish(!owner.Apply([&](auto& state){
                        organizer::Rename(*organizer::Find(state,content),title);
                    }));
                    break;
                case shelf::Title::Invalid:owner.error="invalid";owner.Publish(true);break;
                case shelf::Title::Ignore:break;
                }
            }
            window.Paint();
        }
        void CloseSearch(){
            if(!view.searchOpen&&!(editor&&editorKind==SearchEditor))return;
            if(editorKind==SearchEditor)DestroyEditor();
            view.searchOpen=false;view.query.clear();view.filtered=false;view.visible.clear();view.scroll=searchRestoreScroll;
            pressed.reset();RefreshIcons();window.Paint();
        }
        void ToggleSearch(){
            if(Collapsed())return;
            if(view.searchOpen){CloseSearch();SetFocus(window.Handle());return;}
            FinishTitle(true);searchRestoreScroll=view.scroll;view.searchOpen=true;
            BeginEditor(SearchEditor);RefreshIcons();window.Paint();
        }
        void ExpandTemporarily(bool focus=true){
            if(!Collapsed())return;
            view.temporaryExpanded=true;
            if(!Configure()){
                view.temporaryExpanded=false;Configure();owner.error="runtime";owner.Publish(true);return;
            }
            if(focus)SetFocus(window.Handle());
            window.Paint();
        }
        void CollapseTemporary(){
            if(!view.temporaryExpanded)return;
            CloseSearch();FinishTitle(true);view.temporaryExpanded=false;Configure();
        }
        void CheckLostFocus(){
            const auto focus=GetFocus();
            const auto action=shelf::lens_organizer_focus(stopping,owner.applying,menu,externalDrop,
                focus==window.Handle()||(editor&&(focus==editor||IsChild(editor,focus))),view.temporaryExpanded,view.searchOpen);
            if(action==shelf::Focus::Ignore)return;
            ClearSelection();pointer.reset();
            if(action==shelf::Focus::Collapse)CollapseTemporary();
            if(action==shelf::Focus::Close)CloseSearch();
            window.Paint();
        }
        // Lifted-tab feedback: a small card that follows the cursor and says
        // what releasing here will do. 0 reorder, 1 drag out, 2 detach, 3 merge.
        UINT ghostDpi=0,removeDpi=0;
        void ShowTabGhost(int hint){
            const auto hwnd=window.Handle();
            if(!hwnd||!view.liftedTab||*view.liftedTab>=view.tabs.size())return;
            if(!tabGhost){
                static const bool registered=[]{
                    WNDCLASSEXW wc{};wc.cbSize=sizeof(wc);wc.lpfnWndProc=DefWindowProcW;
                    wc.hInstance=GetModuleHandleW(nullptr);wc.lpszClassName=TabGhostClass;
                    return RegisterClassExW(&wc)!=0||GetLastError()==ERROR_CLASS_ALREADY_EXISTS;
                }();
                if(!registered)return;
                tabGhost=CreateWindowExW(WS_EX_LAYERED|WS_EX_TRANSPARENT|WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE|WS_EX_TOPMOST,
                    TabGhostClass,L"",WS_POPUP,0,0,1,1,nullptr,nullptr,GetModuleHandleW(nullptr),nullptr);
                if(!tabGhost)return;
                window_layer::Register(tabGhost,window_layer::Kind::Popup,window.Handle());
                ghostState=-1;
            }
            const auto dpi=GetDpiForWindow(hwnd)?GetDpiForWindow(hwnd):96u;
            const auto frame=lens_organizer_ghost_frame(OrganizerGhostKind::Tab,100,dpi);
            if(hint!=ghostState||dpi!=ghostDpi){
                WidgetBitmap bitmap;
                if(!RenderOrganizerGhost(bitmap,frame,dpi,{},view.tabs[*view.liftedTab],hint)||!ghostSurface.Upload(bitmap))return;
                ghostState=hint;ghostDpi=dpi;
            }
            POINT cursor{};GetCursorPos(&cursor);
            const POINT at{cursor.x+frame.dx,cursor.y+frame.dy};
            ghostSurface.Compose(tabGhost,at,{static_cast<LONG>(ghostSurface.Width()),static_cast<LONG>(ghostSurface.Height())});
            if(!IsWindowVisible(tabGhost))ShowWindow(tabGhost,SW_SHOWNOACTIVATE);
        }
        void PrepareExportImage(){
            exportImage={};
            const auto* c=Collection();if(!c)return;
            const auto found=std::find_if(c->items.begin(),c->items.end(),[&](const auto& item){return item.id==dragPrimary;});
            if(found==c->items.end())return;
            // Match the launchpad's normal drag icon, without a Shell thumbnail
            // card or backing shadow. Render once, using the already loaded icon.
            const auto dpi=GetDpiForWindow(window.Handle());
            const auto frame=lens_organizer_ghost_frame(OrganizerGhostKind::Export,100,dpi);
            RenderOrganizerGhost(exportImage,frame,dpi,icons.Find(Wide(found->path)));
        }
        bool ExportDragImage(SHDRAGIMAGE* image)const{
            if(!image||!exportImage.width||!exportImage.height||exportImage.pixels.empty())return false;
            BITMAPINFO info{};info.bmiHeader.biSize=sizeof(BITMAPINFOHEADER);
            info.bmiHeader.biWidth=static_cast<LONG>(exportImage.width);
            info.bmiHeader.biHeight=-static_cast<LONG>(exportImage.height);
            info.bmiHeader.biPlanes=1;info.bmiHeader.biBitCount=32;
            void* bits=nullptr;
            const auto bitmap=CreateDIBSection(nullptr,&info,DIB_RGB_COLORS,&bits,nullptr,0);
            if(!bitmap)return false;
            // The Shell helper consumes straight alpha, WidgetCanvas is premultiplied.
            if(!shelf::lens_organizer_export(static_cast<std::uint32_t*>(bits),shelf::Span(exportImage.pixels),
                static_cast<std::size_t>(exportImage.width)*exportImage.height)){
                DeleteObject(bitmap);return false;
            }
            *image={};image->sizeDragImage={static_cast<LONG>(exportImage.width),static_cast<LONG>(exportImage.height)};
            image->ptOffset={image->sizeDragImage.cx/2,image->sizeDragImage.cy/2};
            image->hbmpDragImage=bitmap;image->crColorKey=CLR_NONE;
            // The drag image helper owns this gesture-specific, unselected DIB.
            return true;
        }
        // As the Dock does: the dragged icon follows the pointer over the
        // desktop with "移除" above it; releasing takes it out of the organizer.
        void ShowRemoveGhost(POINT cursor){
            const auto hwnd=window.Handle();const auto* c=Collection();
            if(!hwnd||!c)return;
            const auto found=std::find_if(c->items.begin(),c->items.end(),[&](const auto& item){return item.id==dragPrimary;});
            if(found==c->items.end())return;
            if(!removeGhost){
                static const bool registered=[]{
                    WNDCLASSEXW wc{};wc.cbSize=sizeof(wc);wc.lpfnWndProc=DefWindowProcW;
                    wc.hInstance=GetModuleHandleW(nullptr);wc.lpszClassName=RemoveGhostClass;
                    return RegisterClassExW(&wc)!=0||GetLastError()==ERROR_CLASS_ALREADY_EXISTS;
                }();
                if(!registered)return;
                removeGhost=CreateWindowExW(WS_EX_LAYERED|WS_EX_TRANSPARENT|WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE|WS_EX_TOPMOST,
                    RemoveGhostClass,L"",WS_POPUP,0,0,1,1,nullptr,nullptr,GetModuleHandleW(nullptr),nullptr);
                if(!removeGhost)return;
                window_layer::Register(removeGhost,window_layer::Kind::Popup,window.Handle());
                removeGhostDrawn=false;
            }
            const auto dpi=GetDpiForWindow(hwnd)?GetDpiForWindow(hwnd):96u;
            const auto frame=lens_organizer_ghost_frame(OrganizerGhostKind::Remove,c->iconScale,dpi);
            if(!removeGhostDrawn||dpi!=removeDpi){
                WidgetBitmap bitmap;
                if(!RenderOrganizerGhost(bitmap,frame,dpi,icons.Find(Wide(found->path)),{},0,interaction.Dragged().size())
                    ||!removeGhostSurface.Upload(bitmap))return;
                removeGhostDrawn=true;removeDpi=dpi;
            }
            const POINT at{cursor.x+frame.dx,cursor.y+frame.dy};
            removeGhostSurface.Compose(removeGhost,at,{static_cast<LONG>(removeGhostSurface.Width()),static_cast<LONG>(removeGhostSurface.Height())});
            if(!IsWindowVisible(removeGhost))ShowWindow(removeGhost,SW_SHOWNOACTIVATE);
        }
        bool RemoveGhostShown()const{return removeGhost&&IsWindowVisible(removeGhost);}
        void HideRemoveGhost(){
            removeGhostDrawn=false;
            if(removeGhost){const auto old=removeGhost;removeGhost=nullptr;DestroyWindow(old);}
            removeGhostSurface.Release();
        }
        void HideTabGhost(){
            view.tabInsert.reset();ghostState=-1;
            if(tabGhost){const auto old=tabGhost;tabGhost=nullptr;DestroyWindow(old);}
            ghostSurface.Release();
        }
        // Updates insertion slot, merge highlight and ghost for a lifted tab.
        void TrackLiftedTab(HWND hwnd,LPARAM l){
            POINT cursor{};GetCursorPos(&cursor);
            owner.HighlightMerge(*this,cursor);
            const auto p=ClientPoint(hwnd,l);const auto layout=Layout();
            const auto plan=shelf::lens_organizer_insert_tab(p,layout.tabStrip,shelf::Span(layout.tabs),
                WindowContains(cursor),owner.MergeTargetAt(*this,cursor)!=nullptr);
            if(plan.index==SIZE_MAX)view.tabInsert.reset();else view.tabInsert=plan.index;
            ShowTabGhost(plan.hint);
        }
        void Open(std::size_t index){
            const auto* c=Collection();if(!c||index>=c->items.size())return;
            struct Request{Entry& self;std::wstring path;std::string id,name;};
            const auto& item=c->items[index];
            Request request{*this,Wide(item.path),item.id,item.name};
            const bool exists=GetFileAttributesW(request.path.c_str())!=INVALID_FILE_ATTRIBUTES;
            shelf::lens_organizer_open(&request,[](void* data,shelf::ItemOp op,shelf::Text text,shelf::Text title) noexcept {
                auto& req=*static_cast<Request*>(data);auto& e=req.self;
                using shelf::ItemOp;
                try{
                    switch(op){
                    case ItemOp::Start:return e.owner.open(e.window.Handle(),req.path);
                    case ItemOp::CloseSearch:e.CloseSearch();break;
                    case ItemOp::Ask:return MessageBoxW(e.window.Handle(),Wide(shelf::Copy(text)).c_str(),
                        Wide(shelf::Copy(title)).c_str(),MB_YESNO|MB_ICONQUESTION)==IDYES;
                    case ItemOp::Remove:if(const auto i=e.FindItem(req.id))e.Remove(*i);break;
                    case ItemOp::Failure:e.owner.error=shelf::Copy(text);e.owner.Publish(true);break;
                    }
                    return true;
                }catch(...){return false;}
            },exists,view.searchOpen,shelf::Bytes(request.name));
        }
        void Remove(std::size_t index){
            const auto* c=Collection();if(!c||index>=c->items.size())return;
            const auto itemId=c->items[index].id,content=ContentId();
            // Indices shift after removal; keep keyboard focus on the same item.
            const auto focus=shelf::lens_organizer_keep_focus(view.selected.value_or(SIZE_MAX),index,c->items.size())?
                c->items[*view.selected].id:std::string{};
            pressed.reset();dragging=false;if(GetCapture()==window.Handle())ReleaseCapture();
            const bool ok=owner.Apply([&](auto& state){organizer::RemoveItem(state,content,itemId);});
            if(ok){
                view.selected=FindItem(focus,true);
                SyncSelection();window.Paint();
            }
            owner.Publish(!ok);
        }
        void RemoveSelection(){RemoveIds(interaction.Selected());}
        void RemoveIds(const std::vector<std::string>& ids,std::string content={}){
            if(ids.empty()||!Collection())return;
            pressed.reset();dragging=false;if(GetCapture()==window.Handle())ReleaseCapture();
            if(content.empty())content=ContentId();
            const bool ok=owner.Apply([&](auto& state){
                shelf::RemoveReferences(state,content,ids);
            });
            if(ok){interaction.Clear();view.selected.reset();SyncSelection();}
            owner.Publish(!ok);
        }
        std::vector<std::string> SelectedPaths() const {
            std::vector<std::string> paths;
            const auto* c=Collection();
            if(!c)return paths;
            std::vector<std::size_t> indices;
            SelectionIndices(indices,view.selected.value_or(SIZE_MAX));
            for(const auto i:indices)paths.push_back(c->items[i].path);
            return paths;
        }
        void DeleteIcons(const std::vector<std::string>& paths){
            struct Request {
                Impl& owner;HWND hwnd;const std::vector<std::string>& paths;std::vector<std::string> removed;
            } request{owner,window.Handle(),paths,{}};
            const auto rows=shelf::Strings(paths);
            shelf::lens_organizer_recycle(&request,[](void* data,shelf::Recycle op,shelf::Text text,shelf::Text title) noexcept -> std::size_t{
                auto& req=*static_cast<Request*>(data);auto& session=req.owner;
                using shelf::Recycle;
                try{
                    switch(op){
                    case Recycle::Allowed:return std::none_of(req.paths.begin(),req.paths.end(),IsManagedShellLocationShortcut)&&
                        session.desktopSource.CanRecycle(req.paths);
                    case Recycle::Confirm:
                        session.applying=true;
                        return MessageBoxW(req.hwnd,Wide(shelf::Copy(text)).c_str(),Wide(shelf::Copy(title)).c_str(),
                            MB_OKCANCEL|MB_ICONWARNING|MB_DEFBUTTON2)==IDOK;
                    case Recycle::Live:return IsWindow(req.hwnd)&&!session.stopped;
                    case Recycle::Perform:
                        req.removed=session.desktopSource.Recycle(req.hwnd,req.paths);
                        return req.removed.size();
                    case Recycle::Release:session.applying=false;break;
                    case Recycle::Commit:{
                        const organizer::TextKey key=PathKey;
                        shelf::Args args;args.ids=&req.removed;args.key=&key;
                        return session.Edit(shelf::Action::Recycled,args);
                    }
                    case Recycle::Report:
                        if(text.len)session.error=shelf::Copy(text);
                        session.desktopSource.Refresh();session.Publish(text.len!=0);break;
                    case Recycle::EditFailure:
                        session.desktopSource.Refresh();session.Publish(true);break;
                    }
                    return 1;
                }catch(...){return 0;}
            },owner.applying,owner.stopped,shelf::Span(rows));
        }
        void Command(UINT command){
            if(owner.stopped||owner.applying)return;
            if(command==CheckFocus){CheckLostFocus();return;}
            if(command==MergeCommand){owner.FinishMerge();return;}
            if(interaction.Dragging()||marquee)CancelDrag();
            using Choice=shelf::Menu;
            const auto choice=shelf::lens_organizer_menu(command,!interaction.Selected().empty(),view.selected.has_value());
            switch(choice){
            case Choice::Recycle:DeleteIcons(SelectedPaths());return;
            case Choice::RemoveMany:RemoveSelection();return;
            case Choice::Remove:Remove(*view.selected);return;
            case Choice::Create:owner.Create(*this);return;
            case Choice::Settings:owner.Select(id);if(owner.openSettings)owner.openSettings();return;
            case Choice::Close:owner.Close(*this);return;
            case Choice::Acrylic:owner.Native(*this,WidgetAction::Acrylic,window.Bounds());return;
            case Choice::Transparent:owner.Native(*this,WidgetAction::Transparent,window.Bounds());return;
            case Choice::Liquid:owner.Native(*this,WidgetAction::Liquid,window.Bounds());return;
            case Choice::Frosted:owner.Native(*this,WidgetAction::Frosted,window.Bounds());return;
            case Choice::Reset:owner.Native(*this,WidgetAction::Reset,window.Bounds());return;
            case Choice::Lock:owner.Native(*this,WidgetAction::Lock,window.Bounds());return;
            case Choice::Collapse:case Choice::Expand:{
                FinishTitle(false);CloseSearch();
                const bool temporary=view.temporaryExpanded;view.temporaryExpanded=false;
                const bool ok=owner.SetWindow(id,choice==Choice::Collapse?Setting::Collapse:Setting::Expand);
                if(!ok&&temporary){view.temporaryExpanded=true;Configure();}
                owner.Publish(!ok);return;
            }
            case Choice::List:case Choice::Icons:
                owner.Publish(!owner.SetWindow(id,choice==Choice::List?Setting::List:Setting::Icons));return;
            case Choice::Ignore:return;
            }
        }
        void Menu(LPARAM l){
            POINT point{GET_X_LPARAM(l),GET_Y_LPARAM(l)};
            const bool keyboardInvocation=point.x==-1&&point.y==-1;
            if(keyboardInvocation)GetCursorPos(&point);
            MenuAt(point,keyboardInvocation);
        }
        void MenuAt(POINT point,bool keyboardInvocation){
            if(menu)return;
            if(pressed||interaction.Dragging()||marquee)CancelDrag();
            pointer.reset();hover.reset();window.Paint();
            const auto* c=Collection();if(!c)return;
            // On an icon (or the Menu key with one focused) the menu acts on it:
            // a click outside the current selection selects just that icon.
            OrganizerHit hit{};
            if(!keyboardInvocation){
                POINT client=point;ScreenToClient(window.Handle(),&client);
                const auto p=ClientPoint(window.Handle(),MAKELPARAM(client.x,client.y));const auto b=window.Bounds();
                hit=HitOrganizer(static_cast<float>(b.width),static_cast<float>(b.height),*c,p.x,p.y,view);
            }
            const auto ctx=shelf::lens_organizer_context(shelf::Span(ItemKeys()),shelf::Span(shelf::Strings(interaction.Selected())),
                view.selected.value_or(SIZE_MAX),view.tabs.size(),keyboardInvocation,titleFocused,hit.kind,hit.index);
            const auto tabId=c->id;
            using shelf::MenuSource;
            using shelf::MenuResult;
            const auto result=[&](MenuSource source,UINT command,std::size_t count){
                return shelf::lens_organizer_menu_result(source,command,count,
                    owner.stopped||stopping||owner.applying,ContentId()==tabId);
            };
            if(ctx.select)SelectFocus(ctx.index);
            if(ctx.paint)window.Paint();
            if(ctx.item){
                auto paths=SelectedPaths();
                if(paths.empty())return;
                auto index=ctx.index;
                if(index>=c->items.size()){
                    std::vector<shelf::Text> all;
                    for(const auto& entry:c->items)all.push_back(shelf::Bytes(entry.path));
                    index=shelf::lens_organizer_lookup(shelf::Span(all),shelf::Bytes(paths.front()),false);
                }
                if(index>=c->items.size())return;
                const auto itemId=c->items[index].id,itemPath=c->items[index].path;
                using shelf::ItemMenu;
                const bool system=IsManagedShellLocationShortcut(itemPath);
                const bool shared=!system&&SameShellParent(paths);
                const auto route=shelf::lens_organizer_item_menu(paths.size(),system,shared,
                    shared&&paths.size()>1&&std::any_of(paths.begin(),paths.end(),IsManagedShellLocationShortcut));
                if(route==ItemMenu::SystemOne||route==ItemMenu::ShellOne){
                    SelectFocus(index);window.Paint();paths={itemPath};
                }
                if(route==ItemMenu::System||route==ItemMenu::SystemOne){
                    menu=true;
                    const auto command=LumeWidgetMenu::ShowOrganizerSystemItem(window.Handle(),point);
                    menu=false;
                    const auto action=result(MenuSource::System,command,paths.size());
                    if(action==MenuResult::Remove)RemoveIds({itemId});
                    if(action==MenuResult::Open)if(const auto i=FindItem(itemId))Open(*i);
                    return;
                }
                std::vector<std::wstring> shellPaths;shellPaths.reserve(paths.size());
                for(const auto& itemPathInMenu:paths)shellPaths.push_back(Wide(itemPathInMenu));
                menu=true;
                const bool shown=owner.shellContextMenu(window.Handle(),point,shellPaths);
                if(result(MenuSource::Shell,shown,paths.size())==MenuResult::Retry){
                    SelectFocus(index);window.Paint();
                    owner.shellContextMenu(window.Handle(),point,{Wide(itemPath)});
                }
                menu=false;
                return;
            }
            Gdiplus::GdiplusStartupInput input;ULONG_PTR token=0;
            if(Gdiplus::GdiplusStartup(&token,&input,nullptr)!=Gdiplus::Ok)return;
            menu=true;
            if(ctx.category){
                std::vector<LumeWidgetMenu::Action> actions;
                for(std::size_t i=0;i<view.tabs.size();++i){
                    const auto label=shelf::lens_organizer_category(i,view.activeTab);
                    actions.push_back({Wide(shelf::Copy(label.prefix))+view.tabs[i],label.command,label.enabled});
                }
                const auto choice=LumeWidgetMenu::ShowItems(window.Handle(),point,actions,true);
                menu=false;Gdiplus::GdiplusShutdown(token);
                if(result(MenuSource::Category,choice,view.tabs.size())==MenuResult::Activate)
                    Activate(choice-1);
                return;
            }
            const auto command=LumeWidgetMenu::ShowOrganizer(window.Handle(),point,
                c->mode==organizer::Mode::Collapsed,c->layout==organizer::Layout::List,c->frosted,c->locked,c->transparent,true,c->acrylic);
            menu=false;Gdiplus::GdiplusShutdown(token);
            if(command==1){if(ContentId()==tabId)owner.Close(*this,true);}
            else Command(command);
        }
        void HideNameTip(){
            if(!nameTip||nameTipHit.kind==OrganizerHit::Kind::None)return;
            nameTipHit={};
            TTTOOLINFOW tool{};tool.cbSize=TTTOOLINFOW_V2_SIZE;tool.hwnd=window.Handle();tool.uId=1;
            SendMessageW(nameTip,TTM_TRACKACTIVATE,FALSE,reinterpret_cast<LPARAM>(&tool));
        }
        bool CanShowNameTip(OrganizerHit hit)const{
            const auto* collection=Collection();
            const shelf::Tip input{hit.kind,collection&&collection->showNames,pressed.has_value(),marquee.has_value(),
                externalDrop,editor!=nullptr,menu,GetCapture()!=nullptr};
            return collection&&shelf::lens_organizer_can_tip(&input);
        }
        void ShowNameTip(HWND hwnd,OrganizerHit hit,LPARAM location){
            const auto* collection=Collection();
            if(!collection||!CanShowNameTip(hit)||!IsWindowVisible(hwnd))return;
            std::wstring name;
            if(ItemHit(hit)&&hit.index<collection->items.size())name=Wide(collection->items[hit.index].name);
            else if(hit.kind==OrganizerHit::Kind::Tab&&hit.index<view.tabs.size())name=view.tabs[hit.index];
            else if(hit.kind==OrganizerHit::Kind::Title&&view.tabs.empty())name=Wide(collection->title);
            if(name.empty())return;

            POINT cursor{GET_X_LPARAM(location),GET_Y_LPARAM(location)};
            ClientToScreen(hwnd,&cursor);
            if(WindowFromPoint(cursor)!=hwnd)return;
            TTTOOLINFOW tool{};tool.cbSize=TTTOOLINFOW_V2_SIZE;tool.hwnd=hwnd;tool.uId=1;
            if(!nameTip){
                INITCOMMONCONTROLSEX controls{sizeof(controls),ICC_WIN95_CLASSES};
                if(!InitCommonControlsEx(&controls))return;
                nameTip=CreateWindowExW(WS_EX_TOPMOST|WS_EX_NOACTIVATE,TOOLTIPS_CLASSW,nullptr,
                    WS_POPUP|TTS_NOPREFIX|TTS_ALWAYSTIP,CW_USEDEFAULT,CW_USEDEFAULT,CW_USEDEFAULT,CW_USEDEFAULT,
                    hwnd,nullptr,owner.instance,nullptr);
                if(!nameTip)return;
                tool.uFlags=TTF_TRACK|TTF_ABSOLUTE|TTF_TRANSPARENT;
                if(!window_layer::Register(nameTip,window_layer::Kind::Popup,hwnd)||
                    !SendMessageW(nameTip,TTM_ADDTOOLW,0,reinterpret_cast<LPARAM>(&tool))){
                    DestroyWindow(nameTip);nameTip=nullptr;return;
                }
            }
            const auto dpi=static_cast<int>(GetDpiForWindow(hwnd));
            nameTipText=std::move(name);tool.lpszText=nameTipText.data();
            SendMessageW(nameTip,TTM_SETMAXTIPWIDTH,0,MulDiv(480,dpi,96));
            SendMessageW(nameTip,TTM_UPDATETIPTEXTW,0,reinterpret_cast<LPARAM>(&tool));
            SendMessageW(nameTip,TTM_TRACKPOSITION,0,MAKELPARAM(cursor.x+MulDiv(12,dpi,96),cursor.y+MulDiv(20,dpi,96)));
            nameTipHit=hit;
            SendMessageW(nameTip,TTM_TRACKACTIVATE,TRUE,reinterpret_cast<LPARAM>(&tool));
        }
        std::optional<LRESULT> Event(HWND hwnd,UINT message,WPARAM w,LPARAM l){
            if(owner.stopped||stopping||!Collection())return {};
            static const UINT dragImageMessage=RegisterWindowMessageW(DI_GETDRAGIMAGE);
            if(dragImageMessage&&message==dragImageMessage)
                return ExportDragImage(reinterpret_cast<SHDRAGIMAGE*>(l))?TRUE:FALSE;
            const auto hitAt=[&]{
                const auto b=window.Bounds();
                const auto [x,y]=ClientPoint(hwnd,l);
                auto hit=HitOrganizer(static_cast<float>(b.width),static_cast<float>(b.height),*Collection(),x,y,view);
                const auto kind=shelf::lens_organizer_pointer_hit(hit.kind,view.folding,
                    hit.kind==OrganizerHit::Kind::None&&Collapsed(),hit.kind==OrganizerHit::Kind::None&&InViewport({x,y}));
                if(kind!=hit.kind)hit={kind,0};
                return hit;
            };
            if(message==WM_MOUSEHOVER){ShowNameTip(hwnd,hitAt(),l);return 0;}
            switch(message){
            case WM_SIZE:case WM_MOVE:case WM_DPICHANGED:case WM_MOUSELEAVE:case WM_KILLFOCUS:
            case WM_MOUSEWHEEL:case WM_LBUTTONDOWN:case WM_LBUTTONDBLCLK:case WM_CONTEXTMENU:case WM_KEYDOWN:
                HideNameTip();
                break;
            }
            if(message==WM_SETTINGCHANGE){
                RefreshMotionSettings();
                if(reducedMotion&&(view.folding||view.unfold<1.f))Configure();
                else window.Paint();
                return {};
            }
            if(message==WM_TIMER&&w==IconRetryTimer){
                PlanIconRetry(window.ContentVisible(),true);
                return 0;
            }
            if(message==WM_TIMER&&w==MotionTimer){
                if(!motionTimer)return 0;
                if(!window.ContentVisible()){PauseMotion();return 0;}
                const auto now=GetTickCount64();
                if(view.folding||view.unfold<1.f){
                    view.unfold=shelf::lens_organizer_fold(foldFrom,view.folding,now-unfoldStart);
                    if(view.unfold<=0.f&&view.folding){
                        // Only now resize the real HWND to the compact strip.
                        view.folding=false;view.unfold=1.f;
                        if(!Configure()){owner.error="runtime";owner.Publish(true);}
                        return 0;
                    }
                }
                const auto elapsed=shelf::lens_organizer_elapsed(now,lastScrollTick,true);
                lastScrollTick=now;
                if(pointer&&(interaction.Dragging()||externalDrop||marquee)){
                    const auto plan=MotionTick(Layout(),elapsed);
                    if(view.scroll!=plan.scroll){
                        view.scroll=plan.scroll;RefreshIcons();
                        if(plan.preview)PreviewDrag(*pointer);
                        if(plan.marquee)MarqueeSelection(*pointer);
                    }
                }
                window.Paint();return 0;
            }
            if(message==WM_CONTEXTMENU){Menu(l);return 0;}
            if(message==organizer_icon_ipc::ContextMenuFinishedMessage){owner.desktopSource.Refresh();return 0;}
            if(message==WM_TIMER&&w==DropHoverTimer){
                std::vector<shelf::Text> tabs;
                for(const auto* tab:organizer::Tabs(owner.state,id))tabs.push_back(shelf::Bytes(tab->id));
                const auto plan=shelf::lens_organizer_drop_hover(dropHoverPending,dropHoverDue,GetTickCount64(),externalDrop,
                    shelf::Bytes(dropHoverTarget),shelf::Bytes(ContentId()),shelf::Span(tabs));
                if(plan.stop){KillTimer(hwnd,DropHoverTimer);dropHoverPending=false;}
                if(plan.index!=SIZE_MAX)Activate(plan.index);
                if(plan.expand&&Collapsed()){ExpandTemporarily(false);dropExpanded=view.temporaryExpanded;}
                return 0;
            }
            if(message==WM_COMMAND){
                const auto command=LOWORD(w);
                if(command==CheckFocus||command==MergeCommand||command==LumeWidgetMenu::OrganizerMaterialNone||
                    (command>=1&&command<=LumeWidgetMenu::OrganizerDeleteIcon)){Command(command);return 0;}
            }
            if(message==WM_CTLCOLOREDIT&&editor&&reinterpret_cast<HWND>(l)==editor){
                const auto dc=reinterpret_cast<HDC>(w);SetTextColor(dc,RGB(255,255,255));
                // Original organizer inputs: transparent search, white 6% title.
                const BYTE channel=editorBackground;
                const auto color=RGB(channel,channel,channel);SetBkColor(dc,color);SetDCBrushColor(dc,color);
                return reinterpret_cast<LRESULT>(GetStockObject(DC_BRUSH));
            }
            if(message==WM_GETMINMAXINFO){
                auto* limits=reinterpret_cast<MINMAXINFO*>(l);const auto dpi=static_cast<int>(GetDpiForWindow(hwnd));
                const auto limitsDip=shelf::lens_organizer_window_size(0,0,Collapsed(),view.folding);
                limits->ptMinTrackSize={MulDiv(limitsDip.minWidth,dpi?dpi:96,96),MulDiv(limitsDip.minHeight,dpi?dpi:96,96)};
                limits->ptMaxTrackSize={MulDiv(limitsDip.maxWidth,dpi?dpi:96,96),MulDiv(limitsDip.maxHeight,dpi?dpi:96,96)};
                return 0;
            }
            if(message==WM_TIMER&&w==TabPressTimer){
                KillTimer(hwnd,TabPressTimer);
                if(pressed&&pressed->kind==OrganizerHit::Kind::Tab&&!dragging&&view.tabs.size()>1){
                    view.liftedTab=pressed->index;SyncTabs();dragging=true;SetCursor(LoadCursorW(nullptr,IDC_SIZEALL));
                    POINT cursor{};GetCursorPos(&cursor);ScreenToClient(hwnd,&cursor);
                    TrackLiftedTab(hwnd,MAKELPARAM(cursor.x,cursor.y));window.Paint();
                }
                return 0;
            }
            if(message==WM_MOVE&&windowMoving){
                if(GetKeyState(VK_SHIFT)&0x8000){POINT cursor{};GetCursorPos(&cursor);owner.HighlightMerge(*this,cursor);}
                else owner.EndMergeHighlight();
            }
            if(message==WM_SIZE||message==WM_MOVE||message==WM_DPICHANGED){
                PositionEditor();
                if(message==WM_DPICHANGED)RefreshIcons(HIWORD(w));
                else if(message==WM_SIZE)RefreshIcons();
                return {};
            }
            if(message==WM_KILLFOCUS){
                if(interaction.Dragging()||marquee)CancelDrag();
                pointer.reset();PostMessageW(hwnd,WM_COMMAND,CheckFocus,0);window.Paint();return {};
            }
            if(message==WM_MOUSEWHEEL){
                POINT screen{GET_X_LPARAM(l),GET_Y_LPARAM(l)};ScreenToClient(hwnd,&screen);
                const auto p=ClientPoint(hwnd,MAKELPARAM(screen.x,screen.y));const auto layout=Layout();
                const auto plan=shelf::lens_organizer_wheel(layout.tabStrip,p,!view.tabs.empty(),view.liftedTab.has_value(),
                    Collapsed(),GET_WHEEL_DELTA_WPARAM(w),{view.tabScroll,view.scroll},{layout.maxTabScroll,layout.maxScroll});
                using shelf::Wheel;
                switch(plan.action){
                case Wheel::Back:case Wheel::Next:CycleTab(plan.action==Wheel::Back);break;
                case Wheel::Tabs:view.tabScroll=plan.offset;window.Paint();break;
                case Wheel::Items:
                    view.scroll=plan.offset;RefreshIcons();
                    if(pointer&&interaction.Dragging())PreviewDrag(*pointer);
                    hover.reset();window.Paint();break;
                case Wheel::Ignore:break;
                }
                return 0;
            }
            if(message==WM_LBUTTONDBLCLK){
                const auto hit=hitAt();lastClick=0;pressed.reset();
                shelf::Click input{};input.native=true;input.kind=hit.kind;
                input.modified=(w&(MK_CONTROL|MK_SHIFT))!=0;
                input.other=hit.kind==OrganizerHit::Kind::Tab&&TabId(hit.index)!=ContentId();
                const auto plan=shelf::lens_organizer_click(&input);
                using shelf::ClickAction;
                if(plan.action==ClickAction::Focus){SelectFocus(hit.index,(w&MK_CONTROL)!=0,(w&MK_SHIFT)!=0);window.Paint();return 0;}
                if(plan.action==ClickAction::Open){
                    titleFocused=false;Open(hit.index);SelectFocus(hit.index);window.Paint();return 0;
                }
                if(plan.action==ClickAction::Edit){
                    if(hit.kind==OrganizerHit::Kind::Tab){KillTimer(hwnd,TabPressTimer);view.liftedTab.reset();}
                    if(plan.activate)Activate(hit.index);
                    BeginEditor(TitleEditor);return 0;
                }
            }
            if(message==WM_LBUTTONDOWN){
                FinishTitle(true);
                const auto hit=hitAt();
                const auto plan=shelf::lens_organizer_press(hit.kind,view.searchOpen,view.tabs.size(),
                    hit.kind==OrganizerHit::Kind::None&&InViewport(ClientPoint(hwnd,l)),Collapsed(),(w&(MK_CONTROL|MK_SHIFT))!=0,
                    ItemHit(hit)&&interaction.IsSelected(Collection()->items[hit.index].id));
                if(plan.clear)ClearSelection();
                if(plan.closeSearch)CloseSearch();
                if(plan.consume){SetFocus(hwnd);return 0;}
                if(hit.kind!=OrganizerHit::Kind::None){
                    pressed=hit;pressPoint={GET_X_LPARAM(l),GET_Y_LPARAM(l)};dragging=false;
                    pointer=ClientPoint(hwnd,l);clickCollapse=false;
                    titleFocused=plan.title;
                    if(hit.kind==OrganizerHit::Kind::Tab){
                        GetCursorPos(&tabPressScreen);view.liftedTab.reset();tabPressTick=GetTickCount();
                        if(plan.hold)SetTimer(hwnd,TabPressTimer,plan.hold,nullptr);
                    }
                    if(ItemHit(hit)){
                        const bool control=(w&MK_CONTROL)!=0,shift=(w&MK_SHIFT)!=0;
                        clickCollapse=plan.collapse;
                        SelectFocus(hit.index,control,shift,true);titleFocused=false;
                    }
                    SetCapture(hwnd);SetFocus(hwnd);window.Paint();return 0;
                }
                const auto point=ClientPoint(hwnd,l);
                if(plan.marquee){
                    pressPoint={GET_X_LPARAM(l),GET_Y_LPARAM(l)};pointer=point;dragging=false;lastClick=0;
                    marqueeBase=(w&MK_CONTROL)?interaction.Selected():std::vector<std::string>{};
                    if(!(w&MK_CONTROL))ClearSelection();
                    marqueeStartScroll=view.scroll;
                    marquee=WidgetRect{point.x,point.y,0,0};SetCapture(hwnd);SetFocus(hwnd);window.Paint();return 0;
                }
            }
            if(message==WM_MOUSEMOVE){
                pointer=ClientPoint(hwnd,l);
                if(marquee){MarqueeSelection(*pointer);window.Paint();return 0;}
                const auto hit=hitAt();
                if(!SameHit(hit,nameTipHit))HideNameTip();
                if(nameTipHit.kind==OrganizerHit::Kind::None&&CanShowNameTip(hit)){
                    TRACKMOUSEEVENT track{sizeof(track),TME_HOVER,hwnd,HOVER_DEFAULT};
                    TrackMouseEvent(&track);
                }
                using shelf::Drag;
                auto move=Drag::Wait;
                if(pressed){
                    const shelf::Movement input{view.tabs.size(),pressed->kind,GetTickCount()-tabPressTick,GetDpiForWindow(hwnd),
                        GET_X_LPARAM(l)-pressPoint.x,GET_Y_LPARAM(l)-pressPoint.y,GetSystemMetrics(SM_CXDRAG),GetSystemMetrics(SM_CYDRAG),
                        view.liftedTab.has_value(),Locked(),view.filtered,interaction.Dragging()};
                    move=shelf::lens_organizer_move_pointer(&input);
                }
                if(move==Drag::Lift){
                    dragging=true;TrackLiftedTab(hwnd,l);SetCursor(LoadCursorW(nullptr,IDC_SIZEALL));
                    window.Paint();return 0;
                }
                const auto tabHover=hit.kind==OrganizerHit::Kind::Tab?std::optional<std::size_t>(hit.index):std::nullopt;
                if(view.hoverTab!=tabHover){view.hoverTab=tabHover;window.Paint();}
                if(move!=Drag::Wait){
                    dragging=true;lastClick=0;
                    if(move==Drag::Move){MoveWindow(hwnd,l);return 0;}
                    if(move==Drag::Cancel){KillTimer(hwnd,TabPressTimer);pressed.reset();ReleaseCapture();return 0;}
                    if(move==Drag::Start){
                        dragPrimary=Collection()->items[pressed->index].id;
                        dragOriginal=ItemIds();interaction.BeginDrag(dragOriginal,dragPrimary);SyncSelection();
                        const auto layout=Layout();
                        const auto found=std::find_if(layout.cells.begin(),layout.cells.end(),[&](const auto& cell){return cell.index==pressed->index;});
                        const auto start=ClientPoint(hwnd,MAKELPARAM(pressPoint.x,pressPoint.y));
                        dragOffset=found!=layout.cells.end()?OrganizerPoint{start.x-found->bounds.x,start.y-found->bounds.y}:OrganizerPoint{};
                    }
                }
                if(interaction.Dragging()){
                    // Leaving the window drags the files to other programs, as
                    // from the desktop; the arrangement inside is left as it was.
                    // Released over the desktop itself, the icons leave the organizer.
                    POINT screen{GET_X_LPARAM(l),GET_Y_LPARAM(l)};ClientToScreen(hwnd,&screen);
                    RECT frame{};GetWindowRect(hwnd,&frame);
                    if(!PtInRect(&frame,screen)){
                        // Over the desktop the icons stay with us, as on the Dock;
                        // over a program they are handed to it as files.
                        if(owner.overDesktop(screen)){ShowRemoveGhost(screen);return 0;}
                        HideRemoveGhost();
                        std::vector<std::wstring> paths;const auto ids=interaction.Dragged();
                        if(const auto* c=Collection()){
                            std::vector<shelf::Text> all;all.reserve(c->items.size());
                            for(const auto& item:c->items)all.push_back(shelf::Bytes(item.id));
                            const auto dragged=shelf::Strings(ids);
                            std::vector<std::size_t> indices;
                            shelf::lens_organizer_drag_items(shelf::Span(all),shelf::Span(dragged),&indices,shelf::Receive);
                            for(const auto i:indices)paths.push_back(Wide(c->items[i].path));
                        }
                        const auto sourceContent=ContentId();
                        PrepareExportImage();
                        CancelDrag();hover.reset();
                        owner.exportDropCollection.reset();owner.exporting=true;
                        const bool removed=owner.drag(hwnd,paths);
                        owner.exporting=false;
                        const auto drop=owner.exportDropCollection?shelf::Bytes(*owner.exportDropCollection):shelf::Text{};
                        const bool remove=shelf::lens_organizer_exported(removed,shelf::Bytes(sourceContent),drop,owner.stopped||stopping);
                        owner.exportDropCollection.reset();
                        exportImage={};
                        // Returning to the source is accepted as a duplicate by
                        // the receiver; it must not delete the original reference.
                        // A hover may have switched tabs while Shell held the drag.
                        if(remove)RemoveIds(ids,sourceContent);
                        return 0;
                    }
                    HideRemoveGhost();
                    PreviewDrag(*pointer);hover.reset();window.Paint();return 0;
                }
                const auto next=ItemHit(hit)?std::optional<std::size_t>(hit.index):std::nullopt;
                hover=next;window.Paint();
                return {};
            }
            if(message==WM_CAPTURECHANGED){
                // A release reads the insertion slot before releasing capture.
                if(!pressed){HideTabGhost();owner.EndMergeHighlight();}
                if(interaction.Dragging()||marquee)CancelDrag();else{pressed.reset();dragging=false;}
                return {};
            }
            if(message==WM_MOUSELEAVE){hover.reset();view.hoverTab.reset();if(!interaction.Dragging()&&!marquee)pointer.reset();window.Paint();return {};}
            if(message==WM_LBUTTONUP&&marquee){
                MarqueeSelection(ClientPoint(hwnd,l));marquee.reset();marqueeBase.clear();
                if(GetCapture()==hwnd)ReleaseCapture();
                window.Paint();return 0;
            }
            if(message==WM_LBUTTONUP&&pressed){
                const auto hit=hitAt(),down=*pressed;const bool moved=dragging;
                if(interaction.Dragging()&&RemoveGhostShown()){
                    const auto ids=interaction.Dragged();CancelDrag();RemoveIds(ids);lastClick=0;return 0;
                }
                if(interaction.Dragging()){
                    pointer=ClientPoint(hwnd,l);PreviewDrag(*pointer);CommitDrag(InViewport(*pointer));lastClick=0;return 0;
                }
                const auto slot=view.tabInsert;
                pressed.reset();dragging=false;if(GetCapture()==hwnd)ReleaseCapture();
                KillTimer(hwnd,TabPressTimer);
                if(down.kind==OrganizerHit::Kind::Tab&&view.liftedTab){
                    const auto from=*view.liftedTab;const auto tabId=TabId(from);view.liftedTab.reset();lastClick=0;
                    HideTabGhost();
                    POINT cursor{};GetCursorPos(&cursor);owner.EndMergeHighlight();window.Paint();
                    if(tabId.empty())return 0;
                    const auto* target=owner.MergeTargetAt(*this,cursor);
                    switch(shelf::lens_organizer_tab_drop(target!=nullptr,slot.has_value(),WindowContains(cursor))){
                    case shelf::TabDrop::Merge:owner.RequestMerge(tabId,target->id,true);break;
                    case shelf::TabDrop::Move:owner.MoveTab(id,tabId,*slot);break;
                    case shelf::TabDrop::Detach:owner.Detach(*this,tabId,cursor);break;
                    case shelf::TabDrop::None:break;
                    }
                    return 0;
                }
                const shelf::Click input{hit.kind,GetTickCount(),lastClick,GetDoubleClickTime(),
                    GET_X_LPARAM(l)-lastPoint.x,GET_Y_LPARAM(l)-lastPoint.y,GetSystemMetrics(SM_CXDOUBLECLK),GetSystemMetrics(SM_CYDOUBLECLK),
                    false,moved,SameHit(hit,down),SameHit(hit,lastHit),Collapsed(),
                    hit.kind==OrganizerHit::Kind::Tab&&TabId(hit.index)!=ContentId(),clickCollapse,(w&(MK_CONTROL|MK_SHIFT))!=0};
                const auto plan=shelf::lens_organizer_click(&input);
                if(plan.select){SelectFocus(hit.index);window.Paint();}
                if(plan.remember){lastClick=input.now;lastHit=hit;lastPoint={GET_X_LPARAM(l),GET_Y_LPARAM(l)};}
                else if(!moved)lastClick=0;
                if(plan.activate)Activate(hit.index);
                using shelf::ClickAction;
                switch(plan.action){
                case ClickAction::Expand:ExpandTemporarily();break;
                case ClickAction::Activate:Activate(hit.index);break;
                case ClickAction::Open:Open(hit.index);break;
                case ClickAction::Edit:BeginEditor(TitleEditor);break;
                default:break;
                }
                return 0;
            }
            if(message==WM_KEYDOWN||message==WM_SYSKEYDOWN){
                const auto* collection=Collection();
                const shelf::Keyboard input{view.selected.value_or(SIZE_MAX),collection?collection->items.size():0,static_cast<unsigned>(w),
                    GetKeyState(VK_CONTROL)<0,GetKeyState(VK_SHIFT)<0,GetKeyState(VK_MENU)<0||
                        (message==WM_SYSKEYDOWN&&(l&(static_cast<LPARAM>(1)<<29))),
                    interaction.Dragging()||marquee,pressed.has_value(),view.searchOpen,view.temporaryExpanded,
                    Collapsed(),titleFocused,!interaction.Selected().empty(),view.filtered};
                const auto nav=shelf::lens_organizer_key(&input,shelf::Span(view.visible));
                using shelf::Key;
                switch(nav.action){
                case Key::Pass:return {};
                case Key::Handled:return 0;
                case Key::Cancel:CancelDrag();return 0;
                case Key::CloseSearch:CloseSearch();return 0;
                case Key::Collapse:CollapseTemporary();return 0;
                case Key::Expand:ExpandTemporarily();return 0;
                case Key::SelectAll:
                    interaction.SelectAll(ItemIds(true));SyncSelection();
                    if(!view.selection.empty())view.selected=view.selection.front();
                    window.Paint();return 0;
                case Key::Find:if(!view.searchOpen)ToggleSearch();else if(editor)SetFocus(editor);return 0;
                case Key::Menu:Menu(MAKELPARAM(-1,-1));return 0;
                case Key::Rename:BeginEditor(TitleEditor);return 0;
                case Key::Open:Open(nav.target);return 0;
                case Key::Remove:RemoveSelection();return 0;
                case Key::Cycle:CycleTab(input.shift);return 0;
                case Key::Tab:
                    titleFocused=nav.title;
                    if(nav.target!=SIZE_MAX)SelectFocus(nav.target);
                    else{view.selected.reset();interaction.Clear();SyncSelection();}
                    break;
                case Key::Move:{
                    auto ids=ItemIds();
                    std::swap(ids[input.selected],ids[nav.target]);
                    const auto content=ContentId();
                    const bool ok=owner.Apply([&](auto& state){organizer::Reorder(*organizer::Find(state,content),ids);});
                    if(ok)SelectFocus(nav.target);
                    owner.Publish(!ok);
                    break;
                }
                case Key::Focus:SelectFocus(nav.target,false,input.shift);break;
                case Key::Reveal:break;
                }
                RevealSelection();window.Paint();return 0;
            }
            if(message==WM_DROPFILES){
                const auto drop=reinterpret_cast<HDROP>(w);
                struct FinishDrop {HDROP handle;~FinishDrop(){DragFinish(handle);}} finish{drop};
                const UINT count=DragQueryFileW(drop,0xffffffff,nullptr,0);
                struct Batch{HDROP source;std::vector<std::string> paths;} batch{drop,{}};
                batch.paths.reserve(std::min<std::size_t>(count,256));
                const auto valid=shelf::lens_organizer_drop_files(&batch,count,1+2*sizeof(std::string),
                    [](void* data,UINT i,UINT length)noexcept->std::size_t{
                        auto& input=*static_cast<Batch*>(data);
                        if(!length)return DragQueryFileW(input.source,i,nullptr,0);
                        try{
                            std::wstring value(length+1,L'\0');
                            if(DragQueryFileW(input.source,i,value.data(),length+1)!=length)return 0;
                            value.resize(length);
                            return input.paths.emplace_back(OrganizerUtf8(value)).size();
                        }catch(...){return 0;}
                    });
                const bool ok=valid&&owner.AddPaths(ContentId(),batch.paths);if(!valid)owner.error="invalid";
                owner.Publish(!ok);return 0;
            }
            return {};
        }
        Impl& owner;std::string id,shownId;OrganizerViewState view;
        POINT tabPressScreen{};bool windowMoving=false;DWORD tabPressTick=0;
        HWND tabGhost=nullptr;LayeredSurface ghostSurface;int ghostState=-1;
        HWND removeGhost=nullptr;LayeredSurface removeGhostSurface;bool removeGhostDrawn=false;
        WidgetBitmap exportImage;
        HWND nameTip=nullptr;OrganizerHit nameTipHit{};std::wstring nameTipText;
        std::optional<std::size_t> hover;std::optional<OrganizerHit> pressed;
        POINT pressPoint{},lastPoint{};DWORD lastClick=0;OrganizerHit lastHit{};
        bool stopping=false,dragging=false,titleFocused=false,menu=false,composing=false,clickCollapse=false;
        organizer::Interaction interaction;OrganizerMotion motion;OrganizerDropTarget dropTarget;HWND dropWindow=nullptr;
        std::optional<OrganizerPoint> pointer;OrganizerPoint dragOffset{};std::string dragPrimary;
        std::optional<WidgetRect> marquee;std::vector<std::string> marqueeBase,dragOriginal;float marqueeStartScroll=0;
        bool reducedMotion=false,motionTimer=false,externalDrop=false;std::size_t externalCount=0;
        RECT foldedRect{};ULONGLONG unfoldStart=0;float foldFrom=0;bool wasFolded=false;
        bool dropExpanded=false,dropHoverPending=false;std::string dropHoverTarget;
        ULONGLONG dropHoverDue=0;
        float searchRestoreScroll=0;std::map<std::string,float> tabScrollPositions;
        ULONGLONG lastMotionTick=0,lastScrollTick=0;
        HWND editor=nullptr;UINT editorKind=0;WNDPROC editorProcedure=nullptr;HFONT font=nullptr;
        unsigned editorDpi=0;UINT editorCaretInterval=0;BYTE editorBackground=0;
        bool editorPaintPending=false,editorPainting=false,editorCaretVisible=true;
        OrganizerIconCache icons{OrganizerIconCache::Loader{},true,MaxOrganizerViewportIconPaths};
        bool missingIcons=false,iconRetryArmed=false;unsigned iconRetryChecks=0;
        std::atomic_bool iconUpdatePosted{false};NativeWidgetWindow window;
    };
    Impl(HINSTANCE instance,std::string path,Notify notify,std::function<void()> settings,settings::IFileStore* files,OpenTarget open,DragTargets drag,bool,std::vector<std::wstring> desktopRoots,ShellContextMenu shellContextMenu):
        instance(instance),path(std::move(path)),notify(std::move(notify)),openSettings(std::move(settings)),open(std::move(open)),drag(std::move(drag)),shellContextMenu(std::move(shellContextMenu)),
        store(files?*files:localFiles,PathKey),loaded(store.Load(this->path)),state(std::move(loaded.value)),
        desktopSource(instance,{},std::move(desktopRoots)){
        // Do not enumerate the user's desktop or start a directory watcher.
        // Preserve the legacy records only for recovery, outside the live list.
        organizer::UseCustomWindows(state);
        if(!this->open)this->open=[](HWND hwnd,const std::wstring& target){
            (void)hwnd;
            return OpenDesktopApplication(target);
        };
        if(!this->drag)this->drag=[](HWND hwnd,const std::vector<std::wstring>& paths){
            const auto result=DragPathsOutToDesktop(hwnd,paths);
            return result.desktop||result.organizer;
        };
        if(!this->shellContextMenu){
            ownsShellContextMenuHost=true;
            this->shellContextMenu=[](HWND hwnd,POINT point,const std::vector<std::wstring>& paths){
                return ShowOrganizerShellContextMenu(hwnd,point,paths);
            };
        }
    }
    ~Impl(){Shutdown();}
    HWND Handle(std::string_view id)const{
        const auto found=entries.find(std::string(id));return found==entries.end()?nullptr:found->second->window.Handle();
    }
    bool Running()const{
        return std::any_of(entries.begin(),entries.end(),[](const auto& entry){return entry.second->window.Handle()!=nullptr;});
    }
    const organizer::Collection* Shown()const{
        const auto reply=shelf::Run(shelf::Action::Shown,&state,nullptr,{selectedHost});
        return reply.status==organizer::Change::Changed&&reply.count<state.collections.size()?&state.collections[reply.count]:nullptr;
    }
    uint32_t SelectedGlassScope()const{
        const auto* shown=Shown();
        return lume::platform::windows::glass_scope::ForInstance(lume::platform::windows::glass_scope::Organizer,
            static_cast<uint32_t>(shown?shown->glassSlot:0));
    }
    // 打开设置 or a material choice on a window: the page turns to that window.
    void Select(const std::string& hostId){
        const auto* before=Shown();selectedHost=hostId;
        if(Shown()==before)return;
        if(glassChanged)glassChanged();
        Publish(false);
    }
    // Each host window but the first gets a glass slot of its own.
    void AssignGlassSlots(){
        std::vector<shelf::Slot> slots;
        slots.reserve(state.collections.size());
        for(const auto& c:state.collections)
            slots.push_back({c.glassSlot,c.parent.empty()&&!organizer::IsArchived(state,c),false});
        shelf::lens_organizer_slots(slots.data(),slots.size());
        for(std::size_t i=0;i<slots.size();++i){
            state.collections[i].glassSlot=slots[i].index;
            if(!slots[i].inherit)continue;
            glassSlotsAssigned=true;
            if(glassInherit)glassInherit(lume::platform::windows::glass_scope::ForInstance(
                lume::platform::windows::glass_scope::Organizer,static_cast<uint32_t>(slots[i].index)));
        }
    }
    std::wstring State(bool applied=false,bool saved=false)const{
        std::vector<shelf::Live> live;
        for(const auto& [id,entry]:entries){
            if(!entry->window.Handle())continue;
            live.push_back({shelf::Bytes(id),static_cast<int>(entry->window.MaterialState()),entry->window.PreferredBounds().transparent});
        }
        std::vector<std::size_t> counts;
        for(const auto& c:state.collections)counts.push_back(c.items.size());
        const shelf::Page page{shelf::Span(live),shelf::Span(counts),loaded.state,applied,saved};
        std::string json;
        shelf::Args args{selectedHost,error};
        args.page=&page;args.text=&json;
        shelf::Run(shelf::Action::Snapshot,&state,nullptr,args);
        return Wide(json);
    }
    void Publish(bool failed){if(notify&&!stopped)notify(State(),failed);}
    bool Runtime(){
        organizer::SyncGroups(state);
        shelf::WindowPlan plan{};
        shelf::Args args;args.plan=&plan;
        if(shelf::Run(shelf::Action::Runtime,&state,nullptr,args).status!=organizer::Change::Changed)return false;
        for(auto it=entries.begin();it!=entries.end();){
            const auto* c=organizer::Find(state,it->first);
            const auto step=c?plan.steps[c-state.collections.data()]:shelf::WindowStep::Retire;
            if(step!=shelf::WindowStep::Show)it->second->Stop();
            // A merged or deleted host may be the caller further up this
            // window's stack; keep the object alive until the next Apply.
            if(step==shelf::WindowStep::Retire){retired.push_back(std::move(it->second));it=entries.erase(it);}else ++it;
        }
        if(!plan.enabled){if(ownsShellContextMenuHost)StopOrganizerShellContextMenuHost();return true;}
        // Overlap the isolated STA startup with window and icon setup so the
        // first Shell context-menu request is less likely to pay its cold start.
        if(ownsShellContextMenuHost)WarmOrganizerShellContextMenuHost();
        AssignGlassSlots();
        for(std::size_t i=0;i<state.collections.size();++i){
            if(plan.steps[i]!=shelf::WindowStep::Show)continue;
            const auto& collection=state.collections[i];
            auto& entry=entries[collection.id];if(!entry)entry=std::make_unique<Entry>(*this,collection.id);
            entry->window.SetGlassScope(lume::platform::windows::glass_scope::ForInstance(
                lume::platform::windows::glass_scope::Organizer,static_cast<uint32_t>(collection.glassSlot)));
            if(!entry->Configure()){
                if(ownsShellContextMenuHost)StopOrganizerShellContextMenuHost();
                return false;
            }
        }
        if(ownsShellContextMenuHost&&entries.empty())StopOrganizerShellContextMenuHost();
        return true;
    }
    bool Restore(){if(stopped)return false;
        applying=true;const bool ok=Runtime();applying=false;if(!ok){error="runtime";for(auto& pair:entries)pair.second->Stop();}
        // A slot handed out here is kept: handing it out again at the next
        // start would copy the first window's glass over what was tuned since.
        if(ok&&std::exchange(glassSlotsAssigned,false))store.Save(path,state);
        return ok;}
    // The window's live size is the expanded size only while it is shown
    // expanded; a collapsed or temporarily expanded window updates position.
    static organizer::Bounds Stored(const organizer::Collection& c,const Entry& entry,const widget::Preferences& live){
        const bool fixed=c.mode==organizer::Mode::Collapsed||entry.view.temporaryExpanded;
        const auto previous=c.bounds.value_or(organizer::Bounds{0,0,DefaultWidth,DefaultHeight});
        return shelf::lens_organizer_stored(previous,{live.x,live.y,live.width,live.height},fixed);
    }
    void CaptureBounds(){
        for(auto& [id,entry]:entries)if(entry->window.Handle()){
            auto* c=organizer::Find(state,id);if(!c||!c->parent.empty())continue;
            c->bounds=Stored(*c,*entry,entry->window.PreferredBounds());
        }
    }
    struct Transition {
        struct Selection {organizer::Interaction interaction;std::optional<std::size_t> focus;};
        Impl& owner;
        const std::function<void(organizer::State&)>& edit;
        const organizer::Change* result;
        organizer::State previous;
        std::map<std::string,Selection> selections;
        static int Execute(void* ctx,shelf::Effect effect) noexcept {
            auto& self=*static_cast<Transition*>(ctx);
            auto& host=self.owner;
            using Op=shelf::Effect;
            try{
                switch(effect){
                case Op::Edit:
                    self.edit(host.state);
                    return static_cast<int>(self.result?*self.result:organizer::Change::Changed);
                case Op::Runtime:return host.Runtime()?1:0;
                case Op::Capture:host.CaptureBounds();break;
                case Op::Save:return host.store.Save(host.path,host.state)?1:0;
                case Op::Revert:host.state=std::move(self.previous);break;
                case Op::RestoreSelections:
                    for(auto& [id,entry]:host.entries){
                        const auto it=self.selections.find(id);if(it==self.selections.end())continue;
                        entry->interaction=std::move(it->second.interaction);entry->interaction.EndDrag();
                        entry->view.selected=it->second.focus;entry->Filter();entry->window.Paint();
                    }
                    break;
                case Op::Stop:for(auto& pair:host.entries)pair.second->Stop();break;
                case Op::Commit:host.loaded.state=organizer::LoadState::Loaded;break;
                }
                return 1;
            }catch(...){return 0;}
        }
    };
    bool Apply(const std::function<void(organizer::State&)>& update,const organizer::Change* edit=nullptr){
        if(stopped||applying)return false;
        retired.clear();
        applying=true;
        struct Guard{bool& flag;~Guard(){flag=false;}} guard{applying};
        CaptureBounds();
        Transition transition{*this,update,edit,state,{}};
        for(const auto& [id,entry]:entries)
            transition.selections.emplace(id,Transition::Selection{entry->interaction,entry->view.selected});
        using Result=shelf::Status;
        switch(shelf::lens_organizer_apply(&transition,Transition::Execute)){
        case Result::Ok:error.clear();return true;
        case Result::Invalid:error="invalid";break;
        case Result::Limit:error="limit";break;
        case Result::Runtime:error="runtime";break;
        case Result::Save:error="save";break;
        case Result::Rollback:error="rollback";break;
        }
        return false;
    }
    bool AddPaths(std::string_view collectionId,const std::vector<std::string>& paths){
        auto* collection=organizer::Find(state,collectionId);
        if(stopped||applying||!collection||organizer::IsArchived(state,*collection))return false;
        std::vector<shelf::Text> existing;
        existing.reserve(collection->items.size());
        for(const auto& item:collection->items)existing.push_back(shelf::Bytes(item.path));
        const auto incoming=shelf::Strings(paths);
        shelf::Paths batch;
        const shelf::Intake intake{&batch,shelf::Paths::Normalize,shelf::Paths::Collect};
        const auto failure=shelf::lens_organizer_paths(shelf::Span(existing),shelf::Span(incoming),
            1+2*sizeof(organizer::Item),&intake);
        if(batch.failed||failure==shelf::Batch::Runtime){error="runtime";return false;}
        if(batch.items.empty()&&failure!=shelf::Batch::Ok){
            error=failure==shelf::Batch::Missing?"target":"invalid";return false;
        }
        auto next=*collection;const auto change=organizer::AddItems(next,batch.items,PathKey);
        if(change==organizer::Change::Invalid||change==organizer::Change::Limit){error=change==organizer::Change::Limit?"limit":"invalid";return false;}
        bool ok=true;
        // The model copy contains only collection changes. Preserve live bounds
        // captured by Apply instead of replacing all concurrent window state.
        if(change==organizer::Change::Changed)
            ok=Apply([&](auto& value){organizer::Find(value,collectionId)->items=std::move(next.items);});
        if(ok&&failure!=shelf::Batch::Ok){error=failure==shelf::Batch::Missing?"target":"invalid";return false;}
        return ok;
    }
    // Bounds are stored as physical screen coordinates and logical client
    // dimensions. Prefer the nearest clear cell on the originating display.
    organizer::Bounds NextWindow(const std::string& source,bool inheritSize)const{
        const auto* parent=organizer::Host(state,source);
        const auto sourceHwnd=parent?Handle(parent->id):nullptr;
        const auto monitor=MonitorFromWindow(sourceHwnd,MONITOR_DEFAULTTOPRIMARY);
        MONITORINFO info{sizeof(info)};
        const auto previous=parent&&parent->bounds?*parent->bounds:organizer::Bounds{};
        UINT dpi=0,dy=0;
        if(monitor&&GetMonitorInfoW(monitor,&info)){
            if(FAILED(GetDpiForMonitor(monitor,MDT_EFFECTIVE_DPI,&dpi,&dy))||!dpi)dpi=96;
        }
        std::vector<RECT> used;
        for(const auto& pair:entries){
            RECT r{};const auto hwnd=pair.second->window.Handle();
            if(hwnd&&GetWindowRect(hwnd,&r))used.push_back(r);
        }
        RECT anchor{};
        if(sourceHwnd)GetWindowRect(sourceHwnd,&anchor);
        return shelf::lens_organizer_next_window(previous,inheritSize,info.rcWork,dpi,
            sourceHwnd!=nullptr,anchor,shelf::Span(used));
    }
    bool WindowEdit(organizer::WindowOperation op,const std::string& id,const std::string& title={},
                    std::string origin={}){
        using Op=organizer::WindowOperation;
        if(stopped||applying||exporting){error="runtime";return false;}
        const auto before=SelectedGlassScope();
        if(origin.empty()){
            const auto* shown=Shown();
            origin=shown?shown->id:organizer::DefaultCollectionId;
        }
        organizer::Bounds position{};
        if(op==Op::Create||op==Op::Detach)position=NextWindow(op==Op::Detach?id:origin,op==Op::Detach);
        auto result=organizer::Change::Invalid;
        const bool saved=Apply([&](auto& value){
            result=organizer::EditWindow(value,op,id,title,position,origin);
        },&result);
        if(saved){
            selectedHost=std::move(origin);
            if(before!=SelectedGlassScope()&&glassChanged)glassChanged();
        }
        return saved;
    }
    void Create(Entry& source){
        const auto id=CreateUuid();
        if(id.empty()){error="runtime";Publish(true);return;}
        const bool ok=WindowEdit(organizer::WindowOperation::Create,id,u8"新建收纳",source.id);
        Publish(!ok);
    }
    std::optional<std::wstring> WindowMessage(std::wstring_view raw){
        if(stopped)return {};
        const auto message=OrganizerUtf8(raw);
        std::string payload;
        shelf::Args args{message};args.text=&payload;
        const auto reply=shelf::Run(shelf::Action::Message,&state,nullptr,args);
        if(reply.status==organizer::Change::Unchanged)return {};
        if(reply.status!=organizer::Change::Changed){error="invalid";return State(true,false);}
        const auto op=static_cast<organizer::WindowOperation>(reply.count);
        if(op!=organizer::WindowOperation::Create)return State(true,WindowEdit(op,payload));
        const auto id=CreateUuid();if(id.empty()){error="runtime";return State(true,false);}
        return State(true,WindowEdit(op,id,payload));
    }
    std::optional<std::wstring> RenameFromPage(const ui::OrganizerRenamePageCommand& command){
        if(stopped)return {};
        if(applying)return State(true,false);
        const auto* host=Shown();
        const auto* tab=host?organizer::ActiveTab(state,host->id):nullptr;
        const auto title=organizer::SanitizeTitle(command.title);
        if(!tab||tab->id!=command.collectionId||!title){
            error="invalid";
            return State(true,false);
        }
        const bool saved=Apply([&](auto& next){
            organizer::Rename(*organizer::Find(next,command.collectionId),*title);
        });
        return State(true,saved);
    }
    bool Edit(shelf::Action action,const shelf::Args& args){
        auto result=organizer::Change::Invalid;
        return Apply([&](auto& next){result=shelf::Update(action,next,args).status;},&result);
    }
    bool SetWindow(std::string_view host,Setting setting,unsigned value=0,std::optional<organizer::Bounds> bounds={}){
        shelf::Args args{host,{},bounds,static_cast<std::size_t>(setting)};
        args.parameter=value;
        return Edit(shelf::Action::Setting,args);
    }
    std::optional<std::wstring> HandlePage(ui::PageCommand command){
        if(stopped||applying)return {};
        if(command==ui::PageCommand::Ready)return State();
        if(!organizer::Find(state,organizer::DefaultCollectionId))return {};
        if(command>=ui::PageCommand::OrganizerInstanceFirst&&command<=ui::PageCommand::OrganizerInstanceLast){
            shelf::Args args;
            args.index=static_cast<std::size_t>(static_cast<int>(command)-static_cast<int>(ui::PageCommand::OrganizerInstanceFirst));
            const auto reply=shelf::Run(shelf::Action::Instance,&state,nullptr,args);
            if(reply.status==organizer::Change::Changed){
                const auto hostId=state.collections[reply.count].id,tabId=state.collections[reply.dismiss].id;
                const auto* before=Shown();const bool hostChanged=!before||before->id!=hostId;
                selectedHost=hostId;
                if(reply.activate)Apply([&](auto& s){organizer::ActivateTab(s,hostId,tabId);});
                if(hostChanged&&glassChanged)glassChanged();
            }
            return State();
        }
        if(command==ui::PageCommand::OrganizerCollectNewOn||command==ui::PageCommand::OrganizerCollectNewOff){
            // Retired commands cannot bring back automatic or desktop groups.
            return State(true,false);
        }
        // The page's settings are those of one window: its host and its tabs.
        const auto* shownHost=Shown();const std::string shownId=shownHost?shownHost->id:std::string{};
        using C=ui::PageCommand;
        if(command>=C::OrganizerIconScaleFirst&&command<=C::OrganizerIconScaleLast)
            return State(true,SetWindow(shownId,Setting::Scale,static_cast<unsigned>(command)-static_cast<unsigned>(C::OrganizerIconScaleFirst)));
        if(command>=C::OrganizerIconSpacingFirst&&command<=C::OrganizerIconSpacingLast)
            return State(true,SetWindow(shownId,Setting::Spacing,static_cast<unsigned>(command)-static_cast<unsigned>(C::OrganizerIconSpacingFirst)));
        if(command==ui::PageCommand::OrganizerShowNamesOn||command==ui::PageCommand::OrganizerShowNamesOff){
            for(auto& entry:entries)entry.second->HideNameTip();
        }
        if(command==ui::PageCommand::OrganizerReset){
            const auto entry=entries.find(shownId);
            if(entry!=entries.end())entry->second->CancelDrag();
        }
        if(command==ui::PageCommand::OrganizerRename){
            const auto entry=entries.find(shownId);
            if(entry!=entries.end())entry->second->BeginEditor(TitleEditor);
            return State();
        }
        static constexpr std::array commands{C::OrganizerEnable,C::OrganizerDisable,C::OrganizerLiquidGlass,
            C::OrganizerFrostedGlass,C::OrganizerAcrylic,C::OrganizerMaterialNone,
            C::OrganizerShowNamesOn,C::OrganizerShowNamesOff,C::OrganizerReset};
        static_assert(commands.size()==static_cast<std::size_t>(Setting::Scale));
        const auto it=std::find(commands.begin(),commands.end(),command);
        if(it==commands.end())return {};
        return State(true,SetWindow(shownId,static_cast<Setting>(it-commands.begin())));
    }
    void Native(Entry& entry,WidgetAction action,const widget::Preferences& bounds){
        if(stopped||applying)return;
        if(action==WidgetAction::Settings){Select(entry.id);if(openSettings)openSettings();return;}
        if(!entry.Collection()||action==WidgetAction::Refresh)return;
        const auto request=materialSelection;
        if(action==WidgetAction::Liquid||action==WidgetAction::Frosted||action==WidgetAction::Transparent||action==WidgetAction::Acrylic){
            // The choice is applied through the page's command, to this window.
            Select(entry.id);
            const auto command=action==WidgetAction::Liquid?ui::PageCommand::OrganizerLiquidGlass:
                action==WidgetAction::Frosted?ui::PageCommand::OrganizerFrostedGlass:action==WidgetAction::Acrylic?ui::PageCommand::OrganizerAcrylic:ui::PageCommand::OrganizerMaterialNone;
            if(request)request(command,entry.window.Handle());
            else if(const auto reply=HandlePage(command);reply&&notify)notify(*reply,!error.empty());
            return;
        }
        if(action==WidgetAction::Close){Close(entry);return;}
        if(action==WidgetAction::Reset){entry.CancelDrag();entry.FinishTitle(false);entry.CloseSearch();entry.view.temporaryExpanded=false;}
        const auto* host=entry.Host();if(!host)return;
        switch(action){
        case WidgetAction::Lock:Publish(!SetWindow(entry.id,Setting::Lock));break;
        case WidgetAction::Bounds:Publish(!SetWindow(entry.id,Setting::Bounds,0,Stored(*host,entry,bounds)));break;
        case WidgetAction::Reset:Publish(!SetWindow(entry.id,Setting::ResetVisible));break;
        default:break;
        }
    }
    Entry* MergeTargetAt(const Entry& source,POINT screen){
        for(auto& [key,entry]:entries)if(entry.get()!=&source&&entry->HeaderContains(screen))return entry.get();
        return nullptr;
    }
    void HighlightMerge(const Entry& source,POINT screen){
        const auto* target=MergeTargetAt(source,screen);
        for(auto& [key,entry]:entries){
            const bool on=entry.get()==target;
            if(entry->view.mergeTarget!=on){entry->view.mergeTarget=on;entry->window.Paint();}
        }
    }
    void EndMergeHighlight(){
        for(auto& [key,entry]:entries)if(entry->view.mergeTarget){entry->view.mergeTarget=false;entry->window.Paint();}
    }
    // Runs from the target window's queue so the source window is never
    // destroyed while its own message handler is still on the stack.
    void RequestMerge(std::string source,std::string target,bool tabOnly){
        const auto hwnd=Handle(target);
        pendingMerge=PendingMerge{std::move(source),std::move(target),tabOnly};
        if(!hwnd||!PostMessageW(hwnd,WM_COMMAND,MergeCommand,0))pendingMerge.reset();
    }
    void FinishMerge(){
        if(!pendingMerge||stopped||applying)return;
        const auto merge=*pendingMerge;pendingMerge.reset();
        Publish(!Edit(shelf::Action::MergeDrop,{merge.source,merge.target,{},merge.tabOnly}));
    }
    void MoveTab(const std::string& hostId,const std::string& tabId,std::size_t slot){
        const auto oldHost=hostId;
        std::string rekey;
        shelf::Args args{tabId,{},{},slot};args.text=&rekey;
        auto result=organizer::Change::Invalid;
        const bool ok=Apply([&](auto& value){
            result=shelf::Update(shelf::Action::MoveSlot,value,args).status;
            if(rekey.empty())return;
            auto node=entries.extract(oldHost);
            if(node.empty())return;
            node.key()=rekey;node.mapped()->id=rekey;entries.insert(std::move(node));
        },&result);
        Publish(!ok);
    }
    void Detach(Entry& entry,const std::string& tabId,POINT cursor){
        const auto size=entry.window.Bounds();
        shelf::Args args{tabId,{},organizer::Bounds{cursor.x,cursor.y,size.width,size.height}};
        args.parameter=GetDpiForWindow(entry.window.Handle());
        Publish(!Edit(shelf::Action::DetachDrop,args));
    }
    // Desktop close means hide this group only. Destructive collection
    // management is an explicit, confirmed action on the settings page.
    void Close(Entry& entry,bool = false){
        if(stopped||applying||!entry.Host())return;
        const auto id=entry.id;
        entry.CancelDrag();entry.FinishTitle(false);entry.CloseSearch();
        Publish(!Edit(shelf::Action::CloseWindow,{id}));
    }
    void Shutdown(){if(stopped)return;stopped=true;desktopSource.Stop();pendingMerge.reset();for(auto& pair:entries)pair.second->Stop();entries.clear();retired.clear();if(ownsShellContextMenuHost)StopOrganizerShellContextMenuHost();}
    HINSTANCE instance;std::string path,error;Notify notify;std::function<void()> openSettings;OpenTarget open;DragTargets drag;ShellContextMenu shellContextMenu;MaterialSelectionHandler materialSelection;
    LocalSettingsFileStore localFiles;organizer::Store store;organizer::LoadedState loaded;organizer::State state;
    std::map<std::string,std::unique_ptr<Entry>> entries;bool stopped=false,applying=false,ownsShellContextMenuHost=false;
    bool exporting=false;std::optional<std::string> exportDropCollection;
    std::vector<std::unique_ptr<Entry>> retired;
    struct PendingMerge{std::string source,target;bool tabOnly=false;};
    std::optional<PendingMerge> pendingMerge;
    // Outside the window, anything but a program window or another organizer
    // keeps the drag here with "移除"; the first point past the edge is often
    // over the clock or the window's own clear margin, not the wallpaper.
    std::function<bool(POINT)> overDesktop=[](POINT screen){return !OverProgram(screen);};
    // The window the settings page shows; empty for the first.
    std::string selectedHost;
    bool glassSlotsAssigned=false;
    std::function<void(uint32_t)> glassInherit;
    std::function<void()> glassChanged;
    DesktopOrganizerSource desktopSource;
};
OrganizerSession::OrganizerSession(HINSTANCE instance,std::string path,Notify notify,std::function<void()> settings,
    settings::IFileStore* files,OpenTarget open,DragTargets drag,bool automaticDesktop,std::vector<std::wstring> desktopRoots,ShellContextMenu shellContextMenu):
    impl_(std::make_unique<Impl>(instance,std::move(path),std::move(notify),std::move(settings),files,std::move(open),std::move(drag),automaticDesktop,std::move(desktopRoots),std::move(shellContextMenu))){}
OrganizerSession::~OrganizerSession()=default;
bool OrganizerSession::Restore(){return impl_->Restore();}
void OrganizerSession::SetMaterialSelectionHandler(MaterialSelectionHandler handler){impl_->materialSelection=std::move(handler);}
void OrganizerSession::SetGlassHandlers(std::function<void(uint32_t)> inherit,std::function<void()> changed){
    impl_->glassInherit=std::move(inherit);impl_->glassChanged=std::move(changed);
}
uint32_t OrganizerSession::SelectedGlassScope()const{return impl_->SelectedGlassScope();}
std::optional<std::wstring> OrganizerSession::HandlePage(ui::PageCommand c){return impl_->HandlePage(c);}
std::optional<std::wstring> OrganizerSession::HandleWindowMessage(std::wstring_view message){
    return impl_->WindowMessage(message);
}
std::optional<std::wstring> OrganizerSession::RenameFromPage(const ui::OrganizerRenamePageCommand& command){
    return impl_->RenameFromPage(command);
}
std::wstring OrganizerSession::State()const{return impl_->State();}
void OrganizerSession::Shutdown(){impl_->Shutdown();}
bool OrganizerSession::Running()const{return impl_->Running();}
HWND OrganizerSession::Handle()const{
    const auto* first=organizer::FirstWindow(impl_->state);
    return first?Handle(first->id):nullptr;
}
HWND OrganizerSession::Handle(std::string_view id)const{return impl_->Handle(id);}
bool OrganizerSession::AddPaths(const std::vector<std::string>& paths){
    const auto* host=impl_->Shown();
    const auto* tab=host?organizer::ActiveTab(impl_->state,host->id):nullptr;
    return tab&&AddPaths(tab->id,paths);
}
bool OrganizerSession::AddPaths(std::string_view id,const std::vector<std::string>& paths){return impl_->AddPaths(id,paths);}
const organizer::State& OrganizerSession::Snapshot()const{return impl_->state;}
void OrganizerSession::SynchronizeDesktop(organizer::DesktopSnapshot){/* Manual categories never import desktop changes. */}
void OrganizerSession::DropHoverForTest(std::string_view id,POINT client,bool active){
    const auto found=impl_->entries.find(std::string(id));if(found==impl_->entries.end())return;
    found->second->DropFeedback({active?OrganizerDropFeedback::Phase::Over:OrganizerDropFeedback::Phase::Leave,
        client,active?1u:0u,active});
}
bool OrganizerSession::MergeAtCursorForTest(std::string_view id){
    const auto found=impl_->entries.find(std::string(id));if(found==impl_->entries.end())return false;
    POINT cursor{};GetCursorPos(&cursor);
    const auto* target=impl_->MergeTargetAt(*found->second,cursor);if(!target)return false;
    impl_->RequestMerge(found->first,target->id,false);return impl_->pendingMerge.has_value();
}
void OrganizerSession::SetDesktopProbeForTest(std::function<bool(POINT)> probe){if(probe)impl_->overDesktop=std::move(probe);}
}
