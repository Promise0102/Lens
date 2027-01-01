#include "StdAfx.h"
#include "platform/windows/widget_ui/window_layer_policy.h"
#include "platform/windows/widget_ui/surface_motion.h"
#include "LumeWidgetMenu.h"
#include "platform/windows/widget_ui/widget_draw.h"
#include "platform/windows/widget_ui/windows_theme.h"
#include "resource.h"
#include <memory>

namespace {
using lume::platform::windows::SurfaceMotion;
namespace draw = lume::platform::windows::widget_draw;
using Text = draw::Text;
// The host borrows caller labels only while constructing the Rust-owned tree.
enum class Source {
    Clock, Actions, Weather, Performance, Panel, Spectrum, Radial, Organizer,
    OrganizerSystem, Items, Notes, Dock, Island, DockItem, LaunchpadAdd,
    LaunchpadCollection, LaunchpadKind, Screenshot, Today
};
struct Utf8 { const char* data; std::size_t count; };
template<class T> struct Span { const T* data; std::size_t count; };
struct Entry { Text label; UINT command; LumeWidgetMenu::PanelIcon icon; bool enabled; };
struct Group { Text title; UINT first, selected; Span<Text> labels; };
struct Options {
    Text create{}, title{};
    Utf8 city{};
    Span<Entry> entries{};
    Span<Text> styles{};
    Span<Group> groups{};
    Source source;
    int style=0, x=0, y=0, percent=100, clockMaterial=-1;
    bool locked=false, frosted=false, none=false, acrylicAvailable=false, acrylic=false;
    bool solid=false, supportsNone=false, calendar=false, material=false;
    bool refresh=false, createOrganizer=false, collapsed=false, list=false, compact=false;
    bool pinned=false, removable=false, inCollection=false, dockActions=false;
    bool running=false, startPinned=false, reveal=false, editCountdown=false, item=false, writable=false;

    explicit Options(Source kind, bool frost=false, bool empty=false, bool available=false, bool selected=false)
        :source(kind),frosted(frost),none(empty),acrylicAvailable(available),acrylic(selected){}
};
struct Node;
struct MenuView;
static_assert(sizeof(Options)==144 && sizeof(Entry)==32 && sizeof(Group)==40);
static_assert(sizeof(SurfaceMotion)==40);
static_assert(IDM_LUME_WIDGET_SIZE_FIRST==4082 && IDM_LUME_WIDGET_SIZE_LAST==4107 &&
    IDM_LUME_WIDGET_LOCK==4109 && IDM_CLOSESKIN==4000 && IDM_LUME_WIDGET_POSITION==4111 &&
    IDM_LUME_WIDGET_CENTER==4110 && IDM_LUME_WIDGET_CENTER_HORIZONTAL==4112);
static_assert(LumeWidgetMenu::CreateCommand==1460 && LumeWidgetMenu::AcrylicCommand==1461 &&
    LumeWidgetMenu::WeatherLocationCommandFirst==30000 && LumeWidgetMenu::PanelActionCommand==1500 &&
    LumeWidgetMenu::PanelStyleCommand==1480 && LumeWidgetMenu::CalendarSquareCommand==1470 &&
    LumeWidgetMenu::WeatherStyleCommand==1440 && LumeWidgetMenu::PerformanceStyleCommand==1450);

extern "C" {
Node* lens_menu_new(const Options*, int (*)(Text, Text) noexcept) noexcept;
void lens_menu_free(Node*) noexcept;
Utf8 lens_menu_weather_id(UINT) noexcept;
UINT lens_menu_show(HWND,POINT,const Node*,bool,void (*)(HWND,HWND,bool) noexcept,
                    void (*)(HWND,HDC,const MenuView*,const SurfaceMotion*,float) noexcept) noexcept;
void lens_menu_draw(const draw::Canvas*, const MenuView*, const SurfaceMotion*,
                    const lume::platform::windows::WindowsThemeColors*,LONG,LONG) noexcept;
}
int CompareLocation(Text a, Text b) noexcept {
    return CompareStringEx(L"zh-CN",0,a.data,static_cast<int>(a.len),b.data,static_cast<int>(b.len),nullptr,nullptr,0);
}
using MenuTree=std::unique_ptr<Node,decltype(&lens_menu_free)>;
MenuTree BuildMenu(const Options& options) {
    return MenuTree(lens_menu_new(&options,CompareLocation),lens_menu_free);
}
void RegisterMenu(HWND window,HWND owner,bool application) noexcept {
    using namespace lume::platform::windows::window_layer;
    Register(window,application?Kind::ExplicitTool:Kind::Popup,owner);
}

// Keep the GDI+ wrapper and widget_draw command sink at the graphics ABI.
// The Rust popup owns the window, timers, motion, capture and nested loop.
void DrawMenu(HWND window,HDC hdc,const MenuView* view,const SurfaceMotion* motion,float scale) noexcept {
    RECT client{};
    if (!hdc||!GetClientRect(window,&client)||client.right<=0||client.bottom<=0) return;
    Gdiplus::Bitmap buffer(client.right, client.bottom, PixelFormat32bppPARGB);
    Gdiplus::Graphics graphics(&buffer);
    graphics.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
    graphics.ScaleTransform(scale,scale);
    const auto theme = lume::platform::windows::WindowsTheme();
    const draw::Canvas canvas(graphics);
    lens_menu_draw(&canvas,view,motion,&theme,client.right,client.bottom);
    Gdiplus::Graphics target(hdc);
    target.SetPageUnit(Gdiplus::UnitPixel);
    target.SetInterpolationMode(Gdiplus::InterpolationModeNearestNeighbor);
    target.SetPixelOffsetMode(Gdiplus::PixelOffsetModeHalf);
    target.DrawImage(&buffer, Gdiplus::Rect(0, 0, client.right, client.bottom),
        0, 0, client.right, client.bottom, Gdiplus::UnitPixel);
}

UINT ShowMenu(HWND owner, POINT position, const Options& options,
              LumeWidgetMenu::Scope scope=LumeWidgetMenu::Scope::Desktop) {
    const auto tree=BuildMenu(options);
    return tree ? lens_menu_show(owner,position,tree.get(),scope==LumeWidgetMenu::Scope::Application,
        RegisterMenu,DrawMenu) : 0;
}

Text Borrow(const wchar_t* label) {
    return {label,label?std::wcslen(label):0};
}
std::vector<Text> Borrow(const std::vector<std::wstring>& labels) {
    std::vector<Text> result;
    result.reserve(labels.size());
    for (const auto& label:labels) result.push_back(draw::Wide(label));
    return result;
}
}

UINT LumeWidgetMenu::Show(HWND owner, POINT position, int x, int y,
    int scalePercent, bool locked, int timeStyle, int material, bool acrylicAvailable) {
    Options options(Source::Clock);
    options.x=x;
    options.y=y;
    options.percent=scalePercent;
    options.locked=locked;
    options.style=timeStyle;
    options.clockMaterial=material;
    options.acrylicAvailable=acrylicAvailable;
    return ShowMenu(owner,position,options);
}

UINT LumeWidgetMenu::ShowActions(HWND owner, POINT position, bool canRefresh,
    bool canCreate, bool compact, bool list, bool frosted, bool canMaterial,
    bool locked, bool canCalendarTheme, int calendarTheme, bool solid, const wchar_t* createLabel, bool none, bool supportsNone, bool acrylicAvailable, bool acrylic) {
    Options options(Source::Actions,frosted,none,acrylicAvailable,acrylic);
    options.create=Borrow(createLabel);
    options.refresh=canRefresh;
    options.createOrganizer=canCreate;
    options.collapsed=compact;
    options.list=list;
    options.material=canMaterial;
    options.locked=locked;
    options.calendar=canCalendarTheme;
    options.style=calendarTheme;
    options.solid=solid;
    options.supportsNone=supportsNone;
    return ShowMenu(owner,position,options);
}

UINT LumeWidgetMenu::ShowWeather(HWND owner, POINT position, int style, bool frosted, bool locked, const wchar_t* createLabel, bool none, bool acrylicAvailable, bool acrylic, const std::string& city) {
    Options options(Source::Weather,frosted,none,acrylicAvailable,acrylic);
    options.create=Borrow(createLabel);
    options.style=style;
    options.locked=locked;
    options.city={city.data(),city.size()};
    return ShowMenu(owner,position,options);
}

std::optional<std::string> LumeWidgetMenu::WeatherLocationFromCommand(UINT command) {
    const auto id=lens_menu_weather_id(command);
    if (!id.data) return std::nullopt;
    return std::string(id.data,id.count);
}

UINT LumeWidgetMenu::ShowPerformance(HWND owner, POINT position, int style, bool frosted, bool locked, const wchar_t* createLabel, bool none, bool acrylicAvailable, bool acrylic) {
    Options options(Source::Performance,frosted,none,acrylicAvailable,acrylic);
    options.create=Borrow(createLabel);
    options.style=style;
    options.locked=locked;
    return ShowMenu(owner,position,options);
}

UINT LumeWidgetMenu::ShowPanel(HWND owner, POINT position, const std::vector<PanelEntry>& actions, const wchar_t* styleTitle,
    const std::vector<std::wstring>& styles, int style, bool frosted, bool locked, const wchar_t* createLabel, bool none, bool acrylicAvailable, bool acrylic) {
    Options options(Source::Panel,frosted,none,acrylicAvailable,acrylic);
    options.create=Borrow(createLabel);
    options.style=style;
    options.locked=locked;
    options.title=Borrow(styleTitle);
    std::vector<Entry> entries;
    entries.reserve(actions.size());
    for (const auto& action:actions)
        entries.push_back({draw::Wide(action.label),0,action.icon,true});
    const auto labels=Borrow(styles);
    options.entries={entries.data(),entries.size()};
    options.styles={labels.data(),labels.size()};
    return ShowMenu(owner,position,options);
}

UINT LumeWidgetMenu::ShowSpectrum(HWND owner, POINT position, int style, int scalePercent, bool locked, int x, int y, const wchar_t* createLabel) {
    Options options(Source::Spectrum);
    options.create=Borrow(createLabel);
    options.style=style;
    options.locked=locked;
    options.x=x;
    options.y=y;
    options.percent=scalePercent;
    return ShowMenu(owner,position,options);
}

UINT LumeWidgetMenu::ShowRadial(HWND owner, POINT position, bool frosted, bool none, bool acrylicAvailable, bool acrylic) {
    return ShowMenu(owner,position,Options(Source::Radial,frosted,none,acrylicAvailable,acrylic));
}

UINT LumeWidgetMenu::ShowOrganizer(HWND owner,POINT position,bool collapsed,bool list,bool frosted,bool locked,bool none, bool acrylicAvailable, bool acrylic) {
    Options options(Source::Organizer,frosted,none,acrylicAvailable,acrylic);
    options.collapsed=collapsed;
    options.list=list;
    options.locked=locked;
    return ShowMenu(owner,position,options);
}

UINT LumeWidgetMenu::ShowOrganizerSystemItem(HWND owner, POINT position) {
    return ShowMenu(owner,position,Options(Source::OrganizerSystem));
}

UINT LumeWidgetMenu::ShowItems(HWND owner, POINT position, const std::vector<Action>& actions, bool compact, Scope scope) {
    Options options(Source::Items);
    std::vector<Entry> entries;
    entries.reserve(actions.size());
    for (const auto& action:actions)
        entries.push_back({draw::Wide(action.label),action.command,PanelIcon::None,action.enabled});
    options.entries={entries.data(),entries.size()};
    options.compact=compact;
    return ShowMenu(owner,position,options,scope);
}

UINT LumeWidgetMenu::ShowNotes(HWND owner, POINT position, bool frosted, bool locked, bool acrylic) {
    Options options(Source::Notes,frosted,false,false,acrylic);
    options.locked=locked;
    return ShowMenu(owner,position,options);
}

UINT LumeWidgetMenu::ShowDock(HWND owner, POINT position, bool frosted, bool none, bool startPinned, bool acrylicAvailable, bool acrylic) {
    Options options(Source::Dock,frosted,none,acrylicAvailable,acrylic);
    options.startPinned=startPinned;
    return ShowMenu(owner,position,options);
}

UINT LumeWidgetMenu::ShowIsland(HWND owner, POINT position, bool frosted, bool none, bool editCountdown,
                                bool acrylicAvailable, bool acrylic, const std::vector<StyleChoices>& styles) {
    Options options(Source::Island,frosted,none,acrylicAvailable,acrylic);
    options.editCountdown=editCountdown;
    std::vector<std::vector<Text>> labels;
    std::vector<Group> groups;
    labels.reserve(styles.size());
    groups.reserve(styles.size());
    for (const auto& style:styles) {
        const auto& rows=labels.emplace_back(Borrow(style.labels));
        groups.push_back({draw::Wide(style.title),style.firstCommand,style.selected,{rows.data(),rows.size()}});
    }
    options.groups={groups.data(),groups.size()};
    return ShowMenu(owner,position,options);
}

UINT LumeWidgetMenu::ShowDockItem(HWND owner, POINT position, bool pinned, bool removable,
                                  bool inCollection, bool dockActions, bool frosted, bool none, bool runningItem, bool startPinned, bool acrylicAvailable, bool acrylic,
                                  bool canReveal) {
    Options options(Source::DockItem,frosted,none,acrylicAvailable,acrylic);
    options.pinned=pinned;
    options.removable=removable;
    options.inCollection=inCollection;
    options.dockActions=dockActions;
    options.running=runningItem;
    options.startPinned=startPinned;
    options.reveal=canReveal;
    return ShowMenu(owner,position,options);
}

UINT LumeWidgetMenu::ShowLaunchpadAdd(HWND owner, POINT position) {
    return ShowMenu(owner,position,Options(Source::LaunchpadAdd));
}

UINT LumeWidgetMenu::ShowLaunchpadCollection(HWND owner, POINT position, bool dockActions, bool pinned) {
    Options options(Source::LaunchpadCollection);
    options.dockActions=dockActions;
    options.pinned=pinned;
    return ShowMenu(owner,position,options);
}

UINT LumeWidgetMenu::ShowLaunchpadAddKind(HWND owner, POINT position) {
    return ShowMenu(owner,position,Options(Source::LaunchpadKind));
}

UINT LumeWidgetMenu::ShowScreenshotPin(HWND owner, POINT position) {
    return ShowMenu(owner,position,Options(Source::Screenshot));
}

UINT LumeWidgetMenu::ShowTodayTodo(HWND owner,POINT position,bool item,bool writable,bool,bool frosted,bool locked,bool solid,bool none, bool acrylicAvailable, bool acrylic) {
    Options options(Source::Today,frosted,none,acrylicAvailable,acrylic);
    options.item=item;
    options.writable=writable;
    options.locked=locked;
    options.solid=solid;
    return ShowMenu(owner,position,options);
}
