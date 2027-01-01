#include "platform/windows/material/acrylic_background.h"
#include "platform/windows/dock/launchpad_window.h"
#include "platform/windows/dock/dock_popup_bounds.h"
#include "platform/windows/widget_ui/window_layer_policy.h"
#include "platform/windows/lume_window_ids.h"
#include "platform/windows/dock/dock_sources.h"
#include "platform/windows/dock/dock_paint.h"
#include "platform/windows/dock/frame_clock.h"
#include "platform/windows/widget_ui/layered_surface.h"
#include "platform/windows/widget_ui/text_fit.h"
#include "platform/windows/organizer/organizer_text.h"
#include "platform/windows/organizer/organizer_drop_target.h"
#include "platform/windows/organizer/shell_drag.h"
#include "platform/windows/widget_ui/direct_write_edit.h"
#include "platform/windows/widget_ui/ui_font.h"
#include <windowsx.h>
#include <algorithm>
#include <cmath>
#include <cstdint>
#include "platform/windows/dock/launchpad_native.h"
#include <utility>
#include "platform/windows/ui_stall_trace.h"

namespace lume::platform::windows {
namespace {
constexpr const wchar_t* ClassName = lume::window_ids::LaunchpadClass;
// The dragged item's own layered window, as the Dock's icon reorder uses.
constexpr const wchar_t* DragGhostClass = L"LumeLaunchpadDragIcon";
constexpr UINT DesktopChanged = WM_APP + 0x7a1, PresentSearchMessage = WM_APP + 0x7a2, FrameMessage = WM_APP + 0x7a5,
              RewarmMessage = WM_APP + 0x7a6;
constexpr UINT_PTR CaretTimer = 0x7a3, RefreshTimer = 0x7a4, SearchTimer = 0x7a7;
// The live search field, whose first paint costs about a frame, takes over
// only once the opened panel has been still for a moment.
constexpr double SearchSettleSeconds = .12;
constexpr float LabelSize = 12, LabelHeight = 18;

template<class Action>
class ScopeExit {
public:
    explicit ScopeExit(Action action) : action_(std::move(action)) {}
    ScopeExit(const ScopeExit&) = delete;
    ScopeExit& operator=(const ScopeExit&) = delete;
    ~ScopeExit() { action_(); }
private:
    Action action_;
};
template<class Action> ScopeExit(Action) -> ScopeExit<Action>;

struct Dib {
    HDC dc = nullptr;
    HBITMAP bitmap = nullptr;
    HGDIOBJ previous = nullptr;
    std::uint32_t* pixels = nullptr;
    Dib(int width, int height) {
        dc = CreateCompatibleDC(nullptr);
        if (!dc) return;
        BITMAPINFO info{};
        info.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = -height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        void* bits = nullptr;
        bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &bits, nullptr, 0);
        if (bitmap) { previous = SelectObject(dc, bitmap); pixels = static_cast<std::uint32_t*>(bits); }
    }
    ~Dib() { if (previous) SelectObject(dc, previous); if (bitmap) DeleteObject(bitmap); if (dc) DeleteDC(dc); }
    Dib(const Dib&) = delete;
    Dib& operator=(const Dib&) = delete;
};
// The launchpad frame is already a premultiplied BGRA bitmap. A small
// separable box blur gives the collection overlay a genuine blurred backdrop
// without another window or a D2D effect graph.
WidgetBitmap Blur(const WidgetBitmap& source, int radius) {
    if (radius <= 0 || !source.width || !source.height ||
        source.pixels.size() != static_cast<std::size_t>(source.width) * source.height) return {};
    const dock_native::Size size{source.width,source.height};
    const auto out=dock_native::lens_launchpad_blur_size(size);
    WidgetBitmap result{out.width,out.height,{}};
    result.pixels.resize(static_cast<std::size_t>(out.width)*out.height);
    if (!dock_native::lens_launchpad_blur(dock::ffi::Span(source.pixels),size,radius,
                                           result.pixels.data(),result.pixels.size())) return {};
    return result;
}
void ClipRoundCorners(WidgetBitmap& frame, float radius) {
    dock_native::lens_launchpad_clip(frame.pixels.data(),frame.pixels.size(),{frame.width,frame.height},radius);
}
} // namespace

LaunchpadWindow::Layout LaunchpadWindow::LayoutFor(float width,float height,bool collection,int iconScale,bool maximized) {
    return dock_native::lens_launchpad_grid(width,height,collection,iconScale,maximized,false,MaximizeAvailable);
}
WidgetRect LaunchpadWindow::Cell(const Layout& layout,int index) {
    return dock_native::lens_launchpad_cell(&layout,index);
}
LaunchpadWindow::Layout LaunchpadWindow::PopupLayoutFor(float width,float height) {
    return dock_native::lens_launchpad_grid(width,height,true,100,false,true,MaximizeAvailable);
}
LaunchpadWindow::HitResult LaunchpadWindow::Hit(const Layout& layout,std::size_t count,int page,int pages,
                                               float x,float y,bool collection) {
    return dock_native::lens_launchpad_hit(&layout,count,page,pages,x,y,collection);
}

struct LaunchpadWindow::Impl {
    const bool compact;
    std::unique_ptr<dock_native::Launch,decltype(&dock_native::lens_launchpad_free)> animator{
        dock_native::lens_launchpad_new(),dock_native::lens_launchpad_free};
    dock_native::Status Motion() const { return dock_native::lens_launchpad_status(animator.get()); }
    HINSTANCE instance;
    LaunchpadPorts ports;
    HWND window = nullptr, search = nullptr;
    WNDPROC searchProcedure = nullptr;
    HFONT font = nullptr;
    unsigned dpi = 96, searchDpi = 0;
    bool visible = false, closing = false, frosted = false, transparent = false, acrylic = false, modal = false, composing = false, reducedMotion = false;
    bool searchPainting = false, searchPaintPending = false, searchShown = false, preparingSearch = false;
    bool searchTimerPending = false;
    // The live EDIT is shown and focused as the opening starts but draws
    // nothing yet (the panel draws its raster); the hand-off at rest then only
    // swaps pixels, instead of showing and activating a window mid-glide.
    bool searchMasked = false;
    bool presentedComposition=false;
    std::wstring presentedText;  // the EDIT text of the last PresentSearch
    bool collectionView = false, collectionClosing = false, collectionMoving = false, renaming = false, renameTile = false;
    int mainPage = 0, renamePage = 0;
    std::string mainQuery, renameQuery;
    std::string collectionId, dropCollectionId, renameId;
    std::wstring collectionTitle;
    OrganizerDropTarget dropTarget;
    bool caretVisible = true, itemsMoving = false, dirty = false;
    UINT caretInterval = 0;
    COLORREF matte = 0;
    ULONG watch = 0;
    int page = 0, hover = -1;
    HitKind hoverKind = HitKind::None;
    std::string query;
    std::wstring typed;  // keys pressed before the search field appears
    std::vector<dock::Entry> all, shown;
    // Final (fully open) window rectangle in screen pixels, and its size in DIPs.
    RECT final{};
    float width = 0, height = 0;
    int panelScale=100,iconScale=100;RECT dockAnchor{};
    bool maximized = false;
    bool Full() const { return MaximizeAvailable && maximized && !compact; }
    float Radius() const { return Full() ? 0.f : CornerRadius; }
    DockSpring collectionExpand;
    WidgetRect collectionFrom;
    std::shared_ptr<const WidgetBitmap> collectionBackground, collectionSharp;
    double lastFrame = 0, holdUntil = 0;
    std::uint32_t bitmapGeneration = 0;  // bumps whenever `bitmap` is re-rendered
    bool openingPainted = false;  // Show() has rendered the content the opening plays
    using DragSample = dock_native::TraceSample;
    dock_native::TraceStatus Trace() const {return dock_native::lens_launchpad_trace_status(animator.get());}
    double DragSampleStart(bool pending=false) const {
        const auto status=Trace();
        return status.active || (pending && status.pending) ? ui_stall::Now() : 0;
    }
    void BeginTrace() {
        const auto now=ui_stall::Now();
        DEVMODEW mode{};
        mode.dmSize=sizeof(mode);
        MONITORINFOEXW monitor{};
        monitor.cbSize=sizeof(monitor);
        const auto hz=GetMonitorInfoW(MonitorFromWindow(window,MONITOR_DEFAULTTONEAREST),&monitor) &&
            EnumDisplaySettingsW(monitor.szDevice,ENUM_CURRENT_SETTINGS,&mode) ? mode.dmDisplayFrequency : 0u;
        dock_native::lens_launchpad_trace_open(animator.get(),now,hz,reducedMotion);
    }
    static bool CpuTime(std::uint64_t& value) {
        FILETIME created{},exited{},kernel{},user{};
        if(!GetThreadTimes(GetCurrentThread(),&created,&exited,&kernel,&user))return false;
        value=(static_cast<ULONGLONG>(kernel.dwHighDateTime)<<32)+kernel.dwLowDateTime+
              (static_cast<ULONGLONG>(user.dwHighDateTime)<<32)+user.dwLowDateTime;
        return true;
    }
    void StartDragDiagnostics() {
        if(!ui_stall::HasLogPath())return;
        dock_native::TraceStart start{ui_stall::Now(),0,shown.size(),PageRange(),page,dpi,bitmap.width,bitmap.height,
            false,frosted,compact,collectionView,reducedMotion};
        start.timed=CpuTime(start.cpu);
        dock_native::lens_launchpad_trace_drag(animator.get(),start);
    }
    void RecordDragSample(DragSample sample,double ms,double x=0,double y=0) const {
        dock_native::lens_launchpad_trace_sample(animator.get(),sample,ms,x,y);
    }
    void FinishDragDiagnostics(const char* outcome) {
        dock_native::lens_launchpad_trace_finish(animator.get(),dock::ffi::Bytes(outcome));
    }
    void FlushDragDiagnostics() {
        if(!Trace().pending)return;
        const auto now=ui_stall::Now();
        std::uint64_t cpu=0;
        const bool timed=CpuTime(cpu);
        const auto r=dock_native::lens_launchpad_trace_report(animator.get(),false,now,cpu,timed);
        if(r.text.len)ui_stall::Report("launchpad-drag",r.start,r.refresh,{},std::string(r.text.data,r.text.len));
    }
    void TraceFrame() {
        if(Trace().opening)RecordDragSample(DragSample::OpenFrame,ui_stall::Now());
    }
    void ReportOpen() {
        const auto r=dock_native::lens_launchpad_trace_report(animator.get(),true,0.,0,false);
        if(r.text.len)ui_stall::Report("launchpad-open",r.start,r.refresh,std::string(r.text.data,r.text.len));
    }
    // Set while a hidden prepare pass paints: the glass is warmed at opacity 0
    // so its last committed frame cannot flash at full strength when the
    // window is later shown, before the first opening frame is rendered.
    bool preparing = false;
    // The glass worker tears its scene down when its owner hides after being
    // shown, and rebuilding it on the next open takes long enough that the
    // icons fade in before the glass. After each close the glass is released
    // and prepared again on the hidden window, as before the first open.
    bool rewarm = false;
    RECT lastDock{};
    // Dragging (indices into `shown`).
    bool refreshPending = false;
    dock_native::DragStatus Gesture() const { return dock_native::lens_launchpad_drag_status(animator.get()); }
    bool Dragging() const { return Gesture().dragged >= 0; }
    void ResetGesture() {
        if (dock_native::lens_launchpad_drag_reset(animator.get()) && ports.leaveOutside) ports.leaveOutside();
    }
    std::unique_ptr<WidgetCanvas> canvas;
    WidgetBitmap bitmap;
    std::unique_ptr<WidgetCanvas> animationCanvas;
    LayeredSurface animationSurface;
    std::shared_ptr<const WidgetBitmap> animationSource, searchFrame;
    std::unique_ptr<Dib> searchBlack, searchWhite;
    int searchWidth = 0, searchHeight = 0;
    LayeredSurface surface;
    // While the glass presents the panel the window shows this instead: every
    // pixel at alpha 1 and full window opacity, invisible yet hit-testable.
    // (A window opacity of 1 makes Windows treat every pixel as transparent to
    // the pointer: wheel, clicks and drags fell through to the desktop.)
    LayeredSurface hitSurface;
    bool ComposeHitSurface(POINT at, SIZE size) {
        if ((hitSurface.Width() != bitmap.width || hitSurface.Height() != bitmap.height) &&
            !hitSurface.Fill(bitmap.width, bitmap.height, 0x01000000u)) return false;
        return hitSurface.Compose(window, at, size, {}, 255);
    }
    void ReleaseAnimationFrames() {
        // The scaling canvas holds a reference to its last input as well as
        // a decoded copy. Retire the entire group only after a spring settles.
        animationCanvas.reset();
        animationSource.reset();
        animationSurface.Release();
    }
    void ReleaseHiddenFrames() {
        // Keep the warm glass, factories, text layouts and native search edit.
        // Show paints anew. The WIC target can retain large collection images
        // through the last frame's Direct2D cache, even after the UI drops them.
        ReleaseAnimationFrames();
        if (canvas) canvas->ReleaseSurface();
        if (!searchPainting) {
            searchBlack.reset();
            searchWhite.reset();
            searchFrame.reset();
            searchWidth = searchHeight = 0;
        }
        hitSurface.Release();
        surface.Release();
        bitmap = {};
        collectionSharp.reset();
        collectionBackground.reset();
        lastMaterial.contentPixels = nullptr;
        lastMaterial.timeline = nullptr;
    }
    // The dragged item follows the pointer in its own topmost layered window:
    // inside the panel it is no longer clipped by the client edge, and over the
    // Dock it stays above it. Present once per gesture, then only move it.
    HWND ghost = nullptr;
    std::unique_ptr<WidgetCanvas> ghostCanvas;
    LayeredSurface ghostSurface;
    float ghostSize = 0;
    bool ghostPlaced = false;
    WidgetMaterialRuntime material;
    LumeMaterialParameters lastMaterial{};
    bool GlassReady() const {
        return !transparent && !acrylic && material.State()==WidgetMaterialState::Ready;
    }
    static dock_native::Clock Sample(double ahead=0) {
        LARGE_INTEGER now{},frequency{};
        QueryPerformanceCounter(&now);
        QueryPerformanceFrequency(&frequency);
        return {now.QuadPart,frequency.QuadPart,ahead};
    }
    double RefreshMs() const {
        DEVMODEW mode{};
        mode.dmSize = sizeof(mode);
        MONITORINFOEXW monitor{};
        monitor.cbSize = sizeof(monitor);
        return GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &monitor) &&
                EnumDisplaySettingsW(monitor.szDevice, ENUM_CURRENT_SETTINGS, &mode) && mode.dmDisplayFrequency > 1
            ? 1000.0 / mode.dmDisplayFrequency : 1000.0 / 60;
    }
    FrameClock clock;
    Impl(HINSTANCE i, LaunchpadPorts p, Presentation presentation)
        : compact(presentation == Presentation::CollectionPopup), instance(i), ports(std::move(p)) {}
    ~Impl() { Stop(); }
    Layout CurrentLayout() const { return compact ? PopupLayoutFor(width, height) : LayoutFor(width, height, collectionView,iconScale,Full()); }
    WidgetRect TitleField() const { return compact ? CurrentLayout().search : WidgetRect{width / 2 - 120, height - 44, 240, 30}; }
    bool SearchReady() const {
        return visible && !closing && !renaming && !Motion().opening && !collectionMoving && !collectionClosing &&
               (!collectionView || !compact);
    }
    WidgetRect IconArea(WidgetRect cell) const {
        return dock_native::lens_launchpad_icon(cell,compact?100:iconScale);
    }
    WidgetRect CollectionPanel() const {
        const auto layout=CurrentLayout();
        return dock_native::lens_launchpad_collection(collectionFrom,&layout,collectionExpand.value);
    }
    dock_native::PageRange PageRange() const {
        const auto layout = CurrentLayout();
        return dock_native::lens_launchpad_page(&layout,shown.size(),page);
    }
    int PageSize() const { return PageRange().size; }
    int Pages() const { return PageRange().pages; }
    std::size_t PageItemCount() const { return PageRange().count; }
    // Borrow page indices for each synchronous paint. A path, folder or its
    // preview icons need not be copied to animate a moving insertion gap.
    mutable std::vector<std::size_t> pageSlots;
    const std::vector<std::size_t>& PageSlots() const {
        const auto range=PageRange();
        pageSlots.resize(range.count);
        const auto count=dock_native::lens_launchpad_projection(animator.get(),nullptr,
            collectionView,range.start,pageSlots.data(),pageSlots.size());
        pageSlots.resize(count);
        return pageSlots;
    }
    std::vector<dock::Entry> CopyEntries(const std::vector<std::size_t>& slots) const {
        const double traceStarted = DragSampleStart(true);
        auto traceSample = ScopeExit([this, traceStarted] {
            if (traceStarted) RecordDragSample(DragSample::Preview, ui_stall::Now() - traceStarted);
        });
        if (traceStarted) RecordDragSample(DragSample::Copy, static_cast<double>(slots.size()));
        std::vector<dock::Entry> entries;
        entries.reserve(slots.size());
        for (const auto index:slots) entries.push_back(shown[index]);
        return entries;
    }
    std::vector<dock::Entry> PageEntries() const { return CopyEntries(PageSlots()); }
    float Scale() const { return Motion().scale; }
    bool EnsureGhost() {
        if (ghost) return true;
        WNDCLASSEXW wc{};
        wc.cbSize = sizeof(wc);
        wc.hInstance = instance;
        wc.lpfnWndProc = DefWindowProcW;
        wc.lpszClassName = DragGhostClass;
        if (!RegisterClassExW(&wc) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) return false;
        ghost = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST,
                                DragGhostClass, L"", WS_POPUP, 0, 0, 1, 1, nullptr, nullptr, instance, nullptr);
        if (!ghost) return false;
        window_layer::Register(ghost,window_layer::Kind::Popup,window);
        ghostCanvas = std::make_unique<WidgetCanvas>();
        return true;
    }
    // Render the dragged icon once per gesture; moving it only repositions the
    // window, so a drag costs one small layered update per pointer message
    // instead of a full panel render per frame.
    bool PresentGhost() {
        const auto dragged = Gesture().dragged;
        if (dragged < 0 || !EnsureGhost() || dragged!=Gesture().dragged || static_cast<std::size_t>(dragged)>=shown.size()) return false;
        ghostPlaced = false;
        const auto& entry = shown[static_cast<std::size_t>(dragged)];
        const auto cell = Cell(CurrentLayout(), dragged % PageSize());
        ghostSize = IconArea(cell).width * 1.12f;
        const float padding = 6, side = ghostSize + padding * 2;
        if (!ghostCanvas->Begin(side, side, dpi)) return false;
        const WidgetRect icon{padding, padding, ghostSize, ghostSize};
        dock_native::Paint target(*ghostCanvas);
        if (!entry.collection && ports.icon) target.images[0]=ports.icon(entry.path);
        dock_native::lens_dock_ghost(&target.sink,icon,{},false,true,entry.collection);
        return ghostCanvas->Finish(ghostSurface);
    }
    void MoveGhost() {
        const double traceStarted = DragSampleStart();
        auto traceSample = ScopeExit([this, traceStarted] {
            if (traceStarted) RecordDragSample(DragSample::GhostMove, ui_stall::Now() - traceStarted);
        });
        const auto gesture=Gesture();
        if (!ghost || gesture.dragged < 0) return;
        POINT origin{static_cast<LONG>(std::lround(gesture.left * dpi / 96)) - MulDiv(6,static_cast<int>(dpi),96),
                     static_cast<LONG>(std::lround(gesture.top * dpi / 96)) - MulDiv(6,static_cast<int>(dpi),96)};
        ClientToScreen(window, &origin);
        if (!ghostPlaced) {
            if (!ghostSurface.PresentCurrent(ghost, &origin)) return;
            ghostPlaced = true;
            // Registration clears legacy TOPMOST. Lift the drag image above
            // its active launchpad within the ordinary application band.
            SetWindowPos(ghost,HWND_TOP,0,0,0,0,
                SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE|SWP_NOOWNERZORDER|SWP_SHOWWINDOW);
            return;
        }
        // Moving an already presented layered window reuses its pixels; a
        // per-message UpdateLayeredWindow would re-upload and sync the
        // compositor on every pointer sample.
        SetWindowPos(ghost, nullptr, origin.x, origin.y, 0, 0,
                     SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW);
    }
    void HideGhost() {
        if (ghost) ShowWindow(ghost, SW_HIDE);
        if (ghostCanvas) ghostCanvas->ReleaseSurface();
        ghostSurface.Release();
        ghostPlaced = false;
    }
    void DestroyGhost() {
        HideGhost();
        if (ghost) { const auto old = ghost; ghost = nullptr; DestroyWindow(old); }
        ghostCanvas.reset();
        ghostSurface.Release();
        ghostSize = 0;
        ghostPlaced = false;
    }
    bool Create() {
        if (window) return true;
        WNDCLASSEXW wc{};
        wc.cbSize = sizeof(wc);
        wc.hInstance = instance;
        wc.lpfnWndProc = Procedure;
        wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        wc.lpszClassName = compact ? lume::window_ids::CollectionPopupClass : ClassName;
        if (!RegisterClassExW(&wc) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) return false;
        window = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW, wc.lpszClassName, compact ? L"Lens 收纳" : L"Lens 启动台", WS_POPUP,
                                 0, 0, 1, 1, nullptr, nullptr, instance, this);
        if (!window) return false;
        window_layer::Register(window,window_layer::Kind::Popup);
        // Drop files or Windows shell items onto a collection or the flat grid.
        // The target is attached to this window only; it never touches Explorer.
        dropTarget.Attach(window,
            [this](const OrganizerDropFeedback& feedback) { DropFeedback(feedback); },
            [this](const std::vector<std::string>& paths, POINT point) { return DropExternal(paths, point); },
            true);
        canvas = std::make_unique<WidgetCanvas>();
        return true;
    }
    void Filter() {
        // An IME commit can arrive during capture. Keep the drag's source
        // stable until EndDrag releases it, then refresh with the new query.
        if (Dragging()) { refreshPending = true; return; }
        shown = ports.filter ? ports.filter(all, query) : all;
        std::vector<unsigned char> flags;
        flags.reserve(shown.size());
        for (const auto& entry:shown)
            flags.push_back(!entry.collection ? 0 : entry.collectionId.empty() ? 1 : 2);
        dock_native::lens_launchpad_catalog(animator.get(),dock::ffi::Span(flags));
        page = std::clamp(page, 0, Pages() - 1);
        hover = -1;
    }
    void Refresh() {
        if (collectionClosing) return;
        // A desktop change during a drag must not renumber the items under the
        // pointer; apply it once the drag ends.
        if (Dragging()) { refreshPending = true; return; }
        all = ports.entries ? ports.entries() : std::vector<dock::Entry>{};
        Filter();
    }
    void SetCollectionView(std::string id, std::string title) {
        using dock_native::Folder;
        const auto action=dock_native::lens_launchpad_folder(compact,!id.empty(),id==collectionId,collectionView,collectionClosing,visible);
        if (action==Folder::Popup) {
            const bool changed = collectionId != id;
            collectionId = std::move(id); collectionTitle = OrganizerWide(title);
            collectionView = true; collectionClosing = false; collectionExpand = {1, 0};
            if (changed) { page = 0; query.clear(); }
            Refresh();
            if (visible) { Animate(); Paint(); }
            return;
        }
        if (action==Folder::Title) {
            collectionTitle = OrganizerWide(title);
            Refresh();
            if (visible) Paint();
            return;
        }
        if (action==Folder::Close) {
            collectionClosing = true;
            FreezeSearch();
            SetFocus(window);
            Animate();
            if (reducedMotion) FinishCollectionClose();
            Paint();
            return;
        }
        const bool opening=action==Folder::Open;
        if (opening) {
            mainPage = page; mainQuery = query;
            FreezeSearch();
            Paint(); // Include the exact input text in the collection backdrop.
            collectionSharp = std::make_shared<const WidgetBitmap>(bitmap);
            // Snapshot the main grid before switching content. The expanded
            // collection is drawn over this genuinely blurred frame.
            auto blurred = Blur(bitmap, std::max(1, MulDiv(20, static_cast<int>(dpi), 96)));
            collectionBackground = blurred.pixels.empty()
                ? nullptr : std::make_shared<const WidgetBitmap>(std::move(blurred));
            collectionExpand = {0, 0};
            collectionFrom = {width / 2, height / 2, 1, 1};
            const auto mainLayout = LayoutFor(width, height, false,iconScale);
            const auto entries = PageEntries();
            for (std::size_t i = 0; i < entries.size(); ++i) {
                if (!entries[i].collection || entries[i].collectionId != id) continue;
                const auto cell = Cell(mainLayout, static_cast<int>(i));
                collectionFrom = IconArea(cell);
                break;
            }
        } else if (action==Folder::Clear) {
            collectionBackground.reset();
            collectionSharp.reset();
            collectionExpand = {0, 0};
            collectionFrom = {};
        }
        collectionId = std::move(id);
        collectionClosing = false;
        collectionView = !collectionId.empty();
        collectionTitle = OrganizerWide(title);
        if (search) ShowWindow(search, SW_HIDE);
        searchShown = searchMasked = false;
        renaming = false;
        renameTile = false;
        renameId.clear();
        query.clear();
        typed.clear();
        page = 0;
        if (search) {
            preparingSearch = true;
            SetWindowTextW(search, L"");
            preparingSearch = false;
            PositionSearch();
            PresentSearch();
        }
        Refresh();
        if (visible) {
            SetFocus(window);
            collectionMoving = opening && !reducedMotion;
            if (reducedMotion) collectionExpand = {collectionView ? 1.f : 0.f, 0};
            Animate();
            Paint();
            if (SearchReady()) BeginSearch();
        }
    }
    void FinishCollectionClose() {
        collectionClosing = collectionView = collectionMoving = false;
        collectionId.clear(); collectionTitle.clear();
        collectionExpand = {}; collectionFrom = {};
        collectionBackground.reset(); collectionSharp.reset();
        query = mainQuery; page = mainPage;
        Refresh();
        if (search) {
            preparingSearch = true;
            SetWindowTextW(search, OrganizerWide(query).c_str());
            preparingSearch = false;
            PositionSearch();
            PresentSearch();
        }
    }
    // The tile label is where a desktop-style inline rename belongs. Reuse the
    // native EDIT and move it over that label instead of the top search field.
    void PositionRename() {
        if (!search || !window) return;
        const auto layout = CurrentLayout();
        const auto entries = PageEntries();
        int index = -1;
        for (std::size_t i = 0; i < entries.size(); ++i)
            if (entries[i].collection && entries[i].collectionId == renameId) { index = static_cast<int>(i); break; }
        if (index < 0) { PositionSearch(); return; }
        const auto cell = Cell(layout, index);
        const auto icon=IconArea(cell);
        const WidgetRect r{cell.x+4,icon.y+icon.height+6,cell.width-8,LabelHeight};
        const float scale = static_cast<float>(dpi) / 96;
        SetWindowPos(search, nullptr, final.left + static_cast<int>(r.x * scale),
                     final.top + static_cast<int>(r.y * scale),
                     static_cast<int>(r.width * scale), static_cast<int>(r.height * scale),
                     SWP_NOACTIVATE | SWP_NOZORDER);
        if (searchDpi != dpi) {
            searchDpi = dpi;
            const auto replacement = CreateFontW(-MulDiv(static_cast<int>(LabelSize), static_cast<int>(dpi), 96), 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE,
                                                 DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY,
                                                 DEFAULT_PITCH, ui_font::Family(L"搜索"));
            if (replacement) {
                SendMessageW(search, WM_SETFONT, reinterpret_cast<WPARAM>(replacement), FALSE);
                if (font) DeleteObject(font);
                font = replacement;
            }
        }
        if (searchShown) RequestSearchPaint();
    }
    void BeginRename(std::string id, std::string title) {
        if (renaming) EndRename(false);
        if (id.empty() || !PrepareSearch()) return;
        renameQuery = query;
        renamePage = page;
        renameId = std::move(id);
        renameTile = !collectionView;
        renaming = true;
        SetWindowLongPtrW(search, GWL_STYLE, (GetWindowLongPtrW(search, GWL_STYLE) & ~(ES_CENTER | ES_RIGHT)) | ES_CENTER);
        searchDpi = 0;
        preparingSearch = true;
        const bool set = SetWindowTextW(search, OrganizerWide(title).c_str()) != FALSE;
        preparingSearch = false;
        if (!set) { EndRename(false); return; }
        typed.clear();
        searchShown = true;
        if (renameTile) PositionRename();
        else PositionSearch();
        Paint();
        ShowWindow(search, SW_SHOW);
        SetFocus(search);
        SendMessageW(search, EM_SETSEL, 0, -1);
    }
    void EndRename(bool commit) {
        if (!renaming) return;
        const auto title = OrganizerUtf8(SearchText());
        const auto id = renameId;
        // The rename callback can refresh/reset the collection view. Preserve
        // navigation locally and restore the reused search EDIT afterwards.
        const auto previousQuery = renameQuery;
        const int previousPage = renamePage;
        searchShown = searchMasked = false;
        if (search) ShowWindow(search, SW_HIDE);
        if (commit && !title.empty() && !id.empty() && ports.rename) ports.rename(id, title);
        renaming = false;
        renameTile = false;
        renameId.clear();
        renameQuery.clear();
        query = previousQuery;
        page = previousPage;
        Refresh();
        if (search) {
            preparingSearch = true;
            SetWindowTextW(search, OrganizerWide(query).c_str());
            preparingSearch = false;
            SetWindowLongPtrW(search, GWL_STYLE, GetWindowLongPtrW(search, GWL_STYLE) & ~(ES_CENTER | ES_RIGHT));
            SendMessageW(search, EM_SETSEL, 0, 0);
            searchDpi = 0;
            PositionSearch();
        }
        if (visible) {
            if (!collectionView || !compact) BeginSearch();
            else SetFocus(window);
        }
        Paint();
    }
    std::string CollectionAt(POINT client) const {
        if (collectionView) return collectionId;
        const float x = static_cast<float>(client.x) * 96 / dpi / Scale();
        const float y = static_cast<float>(client.y) * 96 / dpi / Scale();
        const auto hit = Hit(CurrentLayout(), PageItemCount(), page, Pages(), x, y, false);
        if (hit.kind != HitKind::Item || hit.index < 0) return {};
        const auto items = PageEntries();
        if (static_cast<std::size_t>(hit.index) >= items.size()) return {};
        const auto& entry = items[static_cast<std::size_t>(hit.index)];
        return entry.collection ? entry.collectionId : std::string{};
    }
    void DropFeedback(const OrganizerDropFeedback& feedback) {
        const auto id = feedback.phase != OrganizerDropFeedback::Phase::Leave && feedback.supported
            ? CollectionAt(feedback.point) : std::string{};
        if (id != dropCollectionId) {
            dropCollectionId = id;
            Paint();
        }
    }
    bool DropExternal(const std::vector<std::string>& paths, POINT client) {
        const auto id = CollectionAt(client);
        dropCollectionId.clear();
        Paint();
        if (!id.empty() && ports.dropIntoCollection) return ports.dropIntoCollection(paths, id);
        return ports.dropPaths ? ports.dropPaths(paths) : false;
    }
    dock::Edge dockEdge = dock::Edge::Bottom;
    bool Geometry(RECT dockBounds){
        MONITORINFO info{};
        info.cbSize = sizeof(info);
        if (!GetMonitorInfoW(MonitorFromRect(&dockBounds, MONITOR_DEFAULTTOPRIMARY), &info)) return false;
        if (!visible&&!closing) SetWindowPos(window, nullptr, info.rcWork.left, info.rcWork.top, 1, 1, SWP_NOACTIVATE | SWP_NOZORDER);
        dpi = GetDpiForWindow(window);
        if (!dpi) dpi = 96;
        const auto bounds = dock_native::lens_launchpad_bounds(info.rcWork,dockBounds,dockEdge,dpi,compact,Full(),panelScale);
        if (IsRectEmpty(&bounds)) return false;
        final = bounds;
        width = static_cast<float>(bounds.right - bounds.left) * 96 / dpi;
        height = static_cast<float>(bounds.bottom - bounds.top) * 96 / dpi;
        dockAnchor = dockBounds;
        return true;
    }
    bool SetAppearance(int nextPanel,int nextIcon){
        if(nextPanel<dock::MinLaunchpadScale||nextPanel>dock::MaxLaunchpadScale||
           nextIcon<dock::MinLaunchpadIconScale||nextIcon>dock::MaxLaunchpadIconScale)return false;
        if(panelScale==nextPanel&&iconScale==nextIcon)return true;
        const int oldPanel=panelScale,oldIcon=iconScale;panelScale=nextPanel;iconScale=nextIcon;
        if(!window)return true;
        if(!Geometry(dockAnchor)){panelScale=oldPanel;iconScale=oldIcon;return false;}
        if(Dragging()){FinishDragDiagnostics("appearance-changed");FlushDragDiagnostics();ResetGesture();if(GetCapture()==window)ReleaseCapture();}
        collectionSharp.reset();collectionBackground.reset();dock_native::lens_launchpad_reset_tiles(animator.get());
        page=std::clamp(page,0,Pages()-1);
        if(!visible)return true;
        PositionSearch();return Paint();
    }
    bool SetMaximized(bool next){
        if constexpr(!MaximizeAvailable)return true;
        if(compact||maximized==next)return true;
        maximized=next;
        if(!window)return true;
        if(!Geometry(dockAnchor)){maximized=!next;Geometry(dockAnchor);return false;}
        if(Dragging()){FinishDragDiagnostics("maximize-changed");FlushDragDiagnostics();ResetGesture();if(GetCapture()==window)ReleaseCapture();}
        collectionSharp.reset();collectionBackground.reset();dock_native::lens_launchpad_reset_tiles(animator.get());
        hoverKind=HitKind::None;hover=-1;
        page=std::clamp(page,0,Pages()-1);
        if(!visible)return true;
        PositionSearch();return Paint();
    }
    bool Show(RECT dockBounds, bool nextFrosted, bool nextTransparent, bool prepareOnly, dock::Edge edge, bool nextAcrylic) {
        if (!Create()) return false;
        if (prepareOnly && (visible || closing)) return true;
        FinishDragDiagnostics("reopened");
        FlushDragDiagnostics();
        frosted = nextFrosted;
        transparent = nextTransparent;
        acrylic = nextAcrylic;
        if ((transparent || acrylic) && material.State() != WidgetMaterialState::Detached) material.Detach();
        dockEdge = edge;
        BOOL animate = TRUE;
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &animate, 0);
        reducedMotion = !animate;
        if(!Geometry(dockBounds))return false;
        lastDock = dockBounds;
        if (!prepareOnly) rewarm = true;
        openingPainted = false;
        const auto sample=Sample(closing && Motion().closing ? RefreshMs() : 0);
        const bool resume=dock_native::lens_launchpad_open(animator.get(),sample,closing,
            prepareOnly,transparent,reducedMotion,GlassReady());
        if (!closing) {query.clear(); typed.clear(); page=0;}
        closing = false;
        ResetGesture();
        Refresh();
        visible = true;
        // A warm material starts on the next frame. Cold capture gets a bounded
        // readiness window, with no compulsory three-frame/90ms delay.
        holdUntil = AnimationSeconds() + .12;
        searchShown = searchMasked = false;
        if (search) ShowWindow(search, SW_HIDE);
        // Initialize the native edit and its first bitmap before any opening
        // frame is visible, instead of blocking the spring's last frame.
        preparing = prepareOnly;
        const bool painted = PrepareSearch() && Paint();
        preparing = false;
        if (!painted) { DestroySearch(); Finish(); return false; }
        openingPainted = true;
        if (resume) { dock_native::lens_launchpad_resume(animator.get(),Sample()); Compose(); }
        if (prepareOnly) {
            // Glass attached to a hidden owner idles until the first Show.
            visible = false;
            dock_native::lens_launchpad_settle(animator.get(),true);
            ReleaseHiddenFrames();
            return true;
        }
        SetWindowPos(window, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        ShowWindow(window, SW_SHOW);
        holdUntil = AnimationSeconds() + .12;
        SetForegroundWindow(window);
        SetFocus(window);
        if (!reducedMotion && search) {
            // Show and activate the (still blank) live EDIT now, while the
            // first frame is held: showing it at rest cost two to three frames.
            // Blank it before it is shown: it still holds the fully drawn
            // placeholder from preparing (or the last close), and DWM could show
            // that for a frame ahead of the panel.
            searchMasked = true;
            PresentSearch();
            ShowWindow(search, SW_SHOW);
            SetFocus(search);
        }
        watch = dock_sources::WatchDesktop(window, DesktopChanged);
        BeginTrace();
        if (reducedMotion && !BeginSearch()) { Hide(); return false; }
        Animate();
        if (ports.visibility) ports.visibility();
        return true;
    }
    void Hide() {
        if (!visible) return;
        const bool tracingDrag = Trace().active;
        FinishDragDiagnostics("hidden");
        if (tracingDrag) FlushDragDiagnostics();
        dock_native::lens_launchpad_close(animator.get(),window && GlassReady());
        HideGhost();
        FreezeSearch();
        // Retain the same text/selection as the live EDIT throughout closing.
        Paint();
        visible = false;
        closing = true;
        ResetGesture();
        renaming = false;
        renameTile = false;
        renameId.clear();
        if (collectionView) {
            collectionView = false;
            collectionId.clear();
            collectionTitle.clear();
            if (ports.back) ports.back();
        }
        if (GetCapture() == window) ReleaseCapture();
        dock_sources::StopWatching(watch);
        watch = 0;
        if (window) KillTimer(window, RefreshTimer);
        if (reducedMotion || !window) Finish();
        else Animate();
        if (ports.visibility) ports.visibility();
    }
    // Ends a close: hides the window and releases the glass.
    void Finish() {
        FinishDragDiagnostics("closed");
        FlushDragDiagnostics();
        dock_native::lens_launchpad_settle(animator.get(),true);
        closing = false;
        visible = false;
        clock.Pause();
        if (window) ShowWindow(window, SW_HIDE);
        hover = -1;
        hoverKind = HitKind::None;
        ReleaseHiddenFrames();
        if (window && std::exchange(rewarm, false)) PostMessageW(window, RewarmMessage, 0, 0);
    }
    void Stop() {
        FinishDragDiagnostics("stopped");
        FlushDragDiagnostics();
        rewarm = false;
        const bool was = visible;
        visible = false;
        renaming = false;
        renameTile = false;
        renameId.clear();
        dock_sources::StopWatching(watch);
        watch = 0;
        DestroySearch();
        Finish();
        material.Detach();
        dropTarget.Detach();
        DestroyGhost();
        if (window) { auto old = window; window = nullptr; DestroyWindow(old); }
        canvas.reset();
        collectionView = collectionClosing = false;
        all.clear(); shown.clear(); pageSlots.clear();
        dock_native::lens_launchpad_catalog(animator.get(),{});
        dock_native::lens_launchpad_reset_tiles(animator.get());
        if (was && ports.visibility) ports.visibility();
    }
    void Animate() {
        if (!window || clock.Running()) return;
        lastFrame = AnimationSeconds();
        clock.Start(window, FrameMessage);
    }
    // Borrow only visible keys for animation. Do not copy icons, paths, or
    // collection metadata on a vblank, even when previewing a page turn.
    std::vector<dock_native::LaunchTile> tileBuffer;
    bool Tiles(dock_native::Move mode,float dt=0,int delta=0) {
        const auto layout=CurrentLayout();
        const auto& slots=PageSlots();
        tileBuffer.clear();
        tileBuffer.reserve(slots.size());
        const auto dragged=Gesture().dragged;
        for (const auto i:slots)
            tileBuffer.push_back({dock::ffi::Bytes(shown[i].path),i==static_cast<std::size_t>(dragged)});
        const int hot=hoverKind==HitKind::Item && dragged<0 ? hover : -1;
        return dock_native::lens_launchpad_tiles(animator.get(),&layout,dock::ffi::Span(tileBuffer),mode,dt,hot,delta);
    }
    bool Step() {
        const double now=AnimationSeconds();
        bool hold=false;
        if (!closing && !Motion().started && now<holdUntil) {
            const auto status=material.Status();
            hold=!status.failed && !status.frameReady;
        }
        const auto step=dock_native::lens_launchpad_step(animator.get(),Sample(),now-lastFrame,
            closing,hold,GlassReady(),&collectionExpand,collectionView,collectionClosing);
        lastFrame=now;
        collectionMoving=step.collection;
        if (step.finishCollection) {FinishCollectionClose(); dirty=true;}
        itemsMoving=step.tiles && Tiles(dock_native::Move::Animate,step.dt);
        if (step.tiles && Dragging()) {EdgeTurn(); return true;}
        return step.moving || itemsMoving;
    }
    void Settle() {
        if (closing) { Finish(); return; }
        dock_native::lens_launchpad_settle(animator.get(),false);
        if (collectionClosing) FinishCollectionClose();
        collectionExpand = {collectionView ? 1.f : 0.f, 0};
        collectionMoving = false;
        Tiles(dock_native::Move::Place);
        if (SearchReady() && !searchShown) { if (!BeginSearch()) Paint(); }
        else Paint();
        ReleaseAnimationFrames();
    }
    void DrawContent() {
        if (acrylic) {
            const POINT origin{final.left,final.top};
            PaintAcrylic(*canvas,window,glass_scope::Dock,{0,0,width,height},Radius(),&origin);
        }
        const auto& items=PageSlots();
        const auto searchText=OrganizerWide(query);
        dock_native::Panel panel{CurrentLayout(),CollectionPanel(),TitleField(),
            dock_native::WideText(collectionTitle),dock_native::WideText(typed),dock_native::WideText(searchText),
            1,collectionExpand.value,Radius(),page,Pages(),hoverKind,collectionView,compact,renaming,
            renameTile,!searchShown||SearchInPanel()||(renaming&&renameTile),MaximizeAvailable,maximized,items.empty(),composing};
        dock_native::Paint target(*canvas);
        target.images[0]=collectionSharp;
        target.images[1]=collectionBackground;
        target.images[2]=searchFrame;
        std::vector<dock_native::LauncherEntry> entries;
        std::vector<std::wstring> names;
        entries.reserve(items.size());
        names.reserve(items.size());
        target.banks.resize(items.size());
        const auto gesture=Gesture();
        for (const auto index:items) {
            const auto& item=shown[index];
            auto& images=target.banks[entries.size()];
            const unsigned count=static_cast<unsigned>(std::min<std::size_t>(images.size(),item.previewPaths.size()));
            const bool moving=index==static_cast<std::size_t>(gesture.dragged);
            if (ports.icon && !(moving && ghostPlaced)) {
                if (item.collection) {
                    for (unsigned i=0;i<count;++i) images[i]=ports.icon(item.previewPaths[i]);
                } else images[0]=ports.icon(item.path);
            }
            names.push_back(OrganizerWide(item.name));
            entries.push_back({dock::ffi::Bytes(item.path),dock_native::WideText(names.back()),count,
                item.collection,moving,gesture.dragged>=0 ? index==static_cast<std::size_t>(gesture.collection)
                    : item.collectionId==dropCollectionId,
                renaming&&renameTile&&item.collection&&item.collectionId==renameId});
        }
        dock_native::lens_launchpad_scene(animator.get(),&target.sink,&panel,dock::ffi::Span(entries),
            iconScale,gesture.left,gesture.top,ghostPlaced);
    }
    // Renders the full-size content, then composes it.
    bool Paint() {
        const double traceStarted = DragSampleStart(true);
        auto traceSample = ScopeExit([this, traceStarted] {
            if (traceStarted) RecordDragSample(DragSample::Paint, ui_stall::Now() - traceStarted);
        });
        if (!window || (!visible && !closing) || !canvas) return false;
        if (closing) return Compose(); // Async icon updates must not replace the frozen closing frame.
        // While the glass plays the opening, its content stays the picture taken at
        // Show: a re-render (an icon that finished loading, a hover) re-uploads the
        // whole panel to the glass mid-motion and the icons visibly shake. It
        // lands once the panel has settled.
        const auto motion=Motion();
        if (motion.staged && motion.opening && openingPainted) {dirty=true; return Compose();}
        double phaseStarted = traceStarted ? ui_stall::Now() : 0;
        if (!canvas->Begin(width, height, dpi)) return false;
        DrawContent();
        if (traceStarted) { RecordDragSample(DragSample::Draw,ui_stall::Now() - phaseStarted); phaseStarted = ui_stall::Now(); }
        const bool finished = canvas->Finish(bitmap);
        if (traceStarted) { RecordDragSample(DragSample::Readback,ui_stall::Now() - phaseStarted); phaseStarted = ui_stall::Now(); }
        if (!finished) return false;
        if (collectionView && !compact) ClipRoundCorners(bitmap, Radius() * static_cast<float>(dpi) / 96);
        const bool uploaded = surface.Upload(bitmap);
        if (traceStarted) RecordDragSample(DragSample::Upload,ui_stall::Now() - phaseStarted);
        if (!uploaded) return false;
        ++bitmapGeneration;
        animationSource.reset();
        return Compose();
    }
    // Resample one retained frame, so icons and text move with the outer frame.
    bool Compose() {
        const double traceStarted = DragSampleStart(true);
        auto traceSample = ScopeExit([this, traceStarted] {
            if (traceStarted) RecordDragSample(DragSample::Compose,ui_stall::Now() - traceStarted);
        });
        if (!window || (!visible && !closing) || !surface.Width()) return false;
        const auto sample=Sample(Motion().pending?RefreshMs():0);
        const auto f=dock_native::lens_launchpad_frame(animator.get(),sample,final,dpi,bitmapGeneration,
            visible,closing,GlassReady(),preparing);
        const POINT origin{f.screen.left,f.screen.top}, at{final.left,final.top};
        const SIZE size{f.screen.right-f.screen.left,f.screen.bottom-f.screen.top};
        const SIZE full{final.right-final.left,final.bottom-final.top};
        switch (f.action) {
        case dock_native::Draw::HitSurface:
            if (!ComposeHitSurface(at,full)) return false;
            dock_native::lens_launchpad_hit_presented(animator.get(),bitmapGeneration);
            break;
        case dock_native::Draw::ReleaseHit:
            if (!surface.Compose(window,at,full,{},1)) return false;
            break;
        case dock_native::Draw::Resample:
            if (!animationSource) animationSource=std::make_shared<const WidgetBitmap>(bitmap);
            if (!animationCanvas) animationCanvas=std::make_unique<WidgetCanvas>();
            if (!animationCanvas->Begin(f.canvasWidth,f.canvasHeight,dpi) ||
                !animationCanvas->ImageFrame(animationSource,f.content,1,true) ||
                !animationCanvas->Finish(animationSurface) ||
                !animationSurface.Compose(window,origin,size,{},f.opacity)) return false;
            break;
        case dock_native::Draw::Original:
            if (!surface.Compose(window,origin,size,{},f.opacity)) return false;
            break;
        case dock_native::Draw::Keep: break;
        }
        if (transparent || acrylic) {
            if (material.State() != WidgetMaterialState::Detached) material.Detach();
            lastMaterial = {};
            return true;
        }
        LumeMaterialParameters p;
        std::memset(&p, 0, sizeof(p));
        p.size = sizeof(p);
        p.owner = window;
        p.frosted = frosted;
        p.studioScope = lume::platform::windows::glass_scope::Dock; // Part of the Dock: one glass with it.
        // Frosted: exactly the desktop widgets' material profile, so the
        // launchpad and the widgets cannot drift apart. Liquid glass ignores
        // the profile.
        p.opticalProfile = frosted ? 1 : 3;
        p.lightForeground = 1;
        const auto& k=f.key;
        p.cornerRadius=k.cornerRadius;
        p.reducedMotion=reducedMotion;
        p.opacityEnabled=1;
        p.opacity=k.opacity;
        if (Dragging() && !f.glass) return true;
        if (Dragging()) {p.contactX=lastMaterial.contactX; p.contactY=lastMaterial.contactY;}
        else MaterialContact(window,f.width,f.height,dpi,p.contactX,p.contactY);
        p.panelCount=k.panelCount;
        std::copy(k.panels,k.panels+8,p.panels);
        if (f.glass) {
            p.lensOverride=p.contentEnabled=1;
            p.lensX=k.lensX; p.lensY=k.lensY; p.lensWidth=k.lensWidth; p.lensHeight=k.lensHeight;
            p.contentX=k.contentX; p.contentY=k.contentY; p.contentWidth=k.contentWidth; p.contentHeight=k.contentHeight;
            p.contentPixels=bitmap.pixels.data();
            p.contentPixelWidth=bitmap.width;
            p.contentPixelHeight=bitmap.height;
            p.contentGeneration=bitmapGeneration;
            if (f.count) {
                p.timeline=f.timeline;
                p.timelineCount=f.count;
                p.timelineStepMs=f.stepMs;
                p.timelineStart=f.start;
            }
        }
        SubmitMaterial(material, p, lastMaterial);
        return true;
    }
    void Turn(int delta) {
        const int next = std::clamp(page + delta, 0, Pages() - 1);
        if (next == page) return;
        page = next;
        hover = -1;
        Tiles(dock_native::Move::Turn,0,delta);
        Animate();
        Paint();
    }
    // While dragging, resting near a grid edge turns the page.
    void EdgeTurn() {
        const auto layout = CurrentLayout();
        const auto direction = dock_native::lens_launchpad_drag_edge(animator.get(),layout.grid,GetTickCount64());
        if (!direction) return;
        const int before = page;
        Turn(direction);
        if (page != before) UpdateDrop();
    }
    void UpdateDrop() {
        const double traceStarted = DragSampleStart();
        auto traceSample = ScopeExit([this, traceStarted] {
            if (traceStarted) RecordDragSample(DragSample::DropUpdate, ui_stall::Now() - traceStarted);
        });
        const auto layout = CurrentLayout();
        const auto feedback = dock_native::lens_launchpad_feedback(animator.get(),&layout,page,collectionView);
        for (unsigned i=0;i<feedback.changes;++i) RecordDragSample(DragSample::DropChange,0);
        if (feedback.animate) Animate();
        if (feedback.paint) Paint();
    }
    void BeginDrag() {
        StartDragDiagnostics();
        // The pointer's icon takes over from the grid; the panel only keeps the
        // insertion gap, so it no longer renders the floating copy.
        const bool ghostPresented = PresentGhost();
        if (ghostPresented) MoveGhost();
        RecordDragSample(DragSample::Ghost,ghostPresented && ghostPlaced ? 1. : 0.);
        Animate();
        Paint();
    }
    bool DragOutOfCollection() {
        const auto dragged=Gesture().dragged;
        if (dragged < 0 || !ports.removeFromCollection) return false;
        const auto entry = shown[static_cast<std::size_t>(dragged)];
        const auto previous=CurrentLayout();
        dock_native::lens_launchpad_suspend_drag(animator.get(),&previous);
        const bool removed=ports.removeFromCollection(entry);
        int index=-1;
        if (removed) {
            FinishCollectionClose();
            const auto found = std::find_if(shown.begin(),shown.end(),[&](const auto& value){return value.path==entry.path;});
            if (found!=shown.end()) index=static_cast<int>(found-shown.begin());
        }
        const auto layout=CurrentLayout();
        const int next=dock_native::lens_launchpad_restore_drag(animator.get(),&layout,removed,index);
        if (next == -2) return false;
        if (next < 0) { HideGhost(); if (GetCapture()==window) ReleaseCapture(); return true; }
        page=next;
        UpdateDrop(); Animate();
        return true;
    }
    void EndDrag(bool commit, const char* outcome) {
        const int from=Gesture().dragged;
        if (from < 0) return;
        const auto source=shown[static_cast<std::size_t>(from)];
        const auto layout=CurrentLayout();
        const auto plan=dock_native::lens_launchpad_land_drag(animator.get(),&layout,page,
            dock::ffi::Bytes(source.path),commit,collectionView,!!ports.moveIntoCollection);
        HideGhost();
        dirty=true;
        bool accepted=false;
        if (static_cast<std::size_t>(plan.collection)<shown.size() && ports.moveIntoCollection) {
            const auto target=shown[static_cast<std::size_t>(plan.collection)].collectionId;
            accepted=ports.moveIntoCollection(source,target);
        }
        if (plan.reorder && !accepted) {
            std::vector<std::size_t> slots(shown.size());
            slots.resize(dock_native::lens_launchpad_projection(animator.get(),&plan,collectionView,
                0,slots.data(),slots.size()));
            if (!slots.empty()) {
                auto preview=CopyEntries(slots);
                std::vector<std::string> order;
                for (const auto& entry : preview) order.push_back(entry.path);
                all = std::move(preview);
                Filter();
                if (ports.arrange) ports.arrange(order);
            }
        }
        dropCollectionId.clear();
        Animate();
        FinishDragDiagnostics(outcome);
    }
    // Native search field: an owned layered EDIT composited above the glass,
    // keeping selection, clipboard and IME (as the organizer search does).
    bool PrepareSearch() {
        if (search) {
            preparingSearch = true;
            SetWindowTextW(search, OrganizerWide(query).c_str());
            preparingSearch = false;
            SetWindowLongPtrW(search, GWL_STYLE, GetWindowLongPtrW(search, GWL_STYLE) & ~(ES_CENTER | ES_RIGHT));
            searchDpi = 0;
            PositionSearch();
            return PresentSearch();
        }
        search = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_LAYERED, L"EDIT", L"", WS_POPUP | ES_AUTOHSCROLL, 0, 0, 1, 1,
                                 window, nullptr, instance, nullptr);
        if (!search) return false;
        window_layer::Register(search,window_layer::Kind::Popup,window);
        if (!direct_write_edit::Attach(search)) { DestroyWindow(search); search = nullptr; return false; }
        SetPropW(search, L"LumeLaunchpadSearch", reinterpret_cast<HANDLE>(this));
        searchProcedure = reinterpret_cast<WNDPROC>(SetWindowLongPtrW(search, GWLP_WNDPROC, reinterpret_cast<LONG_PTR>(SearchProcedure)));
        SendMessageW(search, EM_SETLIMITTEXT, 120, 0);
        PositionSearch();
        if (!PresentSearch()) { DestroySearch(); return false; }
        return true;
    }
    bool BeginSearch() {
        if ((collectionView && compact) || collectionClosing) return true;
        if (window) KillTimer(window, SearchTimer);
        searchTimerPending = false;
        if (searchShown) return true;
        if (searchMasked && search) {
            // Already shown and focused: reveal its pixels and drop the panel's copy.
            searchMasked = false;
            if (!PresentSearch()) return false;
            searchShown = true;
            if (GetFocus() != search) SetFocus(search);
            if (!Paint()) { searchShown = false; ShowWindow(search, SW_HIDE); return false; }
            return true;
        }
        if (!search && !PrepareSearch()) return false;
        PositionSearch();
        if (!typed.empty()) {
            preparingSearch = true;
            const bool set = SetWindowTextW(search, typed.c_str()) != FALSE;
            preparingSearch = false;
            if (!set) return false;
            query = OrganizerUtf8(typed);
            page = 0;
            Filter();
            if (!PresentSearch()) return false;
        }
        // Use the same native raster for the final animation frame and the
        // live EDIT. It takes over when the panel settles, even during hover.
        typed.clear();
        if (!PresentSearch()) return false;
        ShowWindow(search, SW_SHOW);
        SetFocus(search);
        searchShown = true;
        if (!Paint()) { searchShown = searchMasked = false; ShowWindow(search, SW_HIDE); return false; }
        const auto length = GetWindowTextLengthW(search);
        SendMessageW(search, EM_SETSEL, length, length);
        return true;
    }
    void FreezeSearch() {
        if (window) KillTimer(window, SearchTimer);
        searchTimerPending = false;
        if (!search || (!searchShown && !searchMasked)) return;
        searchMasked = false;
        PresentSearch();
        searchShown = searchMasked = false;
        ShowWindow(search, SW_HIDE);
        KillTimer(search, CaretTimer);
        caretInterval = 0;
    }
    void DestroySearch() {
        if (window) KillTimer(window, SearchTimer);
        searchTimerPending = false;
        const auto old = search;
        search = nullptr;
        if (old && IsWindow(old)) { KillTimer(old, CaretTimer); DestroyWindow(old); }
        if (font) { DeleteObject(font); font = nullptr; }
        searchDpi = 0;
        caretInterval = 0;
        searchPaintPending = false;
        searchPainting = false;
        searchShown = searchMasked = false;
        preparingSearch = false;
        searchBlack.reset();
        searchWhite.reset();
        searchWidth = searchHeight = 0;
        searchFrame.reset();
        composing = false;
    }
    void PositionSearch() {
        if (!search || !window) return;
        const auto layout = CurrentLayout();
        const float scale = static_cast<float>(dpi) / 96;
        const auto r=dock_native::lens_launchpad_field(&layout,renaming&&collectionView,compact);
        SetWindowPos(search, nullptr, final.left + static_cast<int>(r.x * scale), final.top + static_cast<int>(r.y * scale),
                     static_cast<int>(r.width * scale), static_cast<int>(r.height * scale), SWP_NOACTIVATE | SWP_NOZORDER);
        if (searchDpi != dpi) {
            searchDpi = dpi;
            const auto replacement = CreateFontW(-MulDiv(compact || (renaming && collectionView) ? 17 : 14, static_cast<int>(dpi), 96), 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE,
                                                 DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY,
                                                 DEFAULT_PITCH, ui_font::Family(L"搜索"));
            if (replacement) {
                SendMessageW(search, WM_SETFONT, reinterpret_cast<WPARAM>(replacement), FALSE);
                if (font) DeleteObject(font);
                font = replacement;
            }
        }
        if (searchShown) RequestSearchPaint();
    }
    void RequestSearchPaint(bool resetCaret = false) {
        if (!search || (!searchShown && !searchMasked) || searchPainting) return;
        if (resetCaret) caretVisible = true;
        if (!searchPaintPending) searchPaintPending = PostMessageW(search, PresentSearchMessage, 0, 0) != FALSE;
    }
    // The search field's text (placeholder, typing, caret) is always drawn by
    // the panel itself, in the same picture as the field and the add button.
    // The live EDIT stays blank and only takes input. Handing its pixels over
    // to the EDIT window once the opening settled made the field change subtly
    // apart from the panel. Renaming a collection still shows the EDIT.
    bool SearchInPanel() const { return (!collectionView || !compact) && !renaming; }
    bool PresentSearch() {
        if (!search || searchPainting) return false;
        RECT rect{};
        GetClientRect(search, &rect);
        const int w = rect.right, h = rect.bottom;
        if (w <= 0 || h <= 0) return false;
        if (!searchBlack || !searchWhite || searchWidth != w || searchHeight != h) {
            searchBlack = std::make_unique<Dib>(w, h);
            searchWhite = std::make_unique<Dib>(w, h);
            if (!searchBlack->pixels || !searchWhite->pixels) return false;
            searchWidth = w;
            searchHeight = h;
        }
        auto& black = *searchBlack;
        auto& white = *searchWhite;
        const bool focused = GetFocus() == search && !composing;
        const auto blink = GetCaretBlinkTime();
        const UINT interval = focused && blink && blink != INFINITE ? std::max(250u, blink) : 0;
        if (interval != caretInterval) {
            KillTimer(search, CaretTimer);
            caretInterval = interval;
            caretVisible = true;
            if (interval) SetTimer(search, CaretTimer, interval, nullptr);
        }
        searchPainting = true;
        // Foreground alpha is derived from black and white WM_PRINTCLIENT passes.
        for (int pass = 0; pass < 2; ++pass) {
            auto& dib = pass ? white : black;
            matte = pass ? RGB(255, 255, 255) : RGB(0, 0, 0);
            FillRect(dib.dc, &rect, static_cast<HBRUSH>(GetStockObject(pass ? WHITE_BRUSH : BLACK_BRUSH)));
            CallWindowProcW(searchProcedure, search, WM_PRINTCLIENT, reinterpret_cast<WPARAM>(dib.dc), PRF_CLIENT | PRF_ERASEBKGND);
            GUITHREADINFO caret{};
            caret.cbSize = sizeof(caret);
            if (focused && caretVisible && GetGUIThreadInfo(GetCurrentThreadId(), &caret) && caret.hwndCaret == search)
                FillRect(dib.dc, &caret.rcCaret, static_cast<HBRUSH>(GetStockObject(WHITE_BRUSH)));
        }
        searchPainting = false;
        GdiFlush();
        POINT origin{};
        SIZE size{w,h};
        const auto count=static_cast<std::size_t>(w)*h;
        if (!dock_native::lens_launchpad_search(black.pixels,{white.pixels,count},
            {static_cast<unsigned>(w),static_cast<unsigned>(h)})) return false;
        const bool changed = composing!=presentedComposition || !searchFrame || searchFrame->width!=static_cast<unsigned>(w) ||
            searchFrame->height!=static_cast<unsigned>(h) ||
            !std::equal(searchFrame->pixels.begin(),searchFrame->pixels.end(),black.pixels);
        // WidgetCanvas caches by shared identity. Preserve it for an unchanged
        // placeholder or caret instead of allocating another bitmap every paint.
        if (changed) {
            auto frame = std::make_shared<WidgetBitmap>();
            frame->width = static_cast<unsigned>(w); frame->height = static_cast<unsigned>(h);
            frame->pixels.assign(black.pixels,black.pixels+count);
            searchFrame = std::move(frame);
        }
        if (searchMasked || SearchInPanel()) {
            // The panel draws this raster; the EDIT stays blank but hit-testable.
            if (changed) {
                dirty = true;
                // At rest nothing else repaints: one frame of the clock does.
                if (visible && !Motion().opening && window) Animate();
            }
            std::fill(black.pixels, black.pixels + static_cast<std::size_t>(w) * h, 0x01000000u);
        }
        presentedComposition = composing;
        presentedText = SearchText();
        BLENDFUNCTION blend{AC_SRC_OVER, 0, 255, AC_SRC_ALPHA};
        return UpdateLayeredWindow(search, nullptr, nullptr, &size, black.dc, &origin, 0, &blend, ULW_ALPHA) != FALSE;
    }
    std::wstring SearchText() const {
        std::wstring text(static_cast<std::size_t>(GetWindowTextLengthW(search)) + 1, L'\0');
        text.resize(static_cast<std::size_t>(GetWindowTextW(search, text.data(), static_cast<int>(text.size()))));
        return text;
    }
    void OpenEntry(const dock::Entry& entry) {
        const auto value = entry; // callbacks can replace the current entries
        if (!value.collection) Hide();
        if (ports.open) Modal([&] { ports.open(value); });
    }
    void OpenFirst() {
        const auto items = PageEntries();
        if (!items.empty()) OpenEntry(items.front());
    }
    using Action=dock_native::LaunchAction;
    bool Dispatch(Action action,int index=-1) {
        switch(action) {
        case Action::Previous: Turn(-1); break;
        case Action::Next: Turn(1); break;
        case Action::Back: if (ports.back) Modal([&]{ports.back();}); break;
        case Action::Clear:
            typed.clear();
            if (search) SetWindowTextW(search,L"");
            else {query.clear(); page=0; Filter(); Animate(); Paint();}
            break;
        case Action::CancelDrag: ReleaseCapture(); break;
        case Action::AcceptRename: EndRename(true); break;
        case Action::CancelRename: EndRename(false); break;
        case Action::Hide: Hide(); break;
        case Action::First: OpenFirst(); break;
        case Action::Search:
            if (SearchReady()) BeginSearch();
            if (searchShown) SetFocus(search);
            break;
        case Action::Focus: if (search) SetFocus(search); break;
        case Action::Open: {
            const auto entries=PageEntries();
            if (static_cast<std::size_t>(index)<entries.size()) OpenEntry(entries[static_cast<std::size_t>(index)]);
            break;
        }
        case Action::Maximize: {
            const bool next=!maximized;
            if (SetMaximized(next) && ports.maximized) ports.maximized(next);
            break;
        }
        case Action::Add: {
            if (!ports.add) break;
            const auto add=CurrentLayout().add;
            const float scale=static_cast<float>(dpi)/96;
            POINT point{static_cast<LONG>(add.x*scale),static_cast<LONG>((add.y+add.height+4)*scale)};
            ClientToScreen(window,&point);
            Modal([&]{ports.add(point);});
            break;
        }
        default: return false;
        }
        return true;
    }
    bool Key(WPARAM key,bool edit) {
        return Dispatch(dock_native::lens_launchpad_key(static_cast<UINT>(key),edit,composing,renaming,
            Dragging(),collectionView&&!compact,!query.empty()||!typed.empty(),collectionView&&!!ports.back));
    }
    void Release(LPARAM data) {
        const auto layout=CurrentLayout();
        const auto dragged=Gesture().dragged;
        const auto hit=dragged>=0 ? HitResult{} : HitAt(data);
        const auto action=dock_native::lens_launchpad_pointer_up(animator.get(),&layout,hit,page,LayoutX(data),LayoutY(data),
            collectionView&&!compact,!!ports.back,!!ports.removeFromCollection);
        if (dragged<0) {
            if (GetCapture()==window) ReleaseCapture();
            Dispatch(action,hit.index);
            return;
        }
        // End the gesture before release. WM_CAPTURECHANGED can re-enter here.
        const auto entry=shown[static_cast<std::size_t>(dragged)];
        POINT screen{GET_X_LPARAM(data),GET_Y_LPARAM(data)};
        if (action==Action::DropDock) ClientToScreen(window,&screen);
        EndDrag(action==Action::DropHere,action==Action::DropDock?"dock-drop":
            action==Action::LeaveCollection?"leave-collection":"commit");
        if (GetCapture()==window) ReleaseCapture();
        if (action==Action::LeaveCollection) {
            if (ports.removeFromCollection && ports.removeFromCollection(entry)) FinishCollectionClose();
        } else if (action==Action::DropDock) {
            if (collectionView && ports.removeFromCollection && !ports.removeFromCollection(entry)) {Paint(); return;}
            if (collectionClosing) FinishCollectionClose();
            if (ports.dropOutside) ports.dropOutside(entry,screen);
        }
        Paint();
    }
    static LRESULT CALLBACK SearchProcedure(HWND hwnd, UINT message, WPARAM w, LPARAM l) {
        auto* self = reinterpret_cast<Impl*>(GetPropW(hwnd, L"LumeLaunchpadSearch"));
        if (!self) return DefWindowProcW(hwnd, message, w, l);
        const auto original = self->searchProcedure;
        if (message == PresentSearchMessage) {
            self->searchPaintPending = false;
            // Still blank under the opening glide: focus and caret changes wait for
            // the hand-off, which presents anyway; only typed text redraws now.
            if (self->searchMasked && self->Motion().opening && self->SearchText() == self->presentedText) return 0;
            if (self->searchShown || self->searchMasked) self->PresentSearch();
            return 0;
        }
        if (message == WM_TIMER && w == CaretTimer) { self->caretVisible = !self->caretVisible; self->RequestSearchPaint(); return 0; }
        if (message == WM_PAINT) { PAINTSTRUCT paint{}; BeginPaint(hwnd, &paint); EndPaint(hwnd, &paint); self->RequestSearchPaint(); return 0; }
        if (message == WM_ERASEBKGND) return 1;
        // Enter/Escape were handled on key-down. Their queued characters must
        // not edit the restored search text after ending an inline rename.
        if (message == WM_CHAR && (w == L'\r' || w == VK_ESCAPE)) return 0;
        if (message == WM_MOUSEWHEEL) { self->Turn(GET_WHEEL_DELTA_WPARAM(w) > 0 ? -1 : 1); return 0; }
        if (message == WM_IME_STARTCOMPOSITION) self->composing = true;
        if (message == WM_IME_ENDCOMPOSITION) self->composing = false;
        if (message==WM_KEYDOWN && self->Key(w,true)) return 0;
        const auto result = CallWindowProcW(original, hwnd, message, w, l);
        if (message == WM_NCDESTROY) { KillTimer(hwnd, CaretTimer); RemovePropW(hwnd, L"LumeLaunchpadSearch"); return result; }
        if (self->search != hwnd) return result;
        switch (message) {
        case WM_CHAR: case WM_SETTEXT: case WM_PASTE: case WM_CUT: case WM_CLEAR: case WM_UNDO:
        case EM_REPLACESEL: case WM_IME_COMPOSITION: case WM_IME_ENDCOMPOSITION: {
            if (self->renaming) break;
            const auto next = OrganizerUtf8(self->SearchText());
            if (!self->preparingSearch && next != self->query) { self->query = next; self->page = 0; self->Filter(); self->Animate(); self->Paint(); }
            break;
        }
        default: break;
        }
        switch (message) {
        case WM_SETTEXT: case WM_SETFONT: case WM_SIZE: case WM_SETFOCUS: case WM_KILLFOCUS:
        case WM_CHAR: case WM_KEYDOWN: case WM_KEYUP: case WM_LBUTTONDOWN: case WM_LBUTTONUP:
        case EM_SETSEL: case EM_REPLACESEL: case WM_CUT: case WM_PASTE: case WM_CLEAR: case WM_UNDO:
        case WM_IME_STARTCOMPOSITION: case WM_IME_COMPOSITION: case WM_IME_ENDCOMPOSITION:
            self->RequestSearchPaint(true);
            break;
        case WM_MOUSEMOVE: if (w & MK_LBUTTON) self->RequestSearchPaint(true); break;
        default: break;
        }
        return result;
    }
    // Pointer in final-layout DIPs.
    float LayoutX(LPARAM l) const { return static_cast<float>(GET_X_LPARAM(l)) * 96 / dpi / Scale(); }
    float LayoutY(LPARAM l) const { return static_cast<float>(GET_Y_LPARAM(l)) * 96 / dpi / Scale(); }
    HitResult HitAt(LPARAM data) const {
        if (collectionClosing || (collectionView && collectionExpand.value < .95f)) return {};
        return Hit(CurrentLayout(), PageItemCount(), page, Pages(), LayoutX(data), LayoutY(data), collectionView);
    }
    void Modal(const std::function<void()>& action) {
        modal = true;
        action();
        modal = false;
        if (visible) SetFocus((compact && collectionView) || (!searchShown && !searchMasked) ? window : search);
    }
    static LRESULT CALLBACK Procedure(HWND hwnd, UINT message, WPARAM w, LPARAM l) {
        auto* self = reinterpret_cast<Impl*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
        if (message == WM_NCCREATE) {
            self = static_cast<Impl*>(reinterpret_cast<CREATESTRUCTW*>(l)->lpCreateParams);
            self->window = hwnd;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
        }
        if (!self) return DefWindowProcW(hwnd, message, w, l);
        switch (message) {
        case WM_CANCELMODE:
            if(window_layer::Suppressed(hwnd)) {
                self->HideGhost();self->FreezeSearch();self->ResetGesture();
                self->rewarm=false;self->Finish();self->material.Detach();
                if(self->ports.visibility)self->ports.visibility();
                return 0;
            }
            break;
        case WM_ERASEBKGND: return 1;
        case WM_PAINT: { PAINTSTRUCT paint{}; BeginPaint(hwnd, &paint); EndPaint(hwnd, &paint); return 0; }
        case WM_ACTIVATE:
            if (self->compact && LOWORD(w) == WA_INACTIVE && self->visible && !self->modal && !self->renaming && !self->Dragging()) {
                const auto next = reinterpret_cast<HWND>(l);
                wchar_t name[64]{}; GetClassNameW(next, name, 64);
                if (GetWindow(next, GW_OWNER) != hwnd && wcscmp(name, lume::window_ids::WidgetMenuClass) != 0) self->Hide();
            }
            break;
        case WM_ACTIVATEAPP:
            // Another program took the foreground (the desktop included).
            if (!w && self->visible && !self->modal) self->Hide();
            return 0;
        case WM_TIMER:
            if (w == SearchTimer) {
                KillTimer(hwnd, SearchTimer);
                self->searchTimerPending = false;
                if (self->SearchReady() && !self->searchShown) self->BeginSearch();
                return 0;
            }
            if (w == RefreshTimer) {
                KillTimer(hwnd, RefreshTimer);
                if (self->visible && self->Motion().opening) { SetTimer(hwnd, RefreshTimer, 100, nullptr); return 0; }
                if (self->visible && !self->Dragging()) { self->Refresh(); self->Animate(); self->Paint(); }
                return 0;
            }
            break;
        case RewarmMessage:
            if (!self->visible && !self->closing && self->window) {
                self->material.Detach();
                self->lastMaterial = {};
                self->Show(self->lastDock, self->frosted, self->transparent, true, self->dockEdge, self->acrylic);
            }
            return 0;
        case FrameMessage: {
            if (!self->clock.Consumed(l)) return 0;
            if (!self->visible && !self->closing) { self->clock.Pause(); return 0; }
            const double traceStarted = self->DragSampleStart();
            auto traceSample = ScopeExit([self, traceStarted] {
                if (traceStarted) self->RecordDragSample(DragSample::Frame, ui_stall::Now() - traceStarted);
            });
            if (traceStarted) self->RecordDragSample(DragSample::DragFrame,traceStarted);
            // A refresh deferred by a drag lands as soon as it ends.
            if (self->refreshPending && !self->Dragging() && !self->Motion().opening) {
                self->refreshPending = false; self->Refresh(); self->Animate(); self->dirty = true;
            }
            self->TraceFrame();
            const bool moving = self->Step();
            // Only item motion and drags need a re-render; the open/close spring
            // just recomposes the retained frame. A drag repaints only when the
            // gap moves: its icon lives in the ghost window. Other repaints
            // (icons that finished loading, desktop changes) wait until the
            // opening has settled: a full re-render costs a frame or two and
            // showed as a stop in the middle of the glide.
            const bool opening = self->Motion().opening && !self->closing;
            if (self->itemsMoving || self->collectionMoving || (self->dirty && !opening)) {
                if (self->Paint()) self->dirty = false;
            }
            else if (!self->Dragging()) self->Compose();
            if (self->closing && !moving && self->Motion().presence < .02f) { self->Finish(); return 0; }
            if (!moving && !self->closing) {
                self->ReportOpen();
                self->clock.Pause();
                self->ReleaseAnimationFrames();
                if (self->refreshPending && !self->Dragging()) {
                    // A refresh held back during the opening: its entries may move, so animate.
                    self->refreshPending = false; self->dirty = false;
                    self->Refresh(); self->Animate(); self->Paint();
                    return 0;
                }
                if (self->dirty) { self->dirty = false; self->Paint(); }
            }
            if (self->SearchReady() && !self->searchShown && !self->searchTimerPending)
                self->searchTimerPending = SetTimer(hwnd, SearchTimer, static_cast<UINT>(SearchSettleSeconds * 1000), nullptr) != 0;
            return 0;
        }
        case WM_CHAR:
            // Typed before the search field appears (during the opening spring).
            if (self->searchMasked && self->search && w >= 32) { SendMessageW(self->search, WM_CHAR, w, l); return 0; }
            if (!self->searchShown && self->visible && w >= 32) { self->typed.push_back(static_cast<wchar_t>(w)); self->Paint(); }
            return 0;
        case WM_CTLCOLOREDIT:
            if (self->search && reinterpret_cast<HWND>(l) == self->search) {
                const auto dc = reinterpret_cast<HDC>(w);
                SetTextColor(dc, RGB(255, 255, 255));
                SetBkColor(dc, self->matte);
                SetDCBrushColor(dc, self->matte);
                return reinterpret_cast<LRESULT>(GetStockObject(DC_BRUSH));
            }
            break;
        case WM_MOUSEMOVE: {
            if (!self->visible) return 0;
            const float x = self->LayoutX(l), y = self->LayoutY(l);
            const auto gesture=self->Gesture();
            const double traceStarted = ui_stall::HasLogPath() && gesture.pressed >= 0 && (w & MK_LBUTTON) ? ui_stall::Now() : 0;
            auto traceSample = ScopeExit([self, traceStarted, x, y] {
                if (traceStarted) self->RecordDragSample(DragSample::Pointer, ui_stall::Now() - traceStarted, x, y);
                self->FlushDragDiagnostics();
            });
            if (static_cast<std::size_t>(gesture.pressed)<self->shown.size() && (w & MK_LBUTTON) && self->query.empty()) {
                const POINT point{GET_X_LPARAM(l), GET_Y_LPARAM(l)};
                const auto layout=self->CurrentLayout();
                const auto key=dock::ffi::Bytes(self->shown[static_cast<std::size_t>(gesture.pressed)].path);
                const auto movement=dock_native::lens_launchpad_drag_move(self->animator.get(),&layout,
                    key,point.x,point.y,x,y,self->dpi);
                if (movement==dock_native::Movement::Begin) self->BeginDrag();
                if (movement!=dock_native::Movement::Waiting && self->Dragging()) {
                    POINT screen{GET_X_LPARAM(l), GET_Y_LPARAM(l)};
                    ClientToScreen(hwnd, &screen);
                    RECT client{};
                    GetClientRect(hwnd, &client);
                    const POINT inside{GET_X_LPARAM(l), GET_Y_LPARAM(l)};
                    // Leaving the panel towards the Dock hands the drop to it.
                    const bool inPanel=PtInRect(&client,inside)!=FALSE;
                    const bool overDock=!inPanel&&self->ports.dragOutside&&self->ports.dragOutside(screen);
                    const auto dragged=self->Gesture().dragged;
                    if (dragged<0) return 0;
                    RECT frame{};GetWindowRect(hwnd,&frame);
                    const auto route=dock_native::lens_launchpad_route(self->animator.get(),&layout,self->compact,
                        self->collectionView,self->collectionClosing,inPanel,overDock,screen.y<frame.bottom);
                    if (route.enter) self->Animate();
                    if (route.leave && self->ports.leaveOutside) self->ports.leaveOutside();
                    if (dragged!=self->Gesture().dragged || static_cast<std::size_t>(dragged)>=self->shown.size()) return 0;
                    // Leaving it sideways or upwards drags the file to other
                    // programs, as from the desktop; downwards stays for the Dock.
                    if(route.crossing==dock_native::Crossing::Shell) {
                        const auto entry = self->shown[static_cast<std::size_t>(dragged)];
                        const auto path = OrganizerWide(entry.path);
                        self->EndDrag(false, "shell-drag");
                        if (GetCapture() == hwnd) ReleaseCapture();
                        // Dragging out of a collection also returns the item to
                        // the flat grid before the shell drag starts.
                        if (self->collectionView && self->ports.removeFromCollection &&
                            !self->ports.removeFromCollection(entry)) { self->Paint(); return 0; }
                        // Close first so windows behind the panel can take the drop.
                        self->Hide();
                        if (traceStarted) self->RecordDragSample(DragSample::Pointer, ui_stall::Now() - traceStarted, x, y);
                        self->FlushDragDiagnostics();
                        DragPathsOut(hwnd, {path});
                        return 0;
                    }
                    if(route.crossing==dock_native::Crossing::LeaveCollection && self->DragOutOfCollection()) {
                        self->Paint(); return 0;
                    }
                    if (route.crossing!=dock_native::Crossing::Dock) self->UpdateDrop();
                    // Only a crossing changes the panel; the pointer's icon lives
                    // in its own window and the gap springs repaint themselves.
                    if (route.enter || route.leave) { self->dirty = true; self->Paint(); }
                    self->MoveGhost();
                    return 0;
                }
            }
            // Hover effects wait until the panel has opened; while it springs
            // open, a resting pointer must not force re-renders.
            const auto hit = self->Motion().started && !self->Motion().opening ? self->HitAt(l) : HitResult{};
            if (hit.kind != self->hoverKind || hit.index != self->hover) {
                self->hoverKind = hit.kind;
                self->hover = hit.index;
                self->Animate();
                self->Paint();
            }
            TRACKMOUSEEVENT track{};
            track.cbSize = sizeof(track);
            track.dwFlags = TME_LEAVE;
            track.hwndTrack = hwnd;
            TrackMouseEvent(&track);
            return 0;
        }
        case WM_MOUSELEAVE:
            if (!self->Dragging()) { self->hoverKind = HitKind::None; self->hover = -1; self->Animate(); self->Paint(); }
            return 0;
        case WM_MOUSEWHEEL: if (self->visible) self->Turn(GET_WHEEL_DELTA_WPARAM(w) > 0 ? -1 : 1); return 0;
        case WM_LBUTTONDOWN: {
            if (!self->visible) return 0;
            const auto hit = self->HitAt(l);
            const auto layout=self->CurrentLayout();
            if (dock_native::lens_launchpad_press(self->animator.get(),&layout,hit,self->page,
                GET_X_LPARAM(l),GET_Y_LPARAM(l))) SetCapture(hwnd);
            return 0;
        }
        case WM_LBUTTONUP: {
            if (!self->visible) return 0;
            const double traceStarted = self->DragSampleStart();
            auto traceSample = ScopeExit([self, traceStarted] {
                if (traceStarted) self->RecordDragSample(DragSample::Release, ui_stall::Now() - traceStarted);
                self->FlushDragDiagnostics();
            });
            self->Release(l);
            return 0;
        }
        case WM_CAPTURECHANGED:
            if (self->Dragging() && reinterpret_cast<HWND>(l) != hwnd) {
                const bool outside=self->Gesture().outside;
                self->EndDrag(false, "capture-lost");
                if (outside && self->ports.leaveOutside) self->ports.leaveOutside();
                self->Paint();
                self->FlushDragDiagnostics();
            } else if (!self->Dragging()) self->ResetGesture();
            return 0;
        case WM_RBUTTONUP: {
            if (!self->visible || self->Dragging()) return 0;
            const auto hit = self->HitAt(l);
            const auto items = self->PageEntries();
            if (hit.kind == HitKind::Item && hit.index >= 0 && static_cast<std::size_t>(hit.index) < items.size() && self->ports.context) {
                POINT point{GET_X_LPARAM(l), GET_Y_LPARAM(l)};
                ClientToScreen(hwnd, &point);
                const auto entry = items[static_cast<std::size_t>(hit.index)];
                self->Modal([&] { self->ports.context(entry, point); });
            }
            else if (self->compact && self->ports.backgroundContext) {
                POINT point{GET_X_LPARAM(l), GET_Y_LPARAM(l)}; ClientToScreen(hwnd, &point);
                self->Modal([&] { self->ports.backgroundContext(point); });
            }
            return 0;
        }
        case WM_KEYDOWN:
            if (self->Key(w,false)) return 0;
            break;
        case DesktopChanged:
            // Coalesce bursts of shell notifications into one re-read.
            if (self->visible) SetTimer(hwnd, RefreshTimer, 300, nullptr);
            return 0;
        case WM_DISPLAYCHANGE:
        case WM_DPICHANGED:
            if (self->visible) { self->Hide(); self->Finish(); }
            return 0;
        case WM_CLOSE: self->Hide(); return 0;
        case LumeAcrylicChangedMessage:
            if(self->acrylic&&self->visible)self->Paint();
            return 0;
        case WM_NCDESTROY:
            ForgetAcrylicWindow(hwnd);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            if (self->window == hwnd) self->window = nullptr;
            break;
        }
        return DefWindowProcW(hwnd, message, w, l);
    }
};

LaunchpadWindow::LaunchpadWindow(HINSTANCE instance, LaunchpadPorts ports, Presentation presentation)
    : impl_(std::make_unique<Impl>(instance, std::move(ports), presentation)) {}
LaunchpadWindow::~LaunchpadWindow() = default;
bool LaunchpadWindow::Show(RECT bounds, bool frosted, dock::Edge edge, bool transparent, bool acrylic) { return impl_->Show(bounds, frosted, transparent, false, edge, acrylic); }
bool LaunchpadWindow::Prepare(RECT bounds, bool frosted, dock::Edge edge, bool transparent, bool acrylic) { return impl_->Show(bounds, frosted, transparent, true, edge, acrylic); }
void LaunchpadWindow::Hide() { impl_->Hide(); }
bool LaunchpadWindow::Visible() const { return impl_->visible; }
void LaunchpadWindow::Refresh() {
    if (!impl_->visible) return;
    // Mid-opening, the new entries land once the glide settles (FrameMessage).
    if (impl_->clock.Running() && impl_->Motion().opening && !impl_->closing) { impl_->refreshPending = true; return; }
    impl_->Refresh(); impl_->Animate(); impl_->Paint();
}
void LaunchpadWindow::SetFrosted(bool frosted) { SetMaterial(frosted, false); }
void LaunchpadWindow::SetMaterial(bool frosted, bool transparent, bool acrylic) {
    impl_->frosted = frosted;
    impl_->transparent = transparent;
    impl_->acrylic = acrylic;
    if(!acrylic && impl_->window) ForgetAcrylicWindow(impl_->window);
    if (transparent || acrylic) {
        dock_native::lens_launchpad_detach(impl_->animator.get());
        if (impl_->material.State() != WidgetMaterialState::Detached) impl_->material.Detach();
    }
    if (impl_->visible) impl_->Paint();
}
bool LaunchpadWindow::SetAppearance(int panelScale,int iconScale){return impl_->SetAppearance(panelScale,iconScale);}
bool LaunchpadWindow::SetMaximized(bool maximized) { return impl_->SetMaximized(maximized); }
bool LaunchpadWindow::Maximized() const { return impl_->maximized; }
bool LaunchpadWindow::Paint() { return impl_->Paint(); }
void LaunchpadWindow::Stop() { impl_->Stop(); }
HWND LaunchpadWindow::Handle() const { return impl_->window; }
HWND LaunchpadWindow::SearchHandle() const { return impl_->search; }
WidgetMaterialState LaunchpadWindow::MaterialState() const { return impl_->material.State(); }
void LaunchpadWindow::SetCollection(std::string id, std::string title) {
    impl_->SetCollectionView(std::move(id), std::move(title));
}
void LaunchpadWindow::BeginRename(std::string id, std::string title) {
    impl_->BeginRename(std::move(id), std::move(title));
}
int LaunchpadWindow::Page() const { return impl_->page; }
int LaunchpadWindow::Pages() const { return impl_->Pages(); }
std::vector<dock::Entry> LaunchpadWindow::PageEntries() const { return impl_->PageEntries(); }
void LaunchpadWindow::Turn(int delta) { impl_->Turn(delta); }
void LaunchpadWindow::Invalidate() {
    if (!impl_->visible && !impl_->closing) return;
    // While opening, repaint once the glide settles (see FrameMessage).
    if (impl_->clock.Running() && (impl_->Motion().opening || std::abs(impl_->Motion().velocity) > .05f)) impl_->dirty = true;
    else impl_->Paint();
}
bool LaunchpadWindow::Animating() const { return impl_->clock.Running(); }
void LaunchpadWindow::Settle() { impl_->Settle(); }
float LaunchpadWindow::Presence() const { return impl_->Motion().presence; }
float LaunchpadWindow::CollectionPresence() const { return impl_->collectionExpand.value; }
WidgetRect LaunchpadWindow::CollectionBounds() const { return impl_->CollectionPanel(); }
WidgetBitmap LaunchpadWindow::ContentSnapshot() const { return impl_->bitmap; }
}  // namespace lume::platform::windows

