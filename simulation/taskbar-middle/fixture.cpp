// Pure decision tests. No hook, real taskbar, application input or WM_CLOSE.
#include "platform/windows/taskbar_middle_close.cpp"
#include <cassert>
#include <cstdio>
using namespace lume::platform::windows::taskbar_middle;
int main(){
    HWND a=reinterpret_cast<HWND>(static_cast<UINT_PTR>(0x404b6));
    HWND b=reinterpret_cast<HWND>(static_cast<UINT_PTR>(0x4052d));
    HWND bar=reinterpret_cast<HWND>(static_cast<UINT_PTR>(98));
    assert(HandleOf(L"Window: 0x404b6")==a);
    assert(!HandleOf(L"Window: 0x404b6other"));
    assert(!HandleOf(L"Window: 0x0"));
    assert(!HandleOf(L"Window: 0x123456789abba1412"));
    assert(!HandleOf(L"Taskbar.Tray"));
    assert(SingleLabel(L"Edge - 1 running window pinned")==L"Edge");
    assert(SingleLabel(L"Notepad - 1 running window")==L"Notepad");
    assert(SingleLabel(L"资源管理器 - 1 个正在运行的窗口，已固定")==L"资源管理器");
    assert(SingleLabel(L"测试 - 1 个运行中的窗口")==L"测试");
    assert(SingleLabel(L"控制台 - 1 個執行中的視窗 已釘選")==L"控制台");
    assert(SingleLabel(L"Some application - pinned").empty());
    assert(SingleLabel(L"Test - 11 running windows").empty());
    assert(SingleLabel(L"Test - 2 running windows").empty());
    assert(SingleLabel(L"Test - 1 running window pinned invalid").empty());
    assert(SingleLabel(L"Edge").empty());
    const AppWindow other={b,200,L"Other",L""};
    const AppWindow edge={a,100,L"MSEdge",L""};
    const AppWindow edge2={b,200,L"MSEdge",L""};
    assert(SingleApp({edge,other},L"MSEdge",L"Edge").window==a);
    assert(!SingleApp({edge,edge2},L"MSEdge",L"Edge").window);
    assert(!SingleApp({other},L"MSEdge",L"Edge").window);
    assert(!SingleApp({edge},L"MSEdge",L"").window);
    assert(!SingleApp({edge},L"",L"Edge").window);
    const AppWindow test={a,42,L"",L"C:\\Apps\\Demo.exe"};
    assert(AppMatches(test,L"C:\\Apps\\Demo.exe",L"Demo"));
    assert(!AppMatches(test,L"C:\\Other\\Demo.exe",L"Demo"));
    assert(!AppMatches(test,L"Demo",L"Notepad"));
    RECT bounds{-640,750,-590,800};
    assert(Click({-618,773},{-619,774},bounds,50,false,4,4));
    assert(!Click({-618,773},{-619,774},bounds,651,false,4,4));
    assert(!Click({-618,773},{-619,774},bounds,55,true,4,4));
    assert(!Click({-618,773},{-603,774},bounds,35,false,4,4));
    assert(!Click({-591,773},{-589,774},bounds,35,false,4,4));
    const Target first{a,100,bar,bounds,L"Appid: MSEdge"};
    Target second=first;
    assert(first.SameAs(second));
    second.window=b;assert(!first.SameAs(second));second=first;
    second.pid=200;assert(!first.SameAs(second));second=first;
    second.id=L"Appid: Other";assert(!first.SameAs(second));second=first;
    second.bounds.left++;assert(!first.SameAs(second));second=first;
    second.bar=b;assert(!first.SameAs(second));
    std::puts("PASS: middle click target identity, localized single window, groups, pins, bounds, modifiers, long press, stale handles and app identity.");
}
