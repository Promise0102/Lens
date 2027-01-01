#include "StdAfx.h"
#include "platform/windows/widget_ui/window_layer_policy.h"
#include "platform/windows/widget_ui/ui_font.h"
#include "platform/windows/widget_ui/direct_write_edit.h"
#include "LumeWidgetPositionEditor.h"
#include "platform/windows/widget_ui/widget_draw.h"

#include <commctrl.h>

namespace
{
constexpr WCHAR kWindowClass[] = L"LumeWidgetPositionEditorWindow";
constexpr int kEditX = 5201;
constexpr int kEditY = 5202;

namespace draw = lume::platform::windows::widget_draw;
struct PositionSession {
    double scale;
    int x,y;
    bool accepted,done;
};
static_assert(sizeof(PositionSession)==24);
extern "C" {
PositionSession lens_position_init(int,int,UINT) noexcept;
void lens_position_text(const PositionSession*,WCHAR (*)[16]) noexcept;
int lens_position_event(PositionSession*,bool,const draw::Text*) noexcept;
draw::Box lens_position_bounds(RECT,RECT,bool,double) noexcept;
draw::Box lens_position_field(std::size_t,double) noexcept;
}
struct EditorState {
    HWND window=nullptr;
    HWND edits[2]{};
    HFONT font=nullptr, numericFont=nullptr;
    PositionSession session{};
};

void EndEdit(EditorState* state,bool submit) {
    WCHAR values[2][32]{};
    draw::Text fields[2]{};
    if (submit) {
        for (int i=0;i<2;++i) {
            const int count=GetWindowTextW(state->edits[i],values[i],32);
            fields[i]={values[i],static_cast<std::size_t>(count)};
        }
    }
    const int invalid=lens_position_event(&state->session,submit,fields);
    if (invalid>=0) {
        MessageBeep(MB_ICONWARNING);
        SetFocus(state->edits[invalid]);
        SendMessage(state->edits[invalid],EM_SETSEL,0,-1);
    }
}

LRESULT CALLBACK WindowProc(HWND window, UINT message, WPARAM wParam, LPARAM lParam)
{
	EditorState* state = reinterpret_cast<EditorState*>(
		GetWindowLongPtr(window, GWLP_USERDATA));
	if (message == WM_NCCREATE)
	{
		const CREATESTRUCT* create = reinterpret_cast<CREATESTRUCT*>(lParam);
		state = reinterpret_cast<EditorState*>(create->lpCreateParams);
		state->window = window;
		SetWindowLongPtr(window, GWLP_USERDATA, (LONG_PTR)state);
	}
	if (!state) return DefWindowProc(window, message, wParam, lParam);

	switch (message)
	{
	case WM_CREATE:
	{
		const auto dip = [state](int value) { return static_cast<int>(std::lround(value * state->session.scale)); };
		state->font = CreateFont(-dip(16), 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE,
			DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
			ANTIALIASED_QUALITY, DEFAULT_PITCH, lume::platform::windows::ui_font::Family(L"位置"));
		state->numericFont = CreateFont(-dip(16), 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE,
			DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
			ANTIALIASED_QUALITY, DEFAULT_PITCH, lume::platform::windows::ui_font::Family());
        for (std::size_t index=0;index<6;++index) {
            const auto b=lens_position_field(index,state->session.scale);
            if (index<2) {
                CreateWindow(L"STATIC",index?L"Y":L"X",WS_CHILD | WS_VISIBLE,
                    b.x,b.y,b.w,b.h,window,nullptr,nullptr,nullptr);
            } else if (index<4) {
                const auto id=index==2?kEditX:kEditY;
                auto& edit=state->edits[index-2];
                edit=CreateWindowEx(WS_EX_CLIENTEDGE,L"EDIT",L"",WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL,
                    b.x,b.y,b.w,b.h,window,(HMENU)(INT_PTR)id,nullptr,nullptr);
            } else {
                const bool ok=index==5;
                CreateWindow(L"BUTTON",ok?L"确定":L"取消",WS_CHILD | WS_VISIBLE | WS_TABSTOP | (ok?BS_DEFPUSHBUTTON:0),
                    b.x,b.y,b.w,b.h,window,(HMENU)(INT_PTR)(ok?IDOK:IDCANCEL),nullptr,nullptr);
            }
        }
		for (HWND child = GetWindow(window, GW_CHILD); child;
			child = GetWindow(child, GW_HWNDNEXT))
		{
			const int id = GetDlgCtrlID(child);
			const auto font = id == IDCANCEL || id == IDOK || !state->numericFont ? state->font : state->numericFont;
			SendMessage(child, WM_SETFONT, reinterpret_cast<WPARAM>(font), TRUE);
			SetWindowTheme(child, L"Explorer", nullptr);
			if (!lume::platform::windows::direct_write_edit::Attach(child)) return -1;
		}
        WCHAR fields[2][16]{};
        lens_position_text(&state->session,fields);
        for (int i=0;i<2;++i) SetWindowTextW(state->edits[i],fields[i]);
        SetFocus(state->edits[0]);
        SendMessage(state->edits[0],EM_SETSEL,0,-1);
		return 0;
	}
	case WM_COMMAND:
		if (LOWORD(wParam) == IDOK)
		{
			EndEdit(state,true);
			return 0;
		}
		if (LOWORD(wParam) == IDCANCEL)
		{
			EndEdit(state,false);
			return 0;
		}
		break;
	case WM_CLOSE:
		EndEdit(state,false);
		return 0;
	case WM_DESTROY:
		EndEdit(state,false);
		if (state->font)
		{
			DeleteObject(state->font);
			state->font = nullptr;
		}
		if (state->numericFont) { DeleteObject(state->numericFont); state->numericFont = nullptr; }
		return 0;
	}
	return DefWindowProc(window, message, wParam, lParam);
}

bool RegisterWindowClass()
{
	static bool registered = false;
	if (registered) return true;
	WNDCLASSEX windowClass{}; windowClass.cbSize = sizeof(windowClass);
	windowClass.lpfnWndProc = WindowProc;
	windowClass.hInstance = GetModuleHandle(nullptr);
	windowClass.hCursor = LoadCursor(nullptr, IDC_ARROW);
	windowClass.hbrBackground = CreateSolidBrush(RGB(246, 246, 246));
	windowClass.lpszClassName = kWindowClass;
	registered = RegisterClassEx(&windowClass) != 0 ||
		GetLastError() == ERROR_CLASS_ALREADY_EXISTS;
	return registered;
}
}

bool LumeWidgetPositionEditor::Show(HWND owner, int& x, int& y)
{
	if (!RegisterWindowClass()) return false;
	EditorState state;
    state.session=lens_position_init(x,y,GetDpiForWindow(owner));
    RECT ownerRect{};
    GetWindowRect(owner,&ownerRect);
    MONITORINFO monitor{}; monitor.cbSize=sizeof(monitor);
    const bool available=GetMonitorInfo(MonitorFromWindow(owner,MONITOR_DEFAULTTONEAREST),&monitor)!=FALSE;
    const auto bounds=lens_position_bounds(ownerRect,monitor.rcWork,available,state.session.scale);
	state.window = CreateWindowEx(
		WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
		kWindowClass,
		L"\u4f4d\u7f6e",
		WS_POPUP | WS_CAPTION | WS_SYSMENU,
		bounds.x, bounds.y, bounds.w, bounds.h,
		owner, nullptr, GetModuleHandle(nullptr), &state);
	if (!state.window) return false;
    lume::platform::windows::window_layer::Register(state.window,lume::platform::windows::window_layer::Kind::Editor,owner);

	const DWM_WINDOW_CORNER_PREFERENCE corner = DWMWCP_ROUND;
	DwmSetWindowAttribute(state.window, DWMWA_WINDOW_CORNER_PREFERENCE,
		&corner, sizeof(corner));
	EnableWindow(owner, FALSE);
	ShowWindow(state.window, SW_SHOWNORMAL);
	SetForegroundWindow(state.window);

	MSG message{};
	while (!state.session.done)
	{
		const BOOL result = GetMessage(&message, nullptr, 0, 0);
		if (result <= 0) {
			if (result == 0) PostQuitMessage(static_cast<int>(message.wParam));
			break;
		}
		if (!IsDialogMessage(state.window, &message))
		{
			TranslateMessage(&message);
			DispatchMessage(&message);
		}
	}
	DestroyWindow(state.window);
	if (IsWindow(owner)) EnableWindow(owner, TRUE);
	if (!state.session.accepted) return false;
	x = state.session.x;
	y = state.session.y;
	return true;
}
