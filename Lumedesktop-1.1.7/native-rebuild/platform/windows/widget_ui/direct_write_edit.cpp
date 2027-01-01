#include "direct_write_edit.h"
#include "LumeWidgetMenu.h"
#include <cstddef>

namespace lume::platform::windows::direct_write_edit {
namespace {
// The menu implementation owns C++ strings only during the modal call.
// The Rust procedure keeps its state alive if the call destroys the EDIT.
struct Item { const wchar_t* label; UINT command; bool enabled; };
using ShowMenu=UINT (*)(HWND,POINT,const Item*,size_t);
extern "C" bool lens_dwrite_edit(HWND,ShowMenu);
UINT Show(HWND owner,POINT position,const Item* items,size_t count) noexcept {
    try {
        std::vector<LumeWidgetMenu::Action> actions;
        actions.reserve(count);
        for(size_t i=0;i<count;++i)actions.push_back({items[i].label,items[i].command,items[i].enabled});
        return LumeWidgetMenu::ShowItems(owner,position,actions);
    }catch(...){return 0;}
}
}
bool Attach(HWND control){return lens_dwrite_edit(control,Show);}
}
