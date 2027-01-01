#include "platform/windows/widget_ui/StdAfx.h"
#include "platform/windows/widget_ui/ui_font.h"
#include <iostream>
#include <filesystem>

// Reproduce a Windows 10 machine without the Windows 11 variable family,
// without installing/removing fonts or changing the user's Windows settings.
namespace Gdiplus {
class MissingVariableFamily : public FontFamily {
public:
    explicit MissingVariableFamily(const WCHAR* name)
        : FontFamily(wcscmp(name, L"Segoe UI Variable Text") == 0
            ? L"Lume deliberately missing font 96342" : name) {}
};
}
#define FontFamily MissingVariableFamily
#include "platform/windows/widget_ui/LumeWidgetMenu.cpp"
#undef FontFamily

// Inspect the Rust model directly for the off-screen raster and navigation assertions.
namespace {
enum class MenuKind {
    Root, Size, Position, Material, CalendarTheme, OrganizerDisplay, TimeStyle,
    SpectrumStyle, WeatherStyle, WeatherProvince, WeatherCity, WeatherDistrict,
    PerformanceStyle, PanelStyle
};
struct Row {
    Text label;
    UINT command;
    MenuKind submenu;
    int icon;
    bool separator, checked, enabled;
};
struct MenuView {
    const Row* items;
    std::size_t count;
    double scale;
    MenuKind kind;
    int width, rowHeight, offset, visible, hover;
    bool compact;
};
struct Session {
    MenuView view;
    const Node* node;
    POINT origin;
    int height, pressed;
    UINT result;
    bool done, keepFocus, childOpen, parentArmed;
};
enum class EventKind {
    Move, Leave, OpenTimer, ParentTimer, CloseTimer, Wheel, LeftDown, RightDown,
    Release, Key, Cancel, CaptureLost, ChildDone
};
struct Event {
    EventKind kind;
    int param=0;
    POINT point{}, parentPoint{};
    RECT client{}, parentRect{};
    const MenuView* parent=nullptr;
};
struct Effects {
    const Node* child;
    POINT origin;
    int openMs, closeMs, parentMs;
    bool repaint, parentMove, closeParent, unhandled;
};
static_assert(sizeof(SurfaceMotion)==40 && sizeof(Row)==32 && sizeof(MenuView)==56);
static_assert(sizeof(Session)==88 && sizeof(Event)==64 && sizeof(Effects)==32);
extern "C" {
Session lens_menu_init(const Node*, UINT, POINT, RECT, LONG, bool) noexcept;
Effects lens_menu_event(Session*, const Event*) noexcept;
RECT lens_menu_item(const MenuView*, int) noexcept;
int lens_menu_hit(const MenuView*, LONG, LONG) noexcept;
}
struct MenuState {
    HWND window=nullptr;
    SurfaceMotion motion;
    Session session{};
};
int Scale(const MenuState* state,int dip) {
    return static_cast<int>(std::lround(dip*state->session.view.scale));
}

}


int main(int argc,char** argv) {
    Gdiplus::GdiplusStartupInput input;
    ULONG_PTR token = 0;
    if (Gdiplus::GdiplusStartup(&token, &input, nullptr) != Gdiplus::Ok) return 1;
    int failures = 0;
    for (const double scale : {1.0, 1.25, 1.5, 2.0}) {
        for (const auto kind : {MenuKind::Root, MenuKind::Size, MenuKind::Position,
                MenuKind::Material, MenuKind::CalendarTheme, MenuKind::TimeStyle}) {
            const auto source = kind==MenuKind::CalendarTheme ? Source::Actions :
                kind==MenuKind::Size || kind==MenuKind::Position ? Source::Spectrum : Source::Clock;
            Options options(source);
            options.calendar = source==Source::Actions;
            auto tree = BuildMenu(options);
            if (!tree) return 2;
            const auto dpi = static_cast<UINT>(scale*96);
            constexpr RECT work{0,0,5000,5000};
            MenuState state;
            state.session = lens_menu_init(tree.get(),dpi,{},work,0,false);
            auto& view = state.session.view;
            if (kind!=MenuKind::Root) {
                int index = 0;
                while (index < static_cast<int>(view.count) && view.items[index].submenu != kind) ++index;
                if (index == static_cast<int>(view.count)) return 2;
                view.hover = index;
                const Event open{EventKind::Key,VK_RIGHT};
                const auto child = lens_menu_event(&state.session,&open).child;
                if (!child) return 2;
                state.session = lens_menu_init(child,dpi,{},work,0,false);
            }
            if (view.kind != kind || !view.count || static_cast<int>(view.count) != view.visible) return 2;
            state.window = CreateWindowExW(0, L"STATIC", L"font-test", WS_POPUP,
                0, 0, view.width, state.session.height, nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
            HDC dc = CreateCompatibleDC(nullptr);
            BITMAPINFO info{};
            info.bmiHeader = {sizeof(BITMAPINFOHEADER), view.width, -state.session.height, 1, 32, BI_RGB};
            void* bits = nullptr;
            HBITMAP bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &bits, nullptr, 0);
            if (!state.window || !dc || !bitmap) return 2;
            const auto previous = SelectObject(dc, bitmap);
            DrawMenu(state.window, dc, &view, &state.motion, static_cast<float>(view.scale));
            GdiFlush();
            if(argc==2){
                const auto output=std::filesystem::path(argv[1]);std::filesystem::create_directories(output);
                Gdiplus::Bitmap preview(view.width,state.session.height,view.width*4,PixelFormat32bppRGB,static_cast<BYTE*>(bits));
                const CLSID bmpEncoder{0x557cf400,0x1a04,0x11d3,{0x9a,0x73,0x00,0x00,0xf8,0x1e,0xf3,0x2e}};
                const auto path=output/("menu-"+std::to_string(static_cast<int>(kind))+"-"+std::to_string(static_cast<int>(scale*96))+".bmp");
                if(preview.Save(path.c_str(),&bmpEncoder)!=Gdiplus::Ok)++failures;
            }
            for (int row = 0; row < view.visible; ++row) {
                if(view.items[row].separator)continue;
                const auto rect = lens_menu_item(&view, row);
                unsigned ink = 0;
                for (int y = rect.top; y < rect.bottom; ++y)
                    for (int x = Scale(&state, 47); x < view.width - Scale(&state, 23); ++x) {
                        const auto pixel = static_cast<const DWORD*>(bits)[y * view.width + x];
                        if ((pixel & 255) != ((pixel >> 8) & 255) || (pixel & 255) != ((pixel >> 16) & 255)) {
                            std::cerr << "FAIL colored text fringe\n";
                            ++failures;
                            break;
                        }
                        if ((pixel & 255) < 160 && ((pixel >> 8) & 255) < 160 && ((pixel >> 16) & 255) < 160) ++ink;
                    }
                if (ink < 20) {
                    std::cerr << "FAIL menu label ink: scale=" << scale << " row=" << row << '\n';
                    ++failures;
                }
            }
            SelectObject(dc, previous);
            DeleteObject(bitmap);
            DeleteDC(dc);
            DestroyWindow(state.window);
        }
    }
    {
        MenuState state;
        using Icon = LumeWidgetMenu::PanelIcon;
        const Entry entries[] = {
            {Borrow(L"禁用"),9,Icon::None,false}, {Borrow(L""),0,Icon::None,true},
            {Borrow(L"复制"),2,Icon::None,true}, {Borrow(L"关闭"),3,Icon::None,true}
        };
        Options options(Source::Items);
        options.entries = {entries,4};
        auto tree = BuildMenu(options);
        if (!tree) return 2;
        state.session = lens_menu_init(tree.get(),96,{},{0,0,1920,1080},0,false);
        if (lens_menu_hit(&state.session.view, 50, 20) != -1) ++failures;
        const Event down{EventKind::Key,VK_DOWN}, enter{EventKind::Key,VK_RETURN};
        lens_menu_event(&state.session,&down);
        if (state.session.view.hover != 2) ++failures;
        lens_menu_event(&state.session,&enter);
        if (!state.session.done || state.session.result != 2) ++failures;

        // A keep-focus menu forwards owner key messages to the production
        // Rust window, without synthesizing input or foreground activation.
        auto owner = CreateWindowExW(0, L"EDIT", L"menu-keys", WS_POPUP,
            0, 0, 250, 180, nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
        if (!owner) return 2;
        const auto timer=SetTimer(nullptr,0,3000,[](HWND,UINT,UINT_PTR id,DWORD){
            KillTimer(nullptr,id);
            PostQuitMessage(1);
        });
        if (!timer || !PostMessageW(owner,WM_KEYDOWN,VK_DOWN,0) ||
            !PostMessageW(owner,WM_KEYDOWN,VK_RETURN,0)) return 2;
        const auto result=ShowMenu(owner,{0,0},options);
        KillTimer(nullptr,timer);
        if (result!=2) ++failures;
        DestroyWindow(owner);
    }
    Gdiplus::GdiplusShutdown(token);
    if (failures) return 1;
    std::cout << "PASS root and all five submenu families at 96/120/144/192 DPI\n";
    return 0;
}
