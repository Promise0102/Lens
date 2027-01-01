#include "platform/windows/screenshot/screenshot_editor.h"
#include "platform/windows/widget_ui/window_layer_policy.h"
#include "platform/windows/screenshot/screenshot_render.h"
#include "platform/windows/widget_ui/direct_write_text.h"
#include "platform/windows/widget_ui/direct_write_edit.h"
#include "platform/windows/widget_ui/direct_write_tooltip.h"
#include "platform/windows/widget_ui/LumeWidgetMenu.h"
#include <windowsx.h>
#include <commctrl.h>
#include <dwmapi.h>
#include <commdlg.h>
#include <array>
#include <memory>
#include <utility>

namespace lume::platform::windows::capture {
namespace {
using screenshot::Point;
using screenshot::Rect;
namespace ffi=screenshot::ffi;
using Event=ffi::Event;
constexpr wchar_t EditorClass[]=L"LumeScreenshotEditor",PinClass[]=L"LumeScreenshotPin";
Gdiplus::RectF Box(Rect r){return {static_cast<float>(r.left),static_cast<float>(r.top),static_cast<float>(r.Width()),static_cast<float>(r.Height())};}
void DrawImage(Gdiplus::Graphics& g,const Image& image,Rect destination){
    if(!image.Valid())return;
    Gdiplus::Bitmap bitmap(image.width,image.height,image.width*4,PixelFormat32bppARGB,reinterpret_cast<BYTE*>(const_cast<std::uint32_t*>(image.pixels.data())));
    g.DrawImage(&bitmap,Box(destination),0.f,0.f,static_cast<float>(image.width),static_cast<float>(image.height),Gdiplus::UnitPixel);
}
}
struct ScreenshotEditor::Impl {
    HINSTANCE instance;EditorPorts ports;ULONG_PTR gdiplus=0;HWND window=nullptr,edit=nullptr,tooltip=nullptr;HFONT editFont=nullptr;HBRUSH editBackground=nullptr;
    int editBackgroundWidth=0,editBackgroundHeight=0;
    Image source,composed,frame,dimmed;
    POINT origin{};
    Rect bounds{};
    bool active=false,closing=false,updatingControls=false;
    float uiScale=1;
    int itemHeight=18;
    const ffi::Controls limits=ffi::lens_shot_controls();
    std::unique_ptr<ffi::Editor,decltype(&ffi::lens_shot_free)> model{ffi::lens_shot_new(),ffi::lens_shot_free};
    ffi::State State()const{return ffi::lens_shot_state(model.get());}
    HWND fontChoice=nullptr,fontSizeChoice=nullptr,strengthSlider=nullptr,strokeSlider=nullptr,strokeValue=nullptr,arrowChoice=nullptr;
    HFONT controlsFont=nullptr;int controlsDpi=0;HCURSOR brushCursor=nullptr;int cursorDiameter=0;

    struct Pin {
        Impl* owner=nullptr;HWND window=nullptr;Image image;float zoom=1;POINT offset{};
        ~Pin(){if(window)DestroyWindow(window);}
        void Save(){if(!owner->Save(window,image)&&GetLastError()!=ERROR_CANCELLED)MessageBoxW(window,ffi::lens_shot_label(6,2),L"Lens",MB_OK|MB_ICONWARNING);}
        void Zoom(int delta){
            const auto size=ffi::lens_shot_zoom({image.width,image.height},&zoom,delta);
            SetWindowPos(window,nullptr,0,0,size.x,size.y,SWP_NOMOVE|SWP_NOZORDER);
            InvalidateRect(window,nullptr,FALSE);
        }
        void Invoke(int command){
            if(command==1){if(!owner->Copy(window,image))MessageBeep(MB_ICONWARNING);}
            else if(command==2)Save();
            else if(command==3)Zoom(0);
            else if(command==4)DestroyWindow(window);
        }
        static LRESULT CALLBACK Proc(HWND hwnd,UINT message,WPARAM w,LPARAM l){
            auto* self=reinterpret_cast<Pin*>(GetWindowLongPtrW(hwnd,GWLP_USERDATA));
            if(message==WM_NCCREATE){self=static_cast<Pin*>(reinterpret_cast<CREATESTRUCTW*>(l)->lpCreateParams);self->window=hwnd;SetWindowLongPtrW(hwnd,GWLP_USERDATA,reinterpret_cast<LONG_PTR>(self));}
            if(!self)return DefWindowProcW(hwnd,message,w,l);
            switch(message){
            case WM_ERASEBKGND:return 1;
            case WM_PAINT:{PAINTSTRUCT ps{};auto dc=BeginPaint(hwnd,&ps);RECT r{};GetClientRect(hwnd,&r);
                {Gdiplus::Graphics g(dc);g.SetInterpolationMode(Gdiplus::InterpolationModeHighQualityBicubic);DrawImage(g,self->image,{0,0,r.right,r.bottom});}
                EndPaint(hwnd,&ps);return 0;}
            case WM_LBUTTONDOWN:self->offset={GET_X_LPARAM(l),GET_Y_LPARAM(l)};SetCapture(hwnd);return 0;
            case WM_MOUSEMOVE:if(GetCapture()==hwnd){POINT p{};GetCursorPos(&p);SetWindowPos(hwnd,nullptr,p.x-self->offset.x,p.y-self->offset.y,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE);}return 0;
            case WM_LBUTTONUP:if(GetCapture()==hwnd)ReleaseCapture();return 0;
            case WM_MOUSEWHEEL:self->Zoom(GET_WHEEL_DELTA_WPARAM(w)>0?1:-1);return 0;
            case WM_LBUTTONDBLCLK:case WM_CLOSE:DestroyWindow(hwnd);return 0;
            case WM_KEYDOWN:self->Invoke(ffi::lens_shot_pin_key(static_cast<int>(w),(GetKeyState(VK_CONTROL)&0x8000)!=0));return 0;
            case WM_CONTEXTMENU:{
                POINT p{GET_X_LPARAM(l),GET_Y_LPARAM(l)};if(p.x==-1&&p.y==-1)GetCursorPos(&p);
                const auto label=[](int i){return ffi::lens_shot_label(5,i);};
                const auto command=LumeWidgetMenu::ShowItems(hwnd,p,{{label(0),1},{label(1),2},{label(2),3},{label(3),4}});
                self->Invoke(command);return 0;}
            case WM_NCDESTROY:self->image={};self->window=nullptr;SetWindowLongPtrW(hwnd,GWLP_USERDATA,0);break;
            }
            return DefWindowProcW(hwnd,message,w,l);
        }
    };
    std::vector<std::unique_ptr<Pin>> pins;
    Impl(HINSTANCE i,EditorPorts p):instance(i),ports(std::move(p)){
        Gdiplus::GdiplusStartupInput input;if(Gdiplus::GdiplusStartup(&gdiplus,&input,nullptr)!=Gdiplus::Ok)gdiplus=0;
    }
    ~Impl(){Stop();pins.clear();if(gdiplus)Gdiplus::GdiplusShutdown(gdiplus);}
    bool Copy(HWND owner,const Image& image){return ports.copy?ports.copy(owner,image):CopyImage(owner,image);}
    bool Save(HWND owner,const Image& image){return ports.save?ports.save(owner,image):SaveImage(owner,image);}
    bool Start(){
        if(active||State().busy)return true;
        if(!gdiplus)return false;
        Stop();Image grabbed;POINT offset{};
        if(!ports.capture)DwmFlush();
        if(!(ports.capture?ports.capture(grabbed,offset):GrabDesktop(grabbed,offset))||!grabbed.Valid())return false;
        source=std::move(grabbed);composed=source;origin=offset;bounds={0,0,source.width,source.height};
        ffi::lens_shot_reset(model.get(),bounds);
        dimmed=source;
        if(!ffi::lens_shot_dim(ffi::Write(dimmed))){Stop();return false;}
        frame=dimmed;
        WNDCLASSEXW wc{};wc.cbSize=sizeof(wc);wc.hInstance=instance;wc.lpfnWndProc=Procedure;wc.hCursor=LoadCursorW(nullptr,IDC_CROSS);wc.lpszClassName=EditorClass;wc.style=CS_DBLCLKS;
        if(!RegisterClassExW(&wc)&&GetLastError()!=ERROR_CLASS_ALREADY_EXISTS){Stop();return false;}
        window=CreateWindowExW(WS_EX_TOPMOST|WS_EX_TOOLWINDOW,EditorClass,ffi::lens_shot_label(6,0),WS_POPUP|WS_CLIPCHILDREN,origin.x,origin.y,source.width,source.height,nullptr,nullptr,instance,this);
        if(!window){Stop();return false;}
        window_layer::Register(window,window_layer::Kind::ExplicitTool);
        const auto dpi=GetDpiForWindow(window);
        ffi::lens_shot_event(model.get(),Event::Dpi,{},dpi?static_cast<int>(dpi):96);
        SetWindowDisplayAffinity(window,WDA_EXCLUDEFROMCAPTURE);
        INITCOMMONCONTROLSEX common{sizeof(common),ICC_WIN95_CLASSES|ICC_BAR_CLASSES};InitCommonControlsEx(&common);
        const auto child=[&](LPCWSTR type,DWORD style,int id){return CreateWindowExW(0,type,L"",WS_CHILD|style,0,0,0,0,window,reinterpret_cast<HMENU>(static_cast<INT_PTR>(id)),instance,nullptr);};
        constexpr DWORD comboStyle=CBS_DROPDOWNLIST|CBS_OWNERDRAWFIXED|CBS_HASSTRINGS|WS_VSCROLL;
        fontChoice=child(L"COMBOBOX",comboStyle,4510);fontSizeChoice=child(L"COMBOBOX",comboStyle,4511);
        strengthSlider=child(TRACKBAR_CLASSW,TBS_HORZ|TBS_NOTICKS,4512);strokeSlider=child(TRACKBAR_CLASSW,TBS_HORZ|TBS_NOTICKS,4513);
        strokeValue=child(L"EDIT",WS_BORDER|ES_NUMBER|ES_CENTER,4514);arrowChoice=child(L"COMBOBOX",comboStyle,4515);
        if(!fontChoice||!fontSizeChoice||!strengthSlider||!strokeSlider||!strokeValue||!arrowChoice){Stop();return false;}
        if(!direct_write_edit::Attach(strokeValue)){Stop();return false;}
        const auto populate=[](HWND control,int group){
            for(int i=0;;++i){
                const auto* label=ffi::lens_shot_label(group,i);
                if(!label)break;
                SendMessageW(control,CB_ADDSTRING,0,reinterpret_cast<LPARAM>(label));
            }
        };
        populate(fontChoice,2);populate(fontSizeChoice,3);populate(arrowChoice,4);
        SendMessageW(strengthSlider,TBM_SETRANGE,TRUE,MAKELONG(limits.strengthMin,limits.strengthMax));SendMessageW(strokeSlider,TBM_SETRANGE,TRUE,MAKELONG(limits.strokeMin,limits.strokeMax));
        SendMessageW(strokeValue,EM_SETLIMITTEXT,limits.digits,0);SetWindowSubclass(strokeValue,SizeProcedure,1,reinterpret_cast<DWORD_PTR>(this));
        for(HWND control:{fontChoice,fontSizeChoice,arrowChoice,strengthSlider,strokeSlider})SetWindowSubclass(control,ControlProcedure,1,reinterpret_cast<DWORD_PTR>(this));
        tooltip=CreateWindowExW(WS_EX_TOPMOST,TOOLTIPS_CLASSW,nullptr,WS_POPUP|TTS_ALWAYSTIP|TTS_NOPREFIX,CW_USEDEFAULT,CW_USEDEFAULT,CW_USEDEFAULT,CW_USEDEFAULT,window,nullptr,instance,nullptr);
        if(tooltip){
            direct_write_tooltip::Attach(tooltip);
            for(int i=0;i<CommandCount;++i){TOOLINFOW ti{};ti.cbSize=TTTOOLINFOW_V2_SIZE;ti.uFlags=TTF_SUBCLASS;ti.hwnd=window;ti.uId=static_cast<UINT_PTR>(i+1);ti.lpszText=const_cast<wchar_t*>(CommandName(static_cast<Command>(i)));SendMessageW(tooltip,TTM_ADDTOOLW,0,reinterpret_cast<LPARAM>(&ti));}
            for(int i=0;i<64;++i){TOOLINFOW ti{};ti.cbSize=TTTOOLINFOW_V2_SIZE;ti.uFlags=TTF_SUBCLASS;ti.hwnd=window;ti.uId=static_cast<UINT_PTR>(100+i);ti.lpszText=const_cast<wchar_t*>(L"");SendMessageW(tooltip,TTM_ADDTOOLW,0,reinterpret_cast<LPARAM>(&ti));}
        }
        active=true;ShowWindow(window,SW_SHOW);SetForegroundWindow(window);SetFocus(window);Repaint();return true;
    }
    void Stop(){
        if(closing)return;
        closing=true;active=false;
        if(window&&GetCapture()==window)ReleaseCapture();
        EndText(false);
        if(tooltip){DestroyWindow(tooltip);tooltip=nullptr;}
        if(window){auto hwnd=window;window=nullptr;DestroyWindow(hwnd);}
        fontChoice=fontSizeChoice=strengthSlider=strokeSlider=strokeValue=arrowChoice=nullptr;
        if(controlsFont){DeleteObject(controlsFont);controlsFont=nullptr;}controlsDpi=0;
        if(brushCursor){DestroyCursor(brushCursor);brushCursor=nullptr;}cursorDiameter=0;
        source={};composed={};frame={};dimmed={};bounds={};
        ffi::lens_shot_reset(model.get(),{});
        closing=false;
    }
    void UpdateTextStyle(){
        if(!edit)return;
        const auto state=State();
        const auto& style=state.style;
        const HFONT next=CreateFontW(-style.size,0,0,0,style.bold?FW_BOLD:FW_NORMAL,style.italic?TRUE:FALSE,FALSE,FALSE,
            DEFAULT_CHARSET,OUT_DEFAULT_PRECIS,CLIP_DEFAULT_PRECIS,ANTIALIASED_QUALITY,DEFAULT_PITCH,ffi::lens_shot_label(2,state.family));
        if(next){SendMessageW(edit,WM_SETFONT,reinterpret_cast<WPARAM>(next),TRUE);if(editFont)DeleteObject(editFont);editFont=next;}
    }
    void DrawChoice(const DRAWITEMSTRUCT& item){
        if(item.CtlType!=ODT_COMBOBOX)return;
        const bool selected=(item.itemState&ODS_SELECTED)!=0;
        FillRect(item.hDC,&item.rcItem,GetSysColorBrush(selected?COLOR_HIGHLIGHT:COLOR_WINDOW));
        const auto index=item.itemID==static_cast<UINT>(-1)?SendMessageW(item.hwndItem,CB_GETCURSEL,0,0):item.itemID;
        if(index!=CB_ERR){
            const auto length=SendMessageW(item.hwndItem,CB_GETLBTEXTLEN,index,0);
            if(length>=0){std::wstring label(static_cast<std::size_t>(length)+1,L'\0');
                SendMessageW(item.hwndItem,CB_GETLBTEXT,index,reinterpret_cast<LPARAM>(label.data()));label.resize(static_cast<std::size_t>(length));
                RECT rect=item.rcItem;rect.left+=3;rect.right-=2;
                direct_write::Style style;style.size=std::max(10.f,12*uiScale);style.flags|=DT_END_ELLIPSIS;
                direct_write::Draw(item.hDC,label,rect,GetSysColor(selected?COLOR_HIGHLIGHTTEXT:COLOR_WINDOWTEXT),style);
            }
        }
        if(item.itemState&ODS_FOCUS)DrawFocusRect(item.hDC,&item.rcItem);
    }
    static LRESULT CALLBACK ControlProcedure(HWND hwnd,UINT message,WPARAM w,LPARAM l,UINT_PTR,DWORD_PTR data){
        auto* self=reinterpret_cast<Impl*>(data);
        if(message==WM_KEYDOWN){
            const bool combo=hwnd==self->fontChoice||hwnd==self->fontSizeChoice||hwnd==self->arrowChoice;
            const bool dropped=combo&&SendMessageW(hwnd,CB_GETDROPPEDSTATE,0,0);
            if(!dropped&&self->Key(w,true))return 0;
        }
        return DefSubclassProc(hwnd,message,w,l);
    }
    static LRESULT CALLBACK SizeProcedure(HWND hwnd,UINT message,WPARAM w,LPARAM l,UINT_PTR,DWORD_PTR data){
        auto* self=reinterpret_cast<Impl*>(data);
        if(message==WM_KEYDOWN&&self->Dispatch(Event::CloseSize,{},static_cast<int>(w))){SetFocus(self->window);return 0;}
        return DefSubclassProc(hwnd,message,w,l);
    }
    void EndText(bool commit){
        if(!edit)return;
        if(commit){
            // Keep the edit control's visual line breaks, including soft wrapping,
            // so the committed annotation matches the text the user just saw.
            std::wstring value;
            const int lines=static_cast<int>(SendMessageW(edit,EM_GETLINECOUNT,0,0));
            for(int i=0;i<lines;++i){
                const auto lineStart=SendMessageW(edit,EM_LINEINDEX,static_cast<WPARAM>(i),0);
                const int length=static_cast<int>(SendMessageW(edit,EM_LINELENGTH,static_cast<WPARAM>(lineStart),0));
                std::vector<wchar_t> line(static_cast<std::size_t>(length)+2,L'\0');
                *reinterpret_cast<WORD*>(line.data())=static_cast<WORD>(std::min(length+1,limits.textLimit+1));
                const auto count=SendMessageW(edit,EM_GETLINE,static_cast<WPARAM>(i),reinterpret_cast<LPARAM>(line.data()));
                if(i)value+=L'\n';value.append(line.data(),static_cast<std::size_t>(count));
            }
            ffi::lens_shot_text(model.get(),{value.data(),value.size()});
        }else ffi::lens_shot_text(model.get(),{});
        DestroyWindow(edit);edit=nullptr;if(editFont){DeleteObject(editFont);editFont=nullptr;}
        if(editBackground){DeleteObject(editBackground);editBackground=nullptr;}
        editBackgroundWidth=editBackgroundHeight=0;
        if(commit)Refresh();
    }
    static LRESULT CALLBACK EditProcedure(HWND hwnd,UINT message,WPARAM w,LPARAM l,UINT_PTR,DWORD_PTR data){
        auto* self=reinterpret_cast<Impl*>(data);
        if(message==WM_KEYDOWN&&self->Dispatch(Event::EditKey,{0,(GetKeyState(VK_SHIFT)&0x8000)!=0},static_cast<int>(w))){
            SetFocus(self->window);return 0;
        }
        return DefSubclassProc(hwnd,message,w,l);
    }
    bool UpdateTextBackground(int x,int y,int backgroundWidth,int backgroundHeight){
        if(!composed.Valid()||x<0||y<0||backgroundWidth<=0||backgroundHeight<=0||x+backgroundWidth>composed.width||y+backgroundHeight>composed.height)return false;
        if(editBackground&&editBackgroundWidth==backgroundWidth&&editBackgroundHeight==backgroundHeight)return true;
        BITMAPINFO info{};info.bmiHeader.biSize=sizeof(BITMAPINFOHEADER);info.bmiHeader.biWidth=backgroundWidth;
        info.bmiHeader.biHeight=-backgroundHeight;info.bmiHeader.biPlanes=1;info.bmiHeader.biBitCount=32;info.bmiHeader.biCompression=BI_RGB;
        void* pixels=nullptr;HBITMAP bitmap=CreateDIBSection(nullptr,&info,DIB_RGB_COLORS,&pixels,nullptr,0);
        if(!bitmap||!pixels){if(bitmap)DeleteObject(bitmap);return false;}
        const ffi::Surface surface{backgroundWidth,backgroundHeight,static_cast<std::uint32_t*>(pixels),
            static_cast<std::size_t>(backgroundWidth)*backgroundHeight};
        if(!ffi::lens_shot_crop(ffi::Read(composed),composed.width,composed.height,{x,y,x+backgroundWidth,y+backgroundHeight},surface)){
            DeleteObject(bitmap);return false;
        }
        HBRUSH background=CreatePatternBrush(bitmap);DeleteObject(bitmap);
        if(!background)return false;
        if(editBackground)DeleteObject(editBackground);
        editBackground=background;editBackgroundWidth=backgroundWidth;editBackgroundHeight=backgroundHeight;return true;
    }
    void BeginText(Rect area){
        const Point p{area.left,area.top};
        const int w=area.Width(),h=area.Height();
        edit=CreateWindowExW(0,L"EDIT",L"",WS_CHILD|ES_MULTILINE|ES_AUTOVSCROLL,p.x,p.y,w,h,window,reinterpret_cast<HMENU>(4516),instance,nullptr);
        if(!edit){ffi::lens_shot_text(model.get(),{});return;}
        if(!UpdateTextBackground(p.x,p.y,w,h)){
            const auto pixel=composed.pixels[static_cast<std::size_t>(p.y)*composed.width+p.x];
            editBackground=CreateSolidBrush(RGB((pixel>>16)&255,(pixel>>8)&255,pixel&255));
        }
        SendMessageW(edit,EM_SETLIMITTEXT,limits.textLimit,0);
        if(!direct_write_edit::Attach(edit)){EndText(false);return;}
        UpdateTextStyle();
        SetWindowSubclass(edit,EditProcedure,1,reinterpret_cast<DWORD_PTR>(this));ShowWindow(edit,SW_SHOW);SetFocus(edit);
    }
    void ResizeTextEditor(){
        const auto state=State();
        if(!edit||!state.selection.Valid())return;
        const int length=GetWindowTextLengthW(edit);std::wstring value(static_cast<std::size_t>(length)+1,L'\0');
        if(length>0)GetWindowTextW(edit,value.data(),length+1);value.resize(static_cast<std::size_t>(length));
        direct_write::Style style;style.size=static_cast<float>(state.style.size);style.family=ffi::lens_shot_label(2,state.family);
        style.weight=state.style.bold?FW_BOLD:FW_NORMAL;style.italic=state.style.italic;style.flags=DT_NOPREFIX;
        const auto measured=direct_write::Measure(value,0,style);
        RECT editRect{};GetWindowRect(edit,&editRect);POINT topLeft{editRect.left,editRect.top};ScreenToClient(window,&topLeft);
        const Point pos{topLeft.x,topLeft.y};
        const int w=ffi::lens_shot_measure(model.get(),pos,measured.Width,0).x;
        style.flags|=DT_WORDBREAK;
        const auto wrapped=direct_write::Measure(value,std::max(1.f,w-4*state.scale),style);
        const int h=ffi::lens_shot_measure(model.get(),pos,measured.Width,wrapped.Height).y;
        UpdateTextBackground(topLeft.x,topLeft.y,w,h);
        SetWindowPos(edit,nullptr,0,0,w,h,SWP_NOMOVE|SWP_NOZORDER|SWP_NOACTIVATE);
    }
    void Refresh(){
        composed=source;
        const auto selection=State().selection;
        ffi::Mark mark{};
        for(int i=0;ffi::lens_shot_mark(model.get(),i,&mark);++i)DrawMark(composed,&source,mark,selection);
        Repaint();
    }
    void Repaint(){if(window){Layout();InvalidateRect(window,nullptr,FALSE);}}
    void Invalidate(Rect area){
        area=screenshot::Constrain(area,bounds);if(!window||!area.Valid())return;
        const RECT r{area.left,area.top,area.right,area.bottom};InvalidateRect(window,&r,FALSE);
    }
    Rect MonitorBounds(Rect selection)const{
        POINT middle{origin.x+(selection.left+selection.right)/2,origin.y+(selection.top+selection.bottom)/2};
        MONITORINFO info{sizeof(info)};
        if(!GetMonitorInfoW(MonitorFromPoint(middle,MONITOR_DEFAULTTONEAREST),&info))return bounds;
        return {info.rcWork.left-origin.x,info.rcWork.top-origin.y,info.rcWork.right-origin.x,info.rcWork.bottom-origin.y};
    }
    void Layout(){
        const auto state=State();
        const bool visible=state.selection.Valid();
        ffi::Layout plan{};
        ffi::lens_shot_layout(model.get(),visible?MonitorBounds(state.selection):bounds,&plan);
        const HWND controls[]{fontChoice,fontSizeChoice,strengthSlider,strokeSlider,strokeValue,arrowChoice};
        if(!visible){
            for(auto control:controls)if(control)ShowWindow(control,SW_HIDE);
            return;
        }
        uiScale=plan.ui;itemHeight=plan.itemHeight;
        const auto dpi=static_cast<int>(state.scale*96);
        if(controlsDpi!=dpi){
            const HFONT next=CreateFontW(-plan.fontHeight,0,0,0,FW_NORMAL,FALSE,FALSE,FALSE,DEFAULT_CHARSET,OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,ANTIALIASED_QUALITY,DEFAULT_PITCH,L"Segoe UI");
            if(next){
                for(auto control:controls)SendMessageW(control,WM_SETFONT,reinterpret_cast<WPARAM>(next),TRUE);
                if(controlsFont)DeleteObject(controlsFont);
                controlsFont=next;
            }
            controlsDpi=dpi;
            for(HWND control:{fontChoice,fontSizeChoice,arrowChoice}){
                SendMessageW(control,CB_SETITEMHEIGHT,static_cast<WPARAM>(-1),plan.itemHeight);
                SendMessageW(control,CB_SETITEMHEIGHT,0,plan.itemHeight);
            }
        }
        updatingControls=true;
        SendMessageW(fontChoice,CB_SETCURSEL,state.family,0);
        const auto sizeText=std::to_wstring(state.style.size);
        SendMessageW(fontSizeChoice,CB_SELECTSTRING,static_cast<WPARAM>(-1),reinterpret_cast<LPARAM>(sizeText.c_str()));
        SendMessageW(arrowChoice,CB_SETCURSEL,state.style.variant,0);
        SendMessageW(strengthSlider,TBM_SETPOS,TRUE,state.strength);
        for(std::size_t i=0;i<std::size(controls);++i){
            const auto r=plan.controls[i];
            if(r.Valid())SetWindowPos(controls[i],nullptr,r.left,r.top,r.Width(),r.Height(),SWP_NOZORDER|SWP_NOACTIVATE);
            ShowWindow(controls[i],r.Valid()?SW_SHOWNA:SW_HIDE);
        }
        SendMessageW(strokeSlider,TBM_SETPOS,TRUE,state.stroke);
        SetWindowTextW(strokeValue,std::to_wstring(state.stroke).c_str());
        updatingControls=false;
        if(!tooltip)return;
        for(int i=0;i<CommandCount;++i){
            TOOLINFOW ti{};ti.cbSize=TTTOOLINFOW_V2_SIZE;ti.hwnd=window;ti.uId=static_cast<UINT_PTR>(i+1);
            const auto r=plan.buttons[i];ti.rect={r.left,r.top,r.right,r.bottom};
            SendMessageW(tooltip,TTM_NEWTOOLRECTW,0,reinterpret_cast<LPARAM>(&ti));
        }
        for(int i=0;i<64;++i){
            TOOLINFOW ti{};ti.cbSize=TTTOOLINFOW_V2_SIZE;ti.hwnd=window;ti.uId=100+i;
            if(i<plan.count){
                const auto r=plan.choices[i].area;ti.rect={r.left,r.top,r.right,r.bottom};
                ti.lpszText=const_cast<wchar_t*>(ffi::lens_shot_label(1,plan.choices[i].id));
            }else ti.lpszText=const_cast<wchar_t*>(L"");
            SendMessageW(tooltip,TTM_NEWTOOLRECTW,0,reinterpret_cast<LPARAM>(&ti));
            SendMessageW(tooltip,TTM_UPDATETIPTEXTW,0,reinterpret_cast<LPARAM>(&ti));
        }
    }
    Image Result()const{
        const auto state=State();
        return state.exportable?Crop(composed,state.selection):Image{};
    }
    void PinImage(Image image){
        pins.erase(std::remove_if(pins.begin(),pins.end(),[](const auto& p){return !p->window;}),pins.end());
        std::size_t pixels=image.pixels.size();for(const auto& pin:pins)pixels+=pin->image.pixels.size();
        const auto limit=ffi::lens_shot_event(model.get(),Event::PinLimit,{static_cast<int>(pixels),0},static_cast<int>(pins.size()));
        if(limit.flags&ffi::Paint){Repaint();return;}
        const auto selection=State().selection;
        auto pin=std::make_unique<Pin>();pin->owner=this;pin->image=std::move(image);
        WNDCLASSEXW wc{};wc.cbSize=sizeof(wc);wc.hInstance=instance;wc.lpszClassName=PinClass;wc.lpfnWndProc=Pin::Proc;wc.hCursor=LoadCursorW(nullptr,IDC_SIZEALL);wc.style=CS_DBLCLKS;
        if(!RegisterClassExW(&wc)&&GetLastError()!=ERROR_CLASS_ALREADY_EXISTS)return;
        HWND hwnd=CreateWindowExW(WS_EX_TOPMOST|WS_EX_TOOLWINDOW,PinClass,ffi::lens_shot_label(6,1),WS_POPUP|WS_BORDER,origin.x+selection.left,origin.y+selection.top,pin->image.width,pin->image.height,nullptr,nullptr,instance,pin.get());
        if(!hwnd){Dispatch(Event::Export,{},4);return;}
        window_layer::Register(hwnd,window_layer::Kind::Editor);
        pins.push_back(std::move(pin));Stop();ShowWindow(hwnd,SW_SHOW);SetForegroundWindow(hwnd);
    }
    void Export(Command command){
        auto image=Result();
        if(!image.Valid()){Dispatch(Event::Export,{},0);return;}
        if(command==Command::Pin){PinImage(std::move(image));return;}
        const bool copy=command==Command::Copy;
        const bool ok=copy?Copy(window,image):Save(window,image);
        const bool cancelled=!ok&&!copy&&GetLastError()==ERROR_CANCELLED;
        Dispatch(Event::Export,{},ok?1:copy?2:cancelled?0:3);
    }
    void PickColor(){
        static COLORREF custom[16]{};
        CHOOSECOLORW choice{sizeof(choice)};
        choice.hwndOwner=window;choice.lpCustColors=custom;choice.Flags=CC_FULLOPEN|CC_RGBINIT;
        const auto color=State().style.color;
        choice.rgbResult=RGB((color>>16)&255,(color>>8)&255,color&255);
        int rgb=-1;
        if(ChooseColorW(&choice))rgb=(GetRValue(choice.rgbResult)<<16)|(GetGValue(choice.rgbResult)<<8)|GetBValue(choice.rgbResult);
        Dispatch(Event::Color,{},rgb);
    }
    bool Dispatch(Event event,Point p={},int value=0){
        if(closing)return false;
        auto result=ffi::lens_shot_event(model.get(),event,p,value);
        if(result.flags&ffi::FinishText){
            EndText(true);
            if(result.flags&ffi::Again)result=ffi::lens_shot_event(model.get(),event,p,value);
        }
        const auto flags=result.flags;
        if(flags&ffi::Skip)return false;
        if(flags&ffi::CancelText)EndText(false);
        if(flags&ffi::Stop){Stop();return true;}
        if(flags&ffi::Choose){PickColor();return true;}
        if(flags&ffi::Release&&GetCapture()==window)ReleaseCapture();
        if(flags&ffi::Capture)SetCapture(window);
        if(flags&ffi::UpdateText)UpdateTextStyle();
        if(flags&ffi::ResizeText)ResizeTextEditor();
        if(flags&ffi::SyncSlider)SendMessageW(strokeSlider,TBM_SETPOS,TRUE,State().stroke);
        if(flags&ffi::SyncValue){
            updatingControls=true;
            SetWindowTextW(strokeValue,std::to_wstring(State().stroke).c_str());
            updatingControls=false;
        }
        if(result.edit.Valid())BeginText(result.edit);
        if(flags&ffi::Refresh)Refresh();
        else if(flags&ffi::Paint)Repaint();
        else if(result.dirty.Valid())Invalidate(result.dirty);
        if(result.output)Export(static_cast<Command>(result.output));
        return true;
    }
    void Paint(HDC dc,Rect dirty){
        if(!source.Valid())return;
        dirty=ffi::lens_shot_dirty(model.get(),dirty);
        if(!dirty.Valid())return;
        const auto selection=State().selection;
        if(!ffi::lens_shot_restore(ffi::Write(frame),ffi::Read(dimmed),ffi::Read(composed),dirty,selection))return;
        ffi::Mark pending{};
        if(ffi::lens_shot_mark(model.get(),-1,&pending))DrawMark(frame,&source,pending,selection);
        Gdiplus::Bitmap buffer(frame.width,frame.height,frame.width*4,PixelFormat32bppARGB,reinterpret_cast<BYTE*>(frame.pixels.data()));
        {Gdiplus::Graphics g(&buffer);
        g.SetClip(Gdiplus::Rect(dirty.left,dirty.top,dirty.Width(),dirty.Height()));
        g.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
        DrawOverlay(g,model.get(),dirty);
        }
        BITMAPINFO info{};info.bmiHeader.biSize=sizeof(BITMAPINFOHEADER);info.bmiHeader.biWidth=frame.width;info.bmiHeader.biHeight=-dirty.Height();
        info.bmiHeader.biPlanes=1;info.bmiHeader.biBitCount=32;info.bmiHeader.biCompression=BI_RGB;
        // Present a top-down view of just these rows, retaining the full stride.
        // Source Y is always zero, avoiding partial-DIB Y-origin ambiguity that
        // previously copied unrelated rows over toolbar icons and live strokes.
        const auto* rows=frame.pixels.data()+static_cast<std::size_t>(dirty.top)*frame.width;
        StretchDIBits(dc,dirty.left,dirty.top,dirty.Width(),dirty.Height(),dirty.left,0,dirty.Width(),dirty.Height(),rows,&info,DIB_RGB_COLORS,SRCCOPY);
    }
    bool Key(WPARAM key,bool fromControl=false){
        const Point modifiers{(GetKeyState(VK_CONTROL)&0x8000)!=0,(GetKeyState(VK_SHIFT)&0x8000)!=0};
        return Dispatch(fromControl?Event::ControlKey:Event::Key,modifiers,static_cast<int>(key));
    }
    void ControlCommand(HWND control,int notification){
        if(updatingControls||State().busy)return;
        if((notification==CBN_SELCHANGE||notification==CBN_SELENDOK)&&(control==fontChoice||control==fontSizeChoice||control==arrowChoice)){
            const bool dropped=SendMessageW(control,CB_GETDROPPEDSTATE,0,0)!=0;
            // An open list is still a tentative choice; Escape must cancel it.
            if(notification==CBN_SELCHANGE&&dropped)return;
            const auto index=SendMessageW(control,CB_GETCURSEL,0,0);if(index==CB_ERR)return;
            Dispatch(control==fontChoice?Event::Family:control==fontSizeChoice?Event::FontSize:Event::Arrow,{},static_cast<int>(index));
            if(!dropped)SetFocus(edit?edit:window);
            return;
        }
        if(control==edit&&notification==EN_CHANGE){ResizeTextEditor();return;}
        if(control==strokeValue&&notification==EN_CHANGE){
            wchar_t value[8]{};GetWindowTextW(control,value,8);if(!value[0])return;
            Dispatch(Event::Numeric,{},_wtoi(value));
        }
    }
    HCURSOR BrushCursor(){
        const int diameter=State().style.brush;
        if(brushCursor&&cursorDiameter==diameter)return brushCursor;
        if(brushCursor){DestroyCursor(brushCursor);brushCursor=nullptr;}
        ffi::Cursor mask{};ffi::lens_shot_brush_cursor(diameter,&mask);
        brushCursor=CreateCursor(instance,mask.size/2,mask.size/2,mask.size,mask.size,mask.andMask,mask.xorMask);
        cursorDiameter=diameter;
        return brushCursor?brushCursor:LoadCursorW(nullptr,IDC_CROSS);
    }
    static LRESULT CALLBACK Procedure(HWND hwnd,UINT message,WPARAM w,LPARAM l){
        auto* self=reinterpret_cast<Impl*>(GetWindowLongPtrW(hwnd,GWLP_USERDATA));
        if(message==WM_NCCREATE){self=static_cast<Impl*>(reinterpret_cast<CREATESTRUCTW*>(l)->lpCreateParams);self->window=hwnd;SetWindowLongPtrW(hwnd,GWLP_USERDATA,reinterpret_cast<LONG_PTR>(self));}
        if(!self)return DefWindowProcW(hwnd,message,w,l);
        try{
            switch(message){
            case WM_ERASEBKGND:return 1;
            case WM_MEASUREITEM:{auto* item=reinterpret_cast<MEASUREITEMSTRUCT*>(l);if(item&&item->CtlType==ODT_COMBOBOX){item->itemHeight=static_cast<UINT>(self->itemHeight);return TRUE;}break;}
            case WM_DRAWITEM:{auto* item=reinterpret_cast<DRAWITEMSTRUCT*>(l);if(item&&item->CtlType==ODT_COMBOBOX){self->DrawChoice(*item);return TRUE;}break;}
            case WM_PAINT:{PAINTSTRUCT ps{};auto dc=BeginPaint(hwnd,&ps);self->Paint(dc,{ps.rcPaint.left,ps.rcPaint.top,ps.rcPaint.right,ps.rcPaint.bottom});EndPaint(hwnd,&ps);return 0;}
            case WM_PRINTCLIENT:self->Paint(reinterpret_cast<HDC>(w),self->bounds);return 0;
            case WM_LBUTTONDOWN:
                if(!self->State().busy)SetFocus(hwnd);
                self->Dispatch(Event::Down,{GET_X_LPARAM(l),GET_Y_LPARAM(l)});return 0;
            case WM_LBUTTONUP:self->Dispatch(Event::Up,{GET_X_LPARAM(l),GET_Y_LPARAM(l)});return 0;
            case WM_MOUSEMOVE:self->Dispatch(Event::Motion,{GET_X_LPARAM(l),GET_Y_LPARAM(l)});return 0;
            case WM_RBUTTONUP:self->Dispatch(Event::RightClick);return 0;
            case WM_KEYDOWN:self->Key(w);return 0;
            case WM_COMMAND:
                if(l)self->ControlCommand(reinterpret_cast<HWND>(l),HIWORD(w));
                else if(LOWORD(w)>=ScreenshotEditor::CommandFirst&&LOWORD(w)<ScreenshotEditor::CommandFirst+CommandCount)
                    self->Dispatch(Event::Command,{},static_cast<int>(LOWORD(w)-ScreenshotEditor::CommandFirst));
                return 0;
            case WM_HSCROLL:
                if(!self->updatingControls&&l){
                    const HWND control=reinterpret_cast<HWND>(l);
                    if(control==self->strengthSlider||control==self->strokeSlider)
                        self->Dispatch(control==self->strengthSlider?Event::Strength:Event::Stroke,{},static_cast<int>(SendMessageW(control,TBM_GETPOS,0,0)));
                }return 0;
            case WM_MOUSEWHEEL:self->Dispatch(Event::Wheel,{},GET_WHEEL_DELTA_WPARAM(w));return 0;
            case WM_CTLCOLOREDIT:
                if(reinterpret_cast<HWND>(l)==self->edit){SetBkMode(reinterpret_cast<HDC>(w),TRANSPARENT);
                    POINT origin{};LPtoDP(reinterpret_cast<HDC>(w),&origin,1);
                    SetBrushOrgEx(reinterpret_cast<HDC>(w),origin.x,origin.y,nullptr);
                    const auto color=self->State().style.color;
                    SetTextColor(reinterpret_cast<HDC>(w),RGB((color>>16)&255,(color>>8)&255,color&255));
                    return reinterpret_cast<LRESULT>(self->editBackground?self->editBackground:GetStockObject(WHITE_BRUSH));}
                [[fallthrough]];
            case WM_CTLCOLORSTATIC:SetBkColor(reinterpret_cast<HDC>(w),self->limits.background);SetTextColor(reinterpret_cast<HDC>(w),self->limits.foreground);return reinterpret_cast<LRESULT>(GetStockObject(WHITE_BRUSH));
            case WM_LBUTTONDBLCLK:self->Dispatch(Event::DoubleClick,{GET_X_LPARAM(l),GET_Y_LPARAM(l)});return 0;
            case WM_CAPTURECHANGED:self->Dispatch(Event::CaptureLost);return 0;
            case WM_DISPLAYCHANGE:case WM_CLOSE:self->Stop();return 0;
            case WM_DPICHANGED:self->Dispatch(Event::Dpi,{},HIWORD(w));return 0;
            case WM_SETCURSOR:{
                POINT p{};GetCursorPos(&p);ScreenToClient(hwnd,&p);
                const LPCWSTR cursors[]{IDC_CROSS,IDC_ARROW,IDC_SIZENWSE,IDC_SIZENESW,IDC_SIZEWE,IDC_SIZENS,IDC_SIZEALL,IDC_IBEAM};
                const auto cursor=ffi::lens_shot_cursor(self->model.get(),{p.x,p.y});
                SetCursor(cursor==8?self->BrushCursor():LoadCursorW(nullptr,cursors[cursor]));return TRUE;}
            case WM_NCDESTROY:if(self->window==hwnd){self->window=nullptr;self->active=false;}SetWindowLongPtrW(hwnd,GWLP_USERDATA,0);break;
            }
        }catch(...){self->Stop();return 0;}
        return DefWindowProcW(hwnd,message,w,l);
    }
};
ScreenshotEditor::ScreenshotEditor(HINSTANCE i,EditorPorts p):impl_(std::make_unique<Impl>(i,std::move(p))){}
ScreenshotEditor::~ScreenshotEditor()=default;
bool ScreenshotEditor::Start(){try{return impl_->Start();}catch(...){impl_->Stop();return false;}}
void ScreenshotEditor::Stop(){impl_->Stop();}
bool ScreenshotEditor::Active()const{return impl_->active;}
HWND ScreenshotEditor::Handle()const{return impl_->window;}
Image ScreenshotEditor::Result()const{return impl_->Result();}
}
