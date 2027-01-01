#include "StdAfx.h"
#include "platform/windows/widget_ui/window_layer_policy.h"
#include "platform/windows/widget_ui/ui_font.h"
#include "platform/windows/widget_ui/widget_draw.h"
#include "platform/windows/widget_ui/direct_write_edit.h"
#include "LumeWidgetColorPicker.h"
#include "platform/windows/rounded_window_surface.h"

#include <array>
#include <commctrl.h>

namespace
{
constexpr WCHAR kWindowClass[] = L"LumeWidgetColorPickerWindow";
constexpr int kEditHex = 5101;
constexpr int kEditRed = 5102;
constexpr int kEditGreen = 5103;
constexpr int kEditBlue = 5104;
constexpr int kEditAlpha = 5105;

namespace draw = lume::platform::windows::widget_draw;
struct PickerModel {
    LumeWidgetColor color{};
    double hue = 0, tone = 0.5;
};
struct PickerSession {
    PickerModel model;
    COLORREF firstPreset;
    int dragging;
    bool useHex, accepted, done;
};
enum class PickerEvent { Down, Move, Up, Lost, Accept, Cancel, Destroyed };
struct PickerEffects { bool capture, release, refresh, repaint, destroy; };
static_assert(sizeof(PickerModel)==24 && sizeof(PickerSession)==40 && sizeof(PickerEffects)==5);
extern "C" {
PickerSession lens_picker_init(LumeWidgetColor,COLORREF) noexcept;
void lens_picker_text(const PickerSession*,WCHAR (*)[16]) noexcept;
void lens_picker_change(PickerSession*,int,bool) noexcept;
PickerEffects lens_picker_event(PickerSession*,PickerEvent,double,double,bool,const draw::Text*) noexcept;
draw::Box lens_picker_field(std::size_t,double) noexcept;
draw::Box lens_picker_bounds(RECT,LONG,LONG,UINT,double*) noexcept;
void lens_picker_draw(const draw::Canvas*,const PickerModel*,COLORREF) noexcept;
}

struct PickerState {
    PickerSession session{};
    HWND window=nullptr;
    std::array<HWND,5> edits{};
    HFONT editFont=nullptr;
    double scale=1.0;
    bool updatingEdits=false;
};

int Scale(const PickerState* state, int value)
{
	return (int)std::lround(value * state->scale);
}

void UpdateEdits(PickerState* state) {
    WCHAR values[5][16]{};
    lens_picker_text(&state->session,values);
    state->updatingEdits=true;
    for (std::size_t i=0;i<state->edits.size();++i)
        SetWindowTextW(state->edits[i],values[i]);
    state->updatingEdits=false;
}

void DispatchPicker(PickerState* state,PickerEvent event,LPARAM point=0) {
    WCHAR values[5][16]{};
    draw::Text fields[5]{};
    if (event==PickerEvent::Down || event==PickerEvent::Accept) {
        for (std::size_t i=0;i<state->edits.size();++i) {
            const int count=GetWindowTextW(state->edits[i],values[i],16);
            fields[i]={values[i],static_cast<std::size_t>(count)};
        }
    }
    const auto window=state->window;
    const auto effects=lens_picker_event(&state->session,event,
        GET_X_LPARAM(point)/state->scale,GET_Y_LPARAM(point)/state->scale,GetCapture()==window,fields);
    if (effects.capture) SetCapture(window);
    if (effects.release) ReleaseCapture();
    if (effects.refresh) UpdateEdits(state);
    if (effects.repaint) InvalidateRect(window,nullptr,FALSE);
    if (effects.destroy) DestroyWindow(window);
}

void DrawPicker(PickerState* state, HDC hdc)
{
	RECT client;
	GetClientRect(state->window, &client);
	Gdiplus::Bitmap buffer(client.right, client.bottom, PixelFormat32bppPARGB);
	Gdiplus::Graphics graphics(&buffer);
	graphics.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
	graphics.ScaleTransform((Gdiplus::REAL)state->scale, (Gdiplus::REAL)state->scale);

    const draw::Canvas canvas(graphics);
    lens_picker_draw(&canvas,&state->session.model,state->session.firstPreset);

	lume::platform::windows::RoundedWindowPaint output(hdc,client.right,client.bottom);
	{ Gdiplus::Graphics target(output.Dc()); target.DrawImage(&buffer, 0, 0); }
	output.Present(static_cast<float>(7.0*state->scale));
}

LRESULT CALLBACK EditSubclassProc(
	HWND window,
	UINT message,
	WPARAM wParam,
	LPARAM lParam,
	UINT_PTR subclassId,
	DWORD_PTR reference)
{
	if (message == WM_KEYDOWN && (wParam == VK_RETURN || wParam == VK_ESCAPE))
	{
		return SendMessage((HWND)reference, message, wParam, lParam);
	}
	if (message == WM_NCDESTROY)
	{
		RemoveWindowSubclass(window, EditSubclassProc, subclassId);
	}
	return DefSubclassProc(window, message, wParam, lParam);
}

bool CreateEditControls(PickerState* state)
{
	const int ids[] = { kEditHex, kEditRed, kEditGreen, kEditBlue, kEditAlpha };
	state->editFont = CreateFont(
		-Scale(state, 14), 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE,
		DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
		ANTIALIASED_QUALITY, DEFAULT_PITCH | FF_DONTCARE, lume::platform::windows::ui_font::Family());

	for (int i = 0; i < 5; ++i)
	{
        const auto field=lens_picker_field(static_cast<std::size_t>(i),state->scale);
        state->edits[i] = CreateWindowEx(
			0, L"EDIT", L"", WS_CHILD | WS_VISIBLE | WS_BORDER |
			WS_TABSTOP | ES_CENTER | ES_AUTOHSCROLL,
			field.x, field.y, field.w, field.h,
			state->window, (HMENU)(INT_PTR)ids[i], GetModuleHandle(nullptr), nullptr);
		SendMessage(state->edits[i], WM_SETFONT, (WPARAM)state->editFont, TRUE);
		if (!lume::platform::windows::direct_write_edit::Attach(state->edits[i])) return false;
		SendMessage(state->edits[i], EM_SETLIMITTEXT, i == 0 ? 7 : 3, 0);
		SetWindowSubclass(
			state->edits[i], EditSubclassProc, 1, (DWORD_PTR)state->window);
	}
	UpdateEdits(state);
	return true;
}

LRESULT CALLBACK PickerWindowProc(HWND window, UINT message, WPARAM wParam, LPARAM lParam)
{
	PickerState* state = (PickerState*)GetWindowLongPtr(window, GWLP_USERDATA);
	if (message == WM_NCCREATE)
	{
		state = (PickerState*)((CREATESTRUCT*)lParam)->lpCreateParams;
		SetWindowLongPtr(window, GWLP_USERDATA, (LONG_PTR)state);
		state->window = window;
	}
	if (!state) return DefWindowProc(window, message, wParam, lParam);

	switch (message)
	{
	case WM_CREATE:
		return CreateEditControls(state) ? 0 : -1;

    case WM_COMMAND:
        if (HIWORD(wParam)==EN_CHANGE)
            lens_picker_change(&state->session,LOWORD(wParam)-kEditHex,state->updatingEdits);
        return 0;

	case WM_ERASEBKGND:
		return 1;

	case WM_PAINT:
	{
		PAINTSTRUCT paint;
		HDC hdc = BeginPaint(window, &paint);
		DrawPicker(state, hdc);
		EndPaint(window, &paint);
		return 0;
	}

    case WM_LBUTTONDOWN:
        SetFocus(window);
        DispatchPicker(state,PickerEvent::Down,lParam);
        return 0;
    case WM_MOUSEMOVE:
        DispatchPicker(state,PickerEvent::Move,lParam);
        return 0;
    case WM_CAPTURECHANGED:
        DispatchPicker(state,PickerEvent::Lost);
        return 0;
    case WM_LBUTTONUP:
        DispatchPicker(state,PickerEvent::Up);
        return 0;
    case WM_KEYDOWN:
        if (wParam!=VK_RETURN && wParam!=VK_ESCAPE) break;
        DispatchPicker(state,wParam==VK_RETURN?PickerEvent::Accept:PickerEvent::Cancel);
        return 0;
    case WM_CLOSE:
        DispatchPicker(state,PickerEvent::Cancel);
        return 0;
	case WM_DESTROY:
		if (state->editFont)
		{
			DeleteObject(state->editFont);
			state->editFont = nullptr;
		}
		DispatchPicker(state,PickerEvent::Destroyed);
		return 0;
	}

	return DefWindowProc(window, message, wParam, lParam);
}

bool RegisterPickerClass()
{
	WNDCLASSEX windowClass{}; windowClass.cbSize = sizeof(windowClass);
	windowClass.style = CS_HREDRAW | CS_VREDRAW;
	windowClass.lpfnWndProc = PickerWindowProc;
	windowClass.hInstance = GetModuleHandle(nullptr);
	windowClass.hCursor = LoadCursor(nullptr, IDC_ARROW);
	windowClass.hbrBackground = (HBRUSH)GetStockObject(WHITE_BRUSH);
	windowClass.lpszClassName = kWindowClass;
	return RegisterClassEx(&windowClass) != 0 ||
		GetLastError() == ERROR_CLASS_ALREADY_EXISTS;
}

UINT GetWindowDpi(HWND window)
{
return window ? GetDpiForWindow(window) : 96;
}
}

bool LumeWidgetColorPicker::Show(HWND owner, LumeWidgetColor& color, COLORREF defaultColor)
{
	if (!RegisterPickerClass()) return false;

	PickerState state;
    state.session=lens_picker_init(color,defaultColor);

	POINT cursor;
	GetCursorPos(&cursor);
	HMONITOR monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
	MONITORINFO monitorInfo{}; monitorInfo.cbSize = sizeof(monitorInfo);
	GetMonitorInfo(monitor, &monitorInfo);
    const auto bounds=lens_picker_bounds(monitorInfo.rcWork,cursor.x,cursor.y,GetWindowDpi(owner),&state.scale);

	state.window = CreateWindowEx(
		WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
		kWindowClass,
		L"",
		WS_POPUP,
		bounds.x, bounds.y, bounds.w, bounds.h,
		owner, nullptr, GetModuleHandle(nullptr), &state);
	if (!state.window) return false;
    lume::platform::windows::window_layer::Register(state.window,lume::platform::windows::window_layer::Kind::Editor,owner);
	const bool restoreOwner = owner && IsWindow(owner) && IsWindowEnabled(owner);
	if (restoreOwner)
	{
		EnableWindow(owner, FALSE);
	}

	lume::platform::windows::ConfigureRoundedWindow(state.window,static_cast<float>(7.0*state.scale));
	ShowWindow(state.window, SW_SHOWNORMAL);
	SetForegroundWindow(state.window);

	MSG message;
	while (!state.session.done)
	{
		const BOOL result = GetMessage(&message, nullptr, 0, 0);
		if (result <= 0)
		{
			if (IsWindow(state.window))
			{
				DestroyWindow(state.window);
			}
			if (result == 0) PostQuitMessage((int)message.wParam);
			break;
		}
		TranslateMessage(&message);
		DispatchMessage(&message);
	}
	if (restoreOwner && IsWindow(owner))
	{
		EnableWindow(owner, TRUE);
	}

	if (state.session.accepted)
	{
		color = state.session.model.color;
		return true;
	}
	return false;
}
