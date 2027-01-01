#include "LumeWidgetColorPicker.h"
#include "LumeWidgetPositionEditor.h"
#include "direct_write_edit.h"
#include "window_layer_policy.h"

namespace {
using Attach = bool (*)(HWND);
using RegisterWindow = void (*)(HWND, HWND);
static_assert(sizeof(LumeWidgetColor)==4);
extern "C" bool lens_widget_color_show(HWND,LumeWidgetColor*,COLORREF,RegisterWindow,Attach);
extern "C" bool lens_widget_position_show(HWND,int*,int*,RegisterWindow,Attach);
void RegisterEditor(HWND window,HWND owner) {
    using namespace lume::platform::windows::window_layer;
    Register(window,Kind::Editor,owner);
}
}

bool LumeWidgetColorPicker::Show(HWND owner,LumeWidgetColor& color,COLORREF first) {
    return lens_widget_color_show(owner,&color,first,RegisterEditor,lume::platform::windows::direct_write_edit::Attach);
}
bool LumeWidgetPositionEditor::Show(HWND owner,int& x,int& y) {
    return lens_widget_position_show(owner,&x,&y,RegisterEditor,lume::platform::windows::direct_write_edit::Attach);
}
