#include "platform/windows/reminder/reminder_presenter.h"
#include "platform/windows/reminder/reminder_policy.h"
#include "platform/windows/widget_ui/window_layer_policy.h"
#include "platform/windows/widget_ui/direct_write_text.h"
#include <objidl.h>
#include <gdiplus.h>
#include <windowsx.h>
#include <algorithm>
#include <cstring>
#include <utility>

namespace lume::platform::windows {
namespace {
constexpr wchar_t kClass[] = L"LumeNativeReminder";
constexpr UINT kAction = WM_APP + 0x391;
namespace policy=reminder_policy;
policy::Key KeyOf(const ReminderNotice& item) noexcept {
    return {{item.taskId.data(),item.taskId.size()},item.reminderAt};
}
UINT MonitorDpi(HMONITOR monitor) {
    // Dynamically resolve to avoid adding a shcore import dependency.
    const auto library = LoadLibraryW(L"shcore.dll");
    UINT x = 96, y = 96;
    if (library) {
        using Query = HRESULT(WINAPI*)(HMONITOR, int, UINT*, UINT*);
        const auto address = GetProcAddress(library, "GetDpiForMonitor");
        Query query = nullptr;
        static_assert(sizeof(query)==sizeof(address));
        std::memcpy(&query,&address,sizeof(query));
        if (!query || FAILED(query(monitor, 0, &x, &y))) x = 96;
        FreeLibrary(library);
    }
    return x ? x : 96;
}
void Round(Gdiplus::Graphics& graphics, Gdiplus::RectF rect, float radius,
           Gdiplus::Color fill, Gdiplus::Color border = Gdiplus::Color(0,0,0,0)) {
    const float d = std::min({radius * 2.f, rect.Width, rect.Height});
    if (d <= 0) return;
    Gdiplus::GraphicsPath path;
    path.AddArc(rect.X, rect.Y, d, d, 180, 90);
    path.AddArc(rect.GetRight()-d, rect.Y, d, d, 270, 90);
    path.AddArc(rect.GetRight()-d, rect.GetBottom()-d, d, d, 0, 90);
    path.AddArc(rect.X, rect.GetBottom()-d, d, d, 90, 90);
    path.CloseFigure();
    Gdiplus::SolidBrush brush(fill); graphics.FillPath(&brush, &path);
    if (border.GetA()) { Gdiplus::Pen pen(border, 1.f); graphics.DrawPath(&pen, &path); }
}
// Rust supplies paths, bounds, styles and hit regions. Keep device objects
// and DirectWrite calls confined to the duration of one layered paint.
struct Painter {
    Gdiplus::Graphics& graphics;
    Gdiplus::GraphicsPath path;
    explicit Painter(Gdiplus::Graphics& target):graphics(target){}
    static void Emit(void* ctx,const policy::Command& cmd) noexcept {
        auto& self=*static_cast<Painter*>(ctx);
        auto& target=self.graphics;
        const auto& a=cmd.area;
        const auto& b=cmd.control;
        const Gdiplus::RectF rect{a.x,a.y,a.w,a.h};
        const Gdiplus::Color color(cmd.color);
        using policy::Op;
        switch(cmd.op){
        case Op::Round:Round(target,rect,cmd.size,color,Gdiplus::Color(cmd.border));break;
        case Op::Curve:self.path.AddBezier(a.x,a.y,a.w,a.h,b.x,b.y,b.w,b.h);break;
        case Op::Segment:self.path.AddLine(a.x,a.y,a.w,a.h);break;
        case Op::Stroke:{
            Gdiplus::Pen pen(color,cmd.size);pen.SetLineJoin(Gdiplus::LineJoinRound);
            target.DrawPath(&pen,&self.path);self.path.Reset();break;
        }
        case Op::Arc:{
            Gdiplus::Pen pen(color,cmd.size);pen.SetLineJoin(Gdiplus::LineJoinRound);
            target.DrawArc(&pen,rect,b.x,b.y);break;
        }
        case Op::Line:{
            Gdiplus::Pen pen(color,cmd.size);
            target.DrawLine(&pen,a.x,a.y,a.w,a.h);break;
        }
        case Op::Text:{
            direct_write::Style style;
            style.size=cmd.size;style.weight=static_cast<int>(cmd.weight);
            style.flags=DT_NOPREFIX|DT_END_ELLIPSIS|(cmd.multiline?DT_WORDBREAK:DT_SINGLELINE|DT_VCENTER);
            direct_write::Draw(target,std::wstring(cmd.text.ptr,cmd.text.size),rect,color,style);
            break;
        }
        }
    }
};
}

struct ReminderPresenter::Impl : std::enable_shared_from_this<Impl> {
    struct Entry : std::enable_shared_from_this<Entry> {
        std::weak_ptr<Impl> owner;
        ReminderNotice notice;
        HWND window = nullptr;
        UINT dpi = 96;
        bool ready=false;
        policy::Pointer pointer{};
        policy::Buttons buttons{};
    };
    HINSTANCE instance;
    Open open;
    Changed changed;
    std::function<bool()> allowed;
    ReminderAppearance appearance;
    std::vector<std::shared_ptr<Entry>> entries;
    ULONG_PTR graphicsToken = 0;
    bool stopped = false, layingOut = false, graphicsReady = false;

    Impl(HINSTANCE i, Open o, Changed c, std::function<bool()> a)
        : instance(i), open(std::move(o)), changed(std::move(c)), allowed(std::move(a)) {
        Gdiplus::GdiplusStartupInput input;
        graphicsReady = Gdiplus::GdiplusStartup(&graphicsToken, &input, nullptr) == Gdiplus::Ok;
        WNDCLASSEXW wc{}; wc.cbSize = sizeof(wc); wc.hInstance = instance;
        wc.lpfnWndProc = Proc; wc.lpszClassName = kClass;
        wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        RegisterClassExW(&wc);
    }
    ~Impl() { Stop(); if (graphicsReady) Gdiplus::GdiplusShutdown(graphicsToken); }
    struct Geometry : policy::Geometry {UINT dpi;};
    Geometry Bounds() const {
        RECT anchor = appearance.anchor;
        const auto monitor = IsRectEmpty(&anchor) ? MonitorFromPoint({0,0}, MONITOR_DEFAULTTOPRIMARY)
                                                  : MonitorFromRect(&anchor, MONITOR_DEFAULTTONEAREST);
        MONITORINFO info{}; info.cbSize = sizeof(info);
        if (!GetMonitorInfoW(monitor, &info)) SystemParametersInfoW(SPI_GETWORKAREA, 0, &info.rcWork, 0);
        const UINT dpi = MonitorDpi(monitor);
        const auto& a=info.rcWork;
        return {policy::lens_reminder_geometry(a.left,a.top,a.right,a.bottom,dpi),dpi};
    }
    void Layout() {
        if (stopped || layingOut) return;
        layingOut = true;
        const bool permitted = !allowed || allowed();
        const auto g = Bounds();
        for (std::size_t i=0; i<entries.size(); ++i) {
            const auto& entry = entries[i];
            if (!entry->window) continue;
            if (!permitted) { ShowWindow(entry->window, SW_HIDE); continue; }
            entry->dpi = g.dpi;
            const auto placement=policy::lens_reminder_place(g,i,entry->ready);
            SetWindowPos(entry->window,HWND_NOTOPMOST,g.x,placement.y,
                         g.width,g.height,SWP_NOACTIVATE|SWP_NOOWNERZORDER);
            ShowWindow(entry->window,placement.show?SW_SHOWNOACTIVATE:SW_HIDE);
            InvalidateRect(entry->window, nullptr, FALSE);
        }
        layingOut = false;
    }
    void Remove(const std::shared_ptr<Entry>& entry) {
        const auto found = std::find(entries.begin(),entries.end(),entry);
        if (found == entries.end()) return;
        entries.erase(found);
        if (entry->window) DestroyWindow(entry->window);
        Layout();
    }
    void Act(const std::shared_ptr<Entry>& entry, bool shouldOpen) {
        if (stopped || !entry->ready) return;
        // User callbacks may synchronously destroy the presenter or call Keep.
        // Proc holds both the entry and Impl alive until this dispatch returns.
        const auto callback = open;
        const auto taskId = entry->notice.taskId;
        if (shouldOpen && (!callback || !callback(taskId))) {
            // Opening may fail transiently (for example, while another editor
            // owns the calendar). Keep the notice and let the user try again.
            entry->pointer.pending=false;
            return;
        }
        if (stopped) return;
        Remove(entry);
        const auto notify = changed;
        if (notify) notify();
    }
    void Stop() {
        if (stopped) return;
        stopped = true;
        auto old = std::move(entries);
        for (const auto& entry : old) if (entry->window) DestroyWindow(entry->window);
        open = {}; changed = {};
    }
    static void PointerEvent(Entry& entry,policy::Event event,LPARAM lp){
        const auto plan=policy::lens_reminder_pointer(&entry.pointer,entry.buttons,event,
            GET_X_LPARAM(lp),GET_Y_LPARAM(lp),entry.dpi);
        if(plan.capture)SetCapture(entry.window);
        if(plan.release&&GetCapture()==entry.window)ReleaseCapture();
        if(plan.repaint)InvalidateRect(entry.window,nullptr,FALSE);
        if(plan.action)entry.pointer.pending=PostMessageW(entry.window,kAction,static_cast<WPARAM>(plan.action),0)!=FALSE;
    }
    bool Render(Entry& entry) {
        const auto dc = GetDC(entry.window);
        if (!dc) return false;
        RECT r{}; GetClientRect(entry.window,&r);
        if (r.right <= 0 || r.bottom <= 0) { ReleaseDC(entry.window,dc); return false; }
        BITMAPINFO info{}; info.bmiHeader.biSize=sizeof(BITMAPINFOHEADER);
        info.bmiHeader.biWidth=r.right; info.bmiHeader.biHeight=-r.bottom;
        info.bmiHeader.biPlanes=1; info.bmiHeader.biBitCount=32;
        void* pixels=nullptr;
        const auto bitmap=CreateDIBSection(dc,&info,DIB_RGB_COLORS,&pixels,nullptr,0);
        const auto memory=CreateCompatibleDC(dc);
        if (!bitmap || !memory) {
            if (bitmap) DeleteObject(bitmap);
            if (memory) DeleteDC(memory);
            ReleaseDC(entry.window,dc); return false;
        }
        const auto old=SelectObject(memory,bitmap);
        {
            // A premultiplied layered surface has no DWM frame or shadow. Only
            // the 22 DIP antialiased outline is transparent; the body is solid.
            Gdiplus::Bitmap image(r.right,r.bottom,r.right*4,PixelFormat32bppPARGB,static_cast<BYTE*>(pixels));
            Gdiplus::Graphics graphics(&image);
            graphics.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
            const float scale = static_cast<float>(entry.dpi)/96.f;
            graphics.ScaleTransform(scale,scale);
            const float width = static_cast<float>(r.right)/scale, height = static_cast<float>(r.bottom)/scale;
            const auto& notice=entry.notice;
            const policy::Card card{policy::View(notice.title),policy::View(notice.time),policy::View(notice.status),
                width,height,appearance.foreground,appearance.accent,entry.pointer.hover,entry.pointer.pressed};
            graphics.Clear(Gdiplus::Color(0,0,0,0));
            Painter painter(graphics);
            entry.buttons=policy::lens_reminder_draw(card,{&painter,Painter::Emit});
        }
        POINT origin{}; SIZE size{r.right,r.bottom};
        BLENDFUNCTION blend{AC_SRC_OVER,0,255,AC_SRC_ALPHA};
        const bool rendered = UpdateLayeredWindow(entry.window,dc,nullptr,&size,memory,&origin,0,&blend,ULW_ALPHA) != FALSE;
        SelectObject(memory,old); DeleteDC(memory); DeleteObject(bitmap);
        ReleaseDC(entry.window,dc);
        return rendered;
    }
    static LRESULT CALLBACK Proc(HWND window, UINT message, WPARAM wp, LPARAM lp) {
        if (message==WM_NCCREATE) {
            const auto entry=static_cast<Entry*>(reinterpret_cast<CREATESTRUCTW*>(lp)->lpCreateParams);
            entry->window=window; SetWindowLongPtrW(window,GWLP_USERDATA,reinterpret_cast<LONG_PTR>(entry));
        }
        const auto raw=reinterpret_cast<Entry*>(GetWindowLongPtrW(window,GWLP_USERDATA));
        if (!raw) return DefWindowProcW(window,message,wp,lp);
        const auto entry=raw->shared_from_this(); const auto self=entry->owner.lock();
        if (message==WM_NCDESTROY) {
            SetWindowLongPtrW(window,GWLP_USERDATA,0); entry->window=nullptr;
            return DefWindowProcW(window,message,wp,lp);
        }
        if (!self) return DefWindowProcW(window,message,wp,lp);
        switch (message) {
        case WM_MOUSEACTIVATE: return MA_NOACTIVATE;
        case WM_ERASEBKGND: return 1;
        case WM_PAINT: {
            PAINTSTRUCT paint{}; BeginPaint(window,&paint);
            self->Render(*entry); EndPaint(window,&paint); return 0;
        }
        case WM_DISPLAYCHANGE: case WM_SETTINGCHANGE: case WM_DPICHANGED: {
            if (self->layingOut) return 0;
            self->Layout();
            const auto notify=self->changed;
            if (notify) notify();
            return 0;
        }
        case WM_MOUSEMOVE: {
            PointerEvent(*entry,policy::Event::Move,lp);
            TRACKMOUSEEVENT track{sizeof(track),TME_LEAVE,window,0}; TrackMouseEvent(&track);
            SetCursor(LoadCursorW(nullptr,entry->pointer.hover?IDC_HAND:IDC_ARROW)); return 0;
        }
        case WM_MOUSELEAVE:PointerEvent(*entry,policy::Event::Leave,lp);return 0;
        case WM_LBUTTONDOWN:PointerEvent(*entry,policy::Event::Down,lp);return 0;
        case WM_LBUTTONUP:PointerEvent(*entry,policy::Event::Up,lp);return 0;
        case WM_CAPTURECHANGED:PointerEvent(*entry,policy::Event::CaptureLost,lp);return 0;
        case WM_CLOSE:PointerEvent(*entry,policy::Event::Close,lp);return 0;
        case kAction: self->Act(entry,wp==2); return 0;
        }
        return DefWindowProcW(window,message,wp,lp);
    }
};

ReminderPresenter::ReminderPresenter(HINSTANCE i, Open o, Changed c, std::function<bool()> a)
    : impl_(std::make_shared<Impl>(i,std::move(o),std::move(c),std::move(a))) {}
ReminderPresenter::~ReminderPresenter() { Shutdown(); }
std::size_t ReminderPresenter::Capacity() const {
    const auto self=impl_; return self->stopped ? 0 : self->Bounds().capacity;
}
bool ReminderPresenter::CanShow() const {
    const auto self=impl_;
    const auto capacity=self->stopped||!self->graphicsReady?0:self->Bounds().capacity;
    return policy::lens_reminder_available(self->stopped,self->graphicsReady,self->entries.size(),capacity);
}
bool ReminderPresenter::Show(const ReminderNotice& notice, const ReminderAppearance& appearance,
                             std::function<bool()> beforeShow, std::function<void()> presented) {
    const auto self=impl_;
    if (self->stopped || !self->graphicsReady || notice.taskId.empty()) return false;
    self->appearance=appearance; self->Layout();
    if(!policy::lens_reminder_available(self->stopped,self->graphicsReady,self->entries.size(),self->Bounds().capacity))return false;
    const auto existing=policy::lens_reminder_find(KeyOf(notice),self->entries.size(),self.get(),
        [](const void* ctx,std::size_t index)noexcept{return KeyOf(static_cast<const Impl*>(ctx)->entries[index]->notice);});
    if(existing<self->entries.size())return false;
    const auto entry=std::make_shared<Impl::Entry>(); entry->owner=self; entry->notice=notice;
    const auto g=self->Bounds(); entry->dpi=g.dpi;
    if (!CreateWindowExW(WS_EX_LAYERED|WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE,kClass,L"Lens 日程提醒",WS_POPUP,
        g.x,g.y,g.width,g.height,nullptr,nullptr,self->instance,entry.get())) return false;
    self->entries.push_back(entry);
    window_layer::Register(entry->window,window_layer::Kind::Popup);
    // Allocate and upload the layered surface while hidden. Creation alone does
    // not guarantee a paintable window; failed drawing must not consume a key.
    if (!self->Render(*entry)) { self->Remove(entry); return false; }
    bool accepted=false;
    try { accepted=beforeShow && beforeShow(); }
    catch (...) { self->Remove(entry); throw; }
    if (!accepted || self->stopped || !entry->window) { self->Remove(entry); return false; }
    // Attention can change inside the commit callback or rendering. A delivered
    // key may be consumed silently, but its hidden window must never reappear.
    if (self->allowed && !self->allowed()) { self->Remove(entry); return true; }
    entry->ready=true; self->Layout();
    if (presented && entry->window && IsWindowVisible(entry->window)) presented();
    return true;
}
void ReminderPresenter::UpdateAppearance(const ReminderAppearance& appearance) {
    const auto self=impl_; if (self->stopped) return; self->appearance=appearance; self->Layout();
}
void ReminderPresenter::Keep(const std::vector<ReminderNotice>& active) {
    const auto self=impl_; if (self->stopped) return;
    const auto snapshot=self->entries; bool removed=false;
    for (const auto& entry:snapshot) {
        const auto index=policy::lens_reminder_find(KeyOf(entry->notice),active.size(),active.data(),
            [](const void* ctx,std::size_t i)noexcept{return KeyOf(static_cast<const ReminderNotice*>(ctx)[i]);});
        if(index==active.size()){self->Remove(entry);removed=true;}
        else{entry->notice=active[index];if(entry->window)InvalidateRect(entry->window,nullptr,FALSE);}
    }
    const auto notify=self->changed; if (removed && notify) notify();
}
bool ReminderPresenter::HasVisible() const {
    const auto self=impl_; return std::any_of(self->entries.begin(),self->entries.end(),[](const auto& entry){return entry->window && IsWindowVisible(entry->window);});
}
std::size_t ReminderPresenter::Count() const { return impl_->entries.size(); }
HWND ReminderPresenter::Handle(std::size_t index) const { return index<impl_->entries.size()?impl_->entries[index]->window:nullptr; }
void ReminderPresenter::Shutdown() { const auto self=impl_; self->Stop(); }
}
