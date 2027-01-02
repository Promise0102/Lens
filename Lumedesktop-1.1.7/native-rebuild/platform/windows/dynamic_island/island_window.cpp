#include "platform/windows/dynamic_island/island_window.h"
#include "core/dynamic_island/island_ffi.h"
#include "platform/windows/dynamic_island/island_motion.h"
#include "platform/windows/dynamic_island/island_calendar.h"
#include "platform/windows/dynamic_island/island_input.h"
#include "platform/windows/dynamic_island/island_media_paint.h"
#include "platform/windows/dynamic_island/island_notice_paint.h"
#include "platform/windows/dynamic_island/player_app_icon.h"
#include "platform/windows/dynamic_island/system_media_filter.h"
#include "platform/windows/dynamic_island/album_palette.h"
#include "platform/windows/dynamic_island/reset_radar_view.h"
#include "platform/windows/dynamic_island/compact_widgets.h"
#include "platform/windows/dynamic_island/island_performance_card.h"
#include "platform/windows/dynamic_island/island_clock_card.h"
#include "platform/windows/dynamic_island/island_pixel_lyric.h"
#include "platform/windows/dynamic_island/island_countdown_card.h"
#include "platform/windows/dynamic_island/island_almanac_card.h"
#include "platform/windows/dynamic_island/notification_icon.h"
#include "platform/windows/dynamic_island/notice_columns.h"
#include "platform/windows/dynamic_island/notification_display_policy.h"
#include "platform/windows/dynamic_island/island_tools_data.h"
#include "platform/windows/dynamic_island/island_link_view.h"
#include "platform/windows/organizer/organizer_icons.h"
#include "platform/windows/organizer/organizer_icon_client.h"
#include "platform/windows/organizer/organizer_drop_target.h"
#include "platform/windows/organizer/shell_drag.h"
#include "platform/windows/dynamic_island/island_tray.h"
#include "platform/windows/dynamic_island/island_dispatch.h"
#include "platform/windows/dynamic_island/island_runtime.h"
#include "platform/windows/dynamic_island/island_window_policy.h"
#include <shellapi.h>
#include <commctrl.h>
#pragma comment(lib,"comctl32.lib")
#include <shlobj.h>
#include "core/dynamic_island/island_shape.h"
#include "platform/windows/dynamic_island/island_shape_mask.h"
#include "core/calendar/calendar_date.h"
#include "core/calendar/lunar_calendar.h"
#include "platform/windows/diagnostics/runtime_log.h"
#include "platform/windows/text_util.h"
#include "platform/windows/performance/performance_monitor.h"
#include "platform/windows/lume_window_ids.h"
#include "platform/windows/widget_ui/widget_canvas.h"
#include "platform/windows/widget_ui/layered_surface.h"
#include "platform/windows/widget_ui/text_fit.h"
#include "platform/windows/widget_ui/desktop_level.h"
#include "platform/windows/dock/frame_clock.h"
#include "platform/windows/widget_ui/LumeWidgetMenu.h"
#include "platform/windows/material/acrylic_background.h"
#include "platform/windows/material/widget_material_runtime.h"
#include <objidl.h>
#include <gdiplus.h>
#include <dwmapi.h>
#include <shellapi.h>
#include <windowsx.h>
#include "platform/windows/dynamic_island/island_preview.h"
#include <algorithm>
#include <atomic>
#include <cmath>
#include <iterator>
#include <map>
#include <optional>
#include <utility>
#include <filesystem>

namespace lume::platform::windows {
namespace {
extern "C" {
using IslandDispatch=LRESULT(*)(void*,HWND,UINT,WPARAM,LPARAM);
HWND lens_island_host_create(HINSTANCE,void*,IslandDispatch,RECT,bool);
bool lens_island_host_online(HWND,void*);
void lens_island_host_destroy(HWND,void*);
void lens_island_host_watch(HWND,void*,bool);
void lens_island_host_menu(HWND,void*,bool);
bool lens_island_host_clipboard(HWND,void*,bool);
void lens_island_host_visit(void*,void(*)(void*,void*));
}
constexpr UINT_PTR TickTimer = 1, AnimationTimer = 2, HoverTimer = 3, CollapseTimer = 4, BarsTimer = 5, IdleTimer = 6, NoticeTimer = 7,
    ContentTimer = 8, ClockFlipTimer = 9, PauseTimer = 10, CopyFeedbackTimer = 11,
    ClipboardRetryTimer=12,ToolMotionTimer=13,StageFeedbackTimer=14,ToolReorderTimer=15,LinkExpiryTimer=16,MessageFrameTimer=17;
constexpr UINT ForegroundMessage = WM_APP + 0x6e2, OutsideMessage = WM_APP + 0x6e3, FrameMessage = WM_APP + 0x6e4,
               PerformanceMessage = WM_APP + 0x6e5, FileIconMessage = WM_APP + 0x6e6,ToolsChangedMessage=WM_APP+0x6e7;
constexpr UINT LinkChangedMessage=WM_APP+0x6e8;
constexpr UINT PlayerIconMessage=WM_APP+0x6e9;
// Base sizes in DIP before the size option scales them.
constexpr float ToolWidth = 360;
constexpr float HistoryWidth=notice_columns::Width,HistoryHeight=notice_columns::Height;
constexpr int HistoryTabHit=153,HistoryRowHit=notice_columns::FirstHit;
constexpr UINT CopyFeedbackDurationMs=1100;
constexpr UINT NoticeMilliseconds = 9000;
constexpr UINT NotificationMilliseconds = 10000;
constexpr int MaxReminders = 10;
// The canvas keeps this fixed size during animations, so no bitmap or render
// target is reallocated per frame; each frame presents only the live area.
// Leave room for the strongest bounce on the 404 x 208 reminder panel.
constexpr float CanvasWidth = 1536;
constexpr int ClipboardItemFirst=10000;
// Auto-hide: how long without activity before tucking, and what stays visible.
constexpr ULONGLONG IdleDelay = 3000, LeaveDelay = 1200;

float Scale(IslandSize size) { return size == IslandSize::Small ? .86f : size == IslandSize::Large ? 1.4f : 1.2f; }

calendar::Date Today() {
    SYSTEMTIME now{};
    GetLocalTime(&now);
    return {now.wYear, now.wMonth, now.wDay};
}
double Seconds() {
    static LARGE_INTEGER frequency = [] { LARGE_INTEGER f{}; QueryPerformanceFrequency(&f); return f; }();
    LARGE_INTEGER now{};
    QueryPerformanceCounter(&now);
    return static_cast<double>(now.QuadPart) / static_cast<double>(frequency.QuadPart);
}
using island_motion::Spring;
}  // namespace

std::vector<IslandMonitor> ConnectedIslandMonitors() { return ConnectedDisplayMonitors(); }

struct IslandWindow::Impl : std::enable_shared_from_this<Impl>, island_motion::Axes {
    HINSTANCE instance;
    Act act;
    HWND hwnd = nullptr;
    unsigned dpi = 96;
    widget::Preferences prefs;
    IslandDisplay display;
    std::optional<IslandMonitor> targetMonitor;
    IslandPresentation view;
    std::unique_ptr<WidgetCanvas> canvas;
    LayeredSurface surface;
    WidgetBitmap bitmap;
    IslandShapeMask shapeMask;
    std::unique_ptr<Impl> preview;
    std::shared_ptr<const WidgetBitmap> cover;
    player_icon::Cache playerIcon;
    std::string coverKey;
    std::uint32_t accent = NoCoverAccent;
    bool expanded = false, hoverExpanded = false, hovered = false, suppressed = false, visible = false;
    bool renderParked=false,userFrame=false;
    bool trackingLeave=false, hoverPaintPending=false;
    // The policy owns visibility. A visible, softly paused surface remains
    // composited; an immersive app can suppress it without losing its DIB.
    bool Paused() const {
        return hwnd && window_layer::RenderPaused(hwnd);
    }
    void ParkRendering() {
        if (!hwnd || renderParked) return;
        renderParked=true;
        trackingLeave=hoverPaintPending=false;
        StopClock();
        StopClockFlip();
        KillTimer(hwnd,BarsTimer);pulseInterval=0;
        KillTimer(hwnd,HoverTimer);KillTimer(hwnd,CollapseTimer);
        KillTimer(hwnd,ContentTimer);
        performanceTarget=nullptr;
        if(performance.Running())performance.SetActive(false);
        WatchOutside(false);
    }
    int pressed = -1, hoverHit = -1;
    IslandHover highlight;
    // Reuse the calendar's short-lived content timer. Nothing runs at rest.
    double hoverAt=-1,artAt=-1,trackAt=-1,playAt=-1,styleAt=-1,historyAt=-1,intervalAt=-1,copyAt=-1;
    double feedbackUntil=-1;
    int previousInterval=0;
    float navigationFrom=26.f,navigationX=26.f;
    POINT pressPoint{};
    bool draggingFile=false;
    bool homeSelectedExplicitly=false;
    float workspaceReveal=0; // Content opacity must not reverse with the shell's bounce.
    Spring previewScale;
    bool sampleRendering=false;
    IslandPage page = IslandPage::Music;
    calendar::Date today = Today();
    IslandTodoSource todos;
    struct CalendarInfo {
        std::wstring lunarDate, mark;
        bool festival = false;
    };
    std::map<int, CalendarInfo> calendarInfo;
    std::vector<IslandTodo> todoRows;
    bool todoCacheValid = false;
    bool todoWritable = true;
    float todoScroll = 0;
    dynamic_island::Weather weather;  // Projection of the weather component.
    CompactData compactData;
    IslandClockFlipState clockFlip;
    std::shared_ptr<IslandToolsData> tools=std::make_shared<IslandToolsData>();
    bool fileDragOver=false;
    island_link::Sheet linkSheet;
    bool linkEnabled=false,linkWasExpanded=false;
    std::string pressedPhone;
    unsigned fileDragCount=0,clipboardRetries=0;
    std::vector<std::wstring> arrivingFiles;
    double fileArrivalAt=-1;
    unsigned stagedCount=0;
    bool clipboardListening = false,fileDropAttached=false;
    std::size_t clipboardOffset=0,fileOffset=0;
    island_tray::Handle tray{island_tray::lens_island_tray_new(),island_tray::lens_island_tray_drop};
    std::optional<island_tray::Point> toolPointer;
    std::string toolPrimary;
    std::vector<std::string> toolDragOrigin;
    IslandPage toolDragPage=IslandPage::Clipboard;
    OrganizerIconCache fileIcons;
    OrganizerDropTarget fileDrop;
    std::atomic<HWND> fileIconTarget{nullptr};
    bool copyFeedback=false;
    int copiedHit=-1;
    DWORD selfCopySequence=0,lastClipboardSequence=0;
    DWORD quietClipboardSequence=0;
    // Keep samples warm for the window's lifetime: the worker posts
    // here, and the UI thread reads the latest snapshot.
    std::atomic<HWND> performanceTarget{nullptr};
    PerformanceMonitor performance{[this] {
        if (const HWND target = performanceTarget.load()) PostMessageW(target, PerformanceMessage, 0, 0);
    }};
    std::optional<performance::Snapshot> performanceSample;
    struct Notice {
        std::string id;
        std::wstring title, time;
        bool transient = false;
        std::function<void()> activate;
        std::shared_ptr<const WidgetBitmap> icon{};
        std::string coalesceKey{};
        unsigned durationMs = NotificationMilliseconds;
        std::function<void(bool)> presented{};
        bool presentationActive = false;
        std::function<float()> audioLevel{};
        std::function<bool()> audioPlaying{};
        std::function<std::wstring()> voiceCaption{};
        std::function<void()> shown{};
        bool update = false;
    };
    using NoticeLease=std::shared_ptr<Notice>;
    NoticeLease notice;
    island_runtime::Mailbox popup{};
    std::array<NoticeLease,MaxReminders+1> leases{};
    std::uint64_t popupRevision=0;
    island_runtime::Offer OfferFor(const std::string& id,const std::string& key={}) const {
        island_runtime::Offer input{};
        input.id=id.size();
        for(unsigned i=0;i<leases.size();++i)if(leases[i]){
            if(leases[i]->id==id)input.sameId|=1u<<i;
            if(leases[i]->coalesceKey==key)input.sameGroup|=1u<<i;
        }
        return input;
    }
    void Publish(const island_runtime::Mailbox& replacement,unsigned keep){
        ++popupRevision;
        popup=replacement;
        notice=popup.active<leases.size()?leases[popup.active]:NoticeLease{};
        for(unsigned i=0;i<leases.size();++i)if(!(keep&(1u<<i)))leases[i].reset();
    }
    void RemovePopups(unsigned mask){
        if(!(mask&popup.transient))return;
        const bool dismiss=(mask&popup.transient&(1u<<popup.active))!=0;
        auto next=popup;
        const auto keep=lens_island_popup_filter(&next,mask);
        Publish(next,keep);
        if(dismiss)DismissNotice();
    }
    ULONGLONG messageStart=0,messageExit=0;
    bool MessagePopup()const{return notice&&notice->transient&&
        island_window::lens_notice_is_message(island_window::Borrow(notice->coalesceKey));}
    void StopMessageMotion(){
        messageStart=messageExit=0;
        if(hwnd)KillTimer(hwnd,MessageFrameTimer);
    }
    void BeginMessageExit(){
        if(!MessagePopup()||notificationDetail||!Animations()){DismissNotice();return;}
        if(!messageExit){
            messageExit=GetTickCount64();
            if(!SetTimer(hwnd,MessageFrameTimer,16,nullptr))DismissNotice();
        }
    }
    static std::wstring LimitMessage(const std::wstring& input,std::size_t limit){
        return input.substr(0,island_window::lens_island_limit_notice(island_window::View(input),limit));
    }
    bool notificationDetail = false;
    float notificationScroll = 0, notificationContentHeight = 0;
    std::shared_ptr<const std::vector<IslandHistoryEntry>> history;
    std::function<bool(std::uint64_t)> openHistoryEntry;
    std::function<void(std::uint64_t)> deleteHistoryEntry;
    notice_columns::Columns inbox;
    HWND noticeSearch=nullptr;
    HFONT noticeSearchFont=nullptr;
    bool sizingColumns=false;
    DWORD lastDividerClick=0;
    std::vector<Notice> reminders;  // Newest first, at most MaxReminders.
#ifdef LENS_SYNTHETIC_PLAYER_ICON
    NotificationIconCache notificationIcons{false};
#else
    NotificationIconCache notificationIcons;
#endif
    mutable std::string notificationDisplayStatus;
    std::function<bool()> notificationAllowed;
    bool transientLayer = false, captionLayer = false, captionFullscreen = false;
    int pageDirection = 1;          // +1 slides in from the right, -1 from the left.
    std::vector<WidgetRect> reminderRows;
    island_paint::CardMap workspaceMap{};
    std::vector<island_paint::Slot> workspaceHits;
    std::array<std::string,6> todoHitIds;
    // Calendar module: the shown month and selected day reset to today on
    // every expansion. Transitions are short time-based curves repainted by
    // ContentTimer only while they run.
    static constexpr int CalendarDayHit=900,CalendarPrevHit=940,CalendarNextHit=941,CalendarTodayHit=942;
    static constexpr int WorkspaceEditFirst=1000;
    island_paint::Calendar calendarState{};
    std::optional<IslandAlmanacReading> almanacReading;
    float viewSlide=0;  // Horizontal page offset applied around the expanded content.
    FrameClock clock;
    float drawnWidth = 0, drawnHeight = 0;
    // Retain a stable allocation through transitions; release expanded high
    // water pixels once the compact shape has settled.
    island_motion::Size surfaceSize{480,260};
    island_window::Activity activity{};
    bool stopping = false;
    bool menuOpen = false;
    WidgetMaterialRuntime glass;
    LumeMaterialParameters lastGlass{};
    EditWidget editWidget;
    CompactStyleHandler setCompactStyle;
    template<class F> static void EachWindow(F action) {
        lens_island_host_visit(&action,[](void* callback,void* owner){
            if(auto live=static_cast<Impl*>(owner)->weak_from_this().lock();live&&!live->stopping)
                (*static_cast<F*>(callback))(live.get());
        });
    }

    Impl(HINSTANCE i, Act a, std::function<bool()> allow = {}, EditWidget edit = {})
        : instance(i), act(std::move(a)), notificationAllowed(std::move(allow)), editWidget(std::move(edit)) {}
    ~Impl() { Stop(); }

    float ScaleFactor() const {
        if(!sampleRendering)return Scale(display.size);
        // The large, strongest-bounce workspace can exceed the fixed preview
        // viewport mid-flight. Fit that foreground while keeping desktop size.
        return island_window::lens_island_preview_scale(previewScale.x,width.x,height.x);
    }
    // Effective DPI folds the size option into the canvas, so layouts stay in base DIP.
    unsigned CanvasDpi() const { return static_cast<unsigned>(std::lround(static_cast<float>(dpi) * ScaleFactor())); }
    int Px(float value) const { return static_cast<int>(std::lround(value * static_cast<float>(CanvasDpi()) / 96.f)); }
    bool HasMedia() const { return view.media.available; }
    bool CompactPlaying() const { return HasMedia() && view.media.playing; }
    ULONGLONG pauseUntil=0,resumeAfter=0;
    WidgetRect resumeHit{};
    bool CompactMedia()const{return CompactPlaying()||pauseUntil!=0;}
    bool CompactLyrics()const{
        return !view.media.playing&&!expanded?!lyricText.empty():dynamic_island::HasLyrics(view.media);
    }
    bool ResumeReady()const{
        if(!pauseUntil||expanded||suppressed||notice||copyFeedback||linkSheet.Active())return false;
        const auto now=GetTickCount64();
        return resumeAfter<=now&&now<pauseUntil&&MusicEnabled(2);
    }
    void CancelResumePress(){
        if(pressed!=island_input::Resume)return;
        pressed=-1;
        if(hwnd&&GetCapture()==hwnd)ReleaseCapture();
    }
    bool HasCompactWidgets() const {
        return display.leftWidget!=dynamic_island::CompactWidget::None||display.rightWidget!=dynamic_island::CompactWidget::None;
    }
    bool ReadMonitor(MONITORINFO& info) const {
        if(targetMonitor){info.rcMonitor=targetMonitor->bounds;info.rcWork=targetMonitor->work;info.dwFlags=targetMonitor->primary?MONITORINFOF_PRIMARY:0;return true;}
        return GetMonitorInfoW(MonitorFromPoint({0,0},MONITOR_DEFAULTTOPRIMARY),&info)!=FALSE;
    }
    bool Glass() const { return display.material == IslandMaterial::Liquid || display.material == IslandMaterial::Frosted; }
    bool Acrylic() const { return display.material == IslandMaterial::Acrylic; }
    bool AboveApplications() const { return display.topmost || transientLayer || captionLayer; }
    bool LiveOverlay() const { return display.topmost && !display.hideFullscreen; }
    bool ReduceMotionForIdle() const {
        // A global fullscreen budget parks desktop widgets, but an island
        // deliberately kept above applications still needs its own animation.
        return window_layer::balancedIdle && !(LiveOverlay() && !Paused() &&
            !suppressed && !window_layer::Suppressed(hwnd));
    }
    bool CaptionPlayback() const { return view.media.playing && dynamic_island::HasLyrics(view.media); }
    bool KeepMediaVisible()const{
        // This affects idle tucking only. Above-game priority still requires lyrics.
        return CompactMedia()&&(CompactLyrics()||playerIcon.NetEase());
    }
    bool MediaLane()const{return HasMedia()&&(!view.media.title.empty()||CompactLyrics());}
    float CaptionSize() const {
        return island_window::lens_island_caption_size(view.media.lyricFontSize,CompactCaption(),
            expanded&&page==IslandPage::Music&&!Workspace());
    }
    float WidgetReserve() const {
        using W=dynamic_island::CompactWidget;
        return (display.leftWidget!=W::None?108.f:0.f)+(display.rightWidget!=W::None?108.f:0.f);
    }
    bool CaptionSurface() const {
        return CaptionPlayback()&&!notice&&!linkSheet.Active()&&!copyFeedback&&!notificationDetail&&
            (!expanded||(page==IslandPage::Music&&dynamic_island::HasExpandedWidget(display.expandedWidgets,dynamic_island::ExpandedWidget::Music)));
    }
    bool Attached() const {return display.shape==IslandShape::Standard;}
    bool Wanted() const { return !suppressed; }  // The idle pill always shows.
    bool musicFocused=false;
    static constexpr int FocusMusicHit=154;
    bool Workspace() const {
        if(musicFocused&&page==IslandPage::Music&&expanded&&
           dynamic_island::HasExpandedWidget(display.expandedWidgets,dynamic_island::ExpandedWidget::Music))return false;
        return display.expandedWidgets.size()!=1||display.expandedWidgets.front()!=dynamic_island::ExpandedWidget::Music;
    }
    void RefreshFeed(island_window::FeedKind kind, bool selected) {
        const auto plan = island_window::lens_island_feed_update(kind, selected, history != nullptr,
            hwnd != nullptr, visible, expanded, clock.Running());
        if (plan.reset) pressed = hoverHit = -1;
        if (plan.music) SetPage(IslandPage::Music);
        else if (plan.place) Place();
    }
    static constexpr int TodoVisibleHitSlots=6;
    island_paint::Workspace WorkspaceSize(float liveWidth=0) const {
        const auto& widgets=display.expandedWidgets;
        return island_paint::lens_island_workspace(widgets.data(),widgets.size(),
            display.calendarStyle==IslandCalendarStyle::ChineseAlmanac,ToolPanelWidth(CanvasWidth),liveWidth,CanvasDpi());
    }
    float ToolPanelWidth(float panelWidth = ToolWidth) const {
        MONITORINFO monitor{sizeof(monitor)};
        const int work=!sampleRendering&&ReadMonitor(monitor)?monitor.rcWork.right-monitor.rcWork.left:-1;
        return island_window::lens_island_tool_width(panelWidth,CanvasWidth,work,dpi,Scale(display.size));
    }
    bool ToolPage() const {return page==IslandPage::Clipboard||page==IslandPage::Files;}

    // The clock and face keep their own row. Side widgets already have a media lane.
    bool compactLyricRow=false,closingLyricRow=false;
    // Let the playback row leave with its spring instead of snapping the
    // header back to the centre on the first paused frame.
    bool ShowingRow()const{return !expanded&&(compactLyricRow||closingLyricRow);}
    bool HasFace() const { return display.face!=IslandFace::None; }
    bool HasTime() const { return display.timeFont!=IslandTimeFont::None; }
    bool SingleLine()const{return !display.compactTimeEnabled&&!HasCompactWidgets();}
    bool CompactCaption()const{return ShowingRow()||(!expanded&&SingleLine());}
    // Reverse from the displayed amount if a second toggle arrives mid-transition.
    double clockAt=-1,mediaFadeAt=-1,captionAt=-1;
    float clockFrom=1,mediaFrom=0;
    bool lastCaption=false;
    float ClockMix()const{
        const float target=display.compactTimeEnabled?1.f:0.f;
        return clockFrom+(target-clockFrom)*Progress(clockAt,.2,island_motion::Curve::Smooth);
    }
    float MediaMix()const{
        const float target=CompactMedia()?1.f:0.f;
        return mediaFrom+(target-mediaFrom)*Progress(mediaFadeAt,.16,island_motion::Curve::Smooth);
    }
    void FadeMedia(){
        mediaFrom=MediaMix();
        mediaFadeAt=StartFeedback(.16);
    }
    void SetPause(ULONGLONG until,ULONGLONG now){
        if(!hwnd||pauseUntil==until)return;
        pauseUntil=until;
        resumeAfter=0;
        resumeHit={};
        CancelResumePress();
        if(hoverHit==island_input::Resume){
            hoverHit=-1;
            SyncHoverExpansion();
        }
        if(until)SetTimer(hwnd,PauseTimer,island_window::lens_island_pause_delay(until,now),nullptr);
        else KillTimer(hwnd,PauseTimer);
    }
    void PauseTimeout(ULONGLONG now){
        if(!pauseUntil)return;
        // A previous WM_TIMER may already be queued when playback resumes.
        if(const auto remaining=island_window::lens_island_pause_delay(pauseUntil,now)){
            SetTimer(hwnd,PauseTimer,remaining,nullptr);
            return;
        }
        const bool show=!expanded&&!notice&&!copyFeedback&&!linkSheet.Active()&&!suppressed;
        if(show)FadeMedia();
        SetPause(0,now);
        if(show)Animate();
    }
    dynamic_island::LyricLine LineAt(double position,bool dragging=false) const {
        const auto previous=lens_island_follow_line(captionState,dragging,!lyricText.empty(),measuredCues.lock()==view.media.lyrics);
        return dynamic_island::CurrentLyric(view.media,position,previous);
    }
    bool WantsLyricRow() const {
        if(!display.compactTimeEnabled||HasCompactWidgets()||!CompactMedia())return false;
        const auto& media=view.media;
        if(pauseUntil&&(compactLyricRow||!lyricText.empty()))return true;
        // Identified music keeps the same layout while artwork or the next cue is pending.
        if(!media.title.empty()&&(media.app.empty()||media.app=="LumaDesk:caption"||
           !media.neteaseSongId.empty()||system_media::LyricPlayer(text::Wide(media.app))))return true;
        return CaptionPlayback()&&!LineAt(Position()).text.empty();
    }
    bool LyricLayoutChanged() const {
        return !expanded&&!notice&&!linkSheet.Active()&&!copyFeedback&&compactLyricRow!=WantsLyricRow();
    }
    void Targets() {
        const auto size=expanded&&Workspace()?WorkspaceSize():island_paint::Workspace{};
        const auto t=island_motion::lens_island_target({
            static_cast<unsigned>(page),ToolPanelWidth(CanvasWidth),WidgetReserve(),
            {size.width,size.height},{linkSheet.Width(),linkSheet.Height()},
            {HistoryWidth,HistoryHeight},{radar::Width,radar::Height},
            expanded,hovered,Attached(),suppressed,
            linkSheet.Active(),copyFeedback,static_cast<bool>(notice),notificationDetail,MessagePopup(),
            Workspace(),homeSelectedExplicitly,!reminders.empty(),HasMedia(),CompactMedia(),
            CompactMedia()&&MediaLane(),CompactLyrics(),display.compactTimeEnabled,HasFace(),HasTime(),
            compactLyricRow,closingLyricRow,!expanded&&WantsLyricRow(),
            lens_island_idle(activity,GetTickCount64(),display.autoHide).idle,KeepMediaVisible()
        });
        page=static_cast<IslandPage>(t.page);
        width.target=t.width; height.target=t.height;
        presence.target=t.presence; tuck.target=t.tuck; shape.target=t.shape;
        compactLyricRow=t.row; closingLyricRow=t.closing;
    }
    void SyncIdleTimer() {
        if (!hwnd) return;
        const auto idle=lens_island_idle(activity,GetTickCount64(),display.autoHide);
        if(idle.delay)SetTimer(hwnd,IdleTimer,idle.delay,nullptr);
        else KillTimer(hwnd, IdleTimer);
    }
    // Keeps the island out for a while after something happens, then tucks it.
    void Activity(ULONGLONG hold = IdleDelay, bool animate = true) {
        lens_island_activity(&activity,GetTickCount64(),hold,false,display.autoPopupEnabled);
        SyncIdleTimer();
        if (!hwnd || !display.autoHide) return;
        if (animate) Animate();
    }
    void AutomaticActivity(ULONGLONG hold = IdleDelay, bool animate = true) {
        if(!lens_island_activity(&activity,GetTickCount64(),hold,true,display.autoPopupEnabled))return;
        SyncIdleTimer();
        if (animate && hwnd && display.autoHide) Animate();
    }
    void ReconcileAutoPopup() {
        if (!hwnd) return;
        // Keep recording queued clipboard data, including a busy retry, without
        // showing a popup for the clipboard contents from before this change.
        quietClipboardSequence = GetClipboardSequenceNumber();
        if (!display.autoPopupEnabled) {
            activity.automatic=0;
            if (copyFeedback) {
                copyFeedback = false;
                KillTimer(hwnd, CopyFeedbackTimer);
                SyncNoticeLayer();
            }
        }
        SyncIdleTimer();
    }
    static bool Animations() {
        BOOL animate = TRUE;
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &animate, 0);
        return animate != FALSE;
    }
    // Starts or continues the spring animation toward the current targets.
    void Animate(bool deferFirstFrame=false) {
        if (!hwnd) return;
        if(Paused()){
            // A pause already active on startup has no previous frame. Allow
            // one settled frame only for a non-hidden surface, then park it.
            if((userFrame||!surface.Width())&&!suppressed&&!window_layer::Suppressed(hwnd))Settle();
            ParkRendering();return;
        }
        Targets();
        if (presence.target > 0 && !visible) {
            lens_island_drive(track.get(),this,{0,0,MotionStyle(),island_motion::Action::Appear,false},&timeline);
            Show(true);
        }
        Pulse();
        if (suppressed || !Animations()) { Settle(); return; }
        // Step once per composed display frame (DwmFlush) with a precise clock;
        // a 15 ms timer drifts against the 15.6 ms tick and visibly judders.
        if (!clock.Running() && !clock.Start(hwnd,FrameMessage)) { Settle(); return; }
        // Pointer movement only updates targets. The compositor already
        // queues the next frame and will see the latest hit at that point.
        if(!deferFirstFrame)Frame();
    }
    void Settle() {
        if (!hwnd) return;
        if(Paused() && ((!userFrame && surface.Width()) || suppressed || window_layer::Suppressed(hwnd))){ParkRendering();return;}
        SettleFeedback();
        Targets();
        lens_island_drive(track.get(),this,{0,0,MotionStyle(),island_motion::Action::Settle,false},&timeline);
        linkSheet.zoneTick=0;
        StopClock();
        if (presence.x <= 0) { Show(false); return; }
        if (!visible) Show(true);
        Place();
    }
    void StopClock() {
        clock.Pause();
        if (hwnd) KillTimer(hwnd, AnimationTimer);
        island_motion::lens_island_track_clear(track.get());
        timeline={};
    }
    // The UI thread owns the Rust curve. Glass borrows its immutable view
    // until a new target, an explicit snap, or the end of this animation.
    std::unique_ptr<island_motion::Track,decltype(&island_motion::lens_island_track_drop)> track{
        island_motion::lens_island_track_new(), &island_motion::lens_island_track_drop};
    island_motion::Timeline timeline{};
    island_motion::Style MotionStyle() const {
        return {static_cast<unsigned>(display.animationSpeed),static_cast<unsigned>(display.bounce)};
    }
    void Frame() {
        if(Paused()){ParkRendering();return;}
        const auto deadline=clock.Deadline(hwnd);
        const island_motion::Drive step{deadline.at,deadline.frequency,MotionStyle(),
            island_motion::Action::Advance,linkSheet.Transition(GetTickCount64())};
        if(lens_island_drive(track.get(),this,step,&timeline)){
            StopClock();
            if (presence.x <= 0) { Show(false); return; }
        }
        Place();
    }
    island_motion::Blink blink{0,GetTickCount64()};
    bool faceMotion=true;
    UINT pulseInterval=0;
    bool Pulse(bool tick=false) {
        if(!hwnd||(tick&&notice)||Paused())return false;
        const bool shown=visible&&!suppressed&&tuck.target<1;
        const bool overlay=linkSheet.Active()||copyFeedback;
        // No audio query for an obscured, hidden or inactive notification.
        const auto speaker=notice;
        const bool voice=shown&&!overlay&&speaker&&speaker->transient&&speaker->audioLevel&&
            speaker->presentationActive&&(!speaker->audioPlaying||speaker->audioPlaying());
        if(!hwnd||notice!=speaker)return false;
        const bool music=page==IslandPage::Music&&(!Workspace()||
            dynamic_island::HasExpandedWidget(display.expandedWidgets,dynamic_island::ExpandedWidget::Music));
        const auto schedule=island_motion::lens_island_pulse(&blink,{
            captionState.end-captionState.now,shown,expanded,overlay,static_cast<bool>(notice),voice,notice&&notice->voiceCaption,
            display.compactTimeEnabled,HasFace(),HasCompactWidgets(),faceMotion,ReduceMotionForIdle(),
            view.media.playing,HasMedia(),CaptionPlayback(),music,CompactCaption(),
            Rolling(),captionState.ink&&CaptionSurface()
        },GetTickCount64(),tick);
        if(schedule.interval!=pulseInterval){
            pulseInterval=schedule.interval;
            if(pulseInterval)SetTimer(hwnd,BarsTimer,pulseInterval,nullptr);
            else KillTimer(hwnd,BarsTimer);
        }
        return schedule.finished;
    }
    void Show(bool show) {
        if (!hwnd || visible == show) return;
        if(!show)StopClockFlip();
        visible = show;
        Pulse();
        if (!show) {
            if (!Paused()) { DetachGlass(); ForgetAcrylicWindow(hwnd); window_layer::WantHidden(hwnd); }
            ShowWindow(hwnd, SW_HIDE); return;
        }
        Place();
        if (AboveApplications())
            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        else {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            desktop_level::Place(hwnd, true);
        }
    }
    island_motion::Monitor Screen(const MONITORINFO& info) const {
        return {static_cast<int>(info.rcWork.left+(info.rcWork.right-info.rcWork.left)/2),
            static_cast<int>(info.rcWork.top),static_cast<int>(info.rcMonitor.top),CanvasDpi(),dpi,ScaleFactor()};
    }
    bool Place() {
        if (!hwnd || !canvas || !visible || suppressed || window_layer::Suppressed(hwnd) || (!userFrame && Paused() && surface.Width())) return false;
        MONITORINFO info{sizeof(info)};
        if (!ReadMonitor(info)) return false;
        const auto frame=island_motion::lens_island_place(Screen(info),width.x,height.x,shape.x,tuck.x,presence.x);
        POINT at{frame.x,frame.y};
        if (!Draw(&at)) return false;
        if (!surface.Upload(bitmap,static_cast<unsigned>(frame.width),static_cast<unsigned>(frame.height)) ||
            !surface.Compose(hwnd,at,{frame.width,frame.height},{},frame.opacity)) return false;
        SubmitGlass(info);
        return true;
    }
    float Radius() const { return island_motion::lens_island_radius(height.x); }
    // Glass follows the capsule's live size, radius and fade.
    void SubmitGlass(const MONITORINFO& info) {
        if (!Glass() || !visible || suppressed) { DetachGlass(); return; }
        static_assert(glass_scope::DynamicIsland==2);
        LumeMaterialParameters p{};
        p.owner=hwnd;
        p.frosted=display.material==IslandMaterial::Frosted;
        p.reducedMotion=!Animations();
        const auto screen=Screen(info);
        if(!p.frosted)MaterialContact(hwnd,width.x*screen.scale,height.x*screen.scale,dpi,p.contactX,p.contactY);
        const bool running=clock.Running();
        RECT origin{};
        const bool anchor=running&&!p.reducedMotion&&!timeline.count&&GetWindowRect(hwnd,&origin);
        if(lens_island_glass(track.get(),this,&timeline,screen,{origin.left,origin.top,anchor,running},&lastGlass,&p))
            SubmitMaterial(glass,p,lastGlass);
    }
    void DetachGlass() {
        glass.Detach();
        lastGlass = {};
    }

    // --- Drawing -------------------------------------------------------------

    island_motion::Drawing MeasureFrame(bool draw) const {
        const bool cards=Workspace()&&page==IslandPage::Music&&!notificationDetail&&!linkSheet.Active();
        const auto deck=cards?WorkspaceSize():island_paint::Workspace{};
        const float limit=draw&&expanded&&!notificationDetail&&!cards?ToolPanelWidth(CanvasWidth):CanvasWidth;
        return island_motion::lens_island_measure(this,{surfaceSize,{deck.width,deck.height},
            {linkSheet.Width(),linkSheet.Height()},{HistoryWidth,HistoryHeight},{radar::Width,radar::Height},
            static_cast<unsigned>(page),limit,CanvasDpi(),expanded,notificationDetail,linkSheet.Active(),
            cards,compactLyricRow,closingLyricRow,draw});
    }
    float Expansion() const { return MeasureFrame(false).expansion; }
    float TrackInk()const{return .6f+.4f*Feedback(trackAt);}
    // ---- lyrics ----
    // Words use absolute player timestamps. Only measured edges of the current
    // line are retained, never a borrowed pointer into an old playback frame.
    ULONGLONG mediaAt=0;
    std::wstring lyricText,lyricFrom,lyricNext;
    island_window::Caption captionState{};
    using Span=dynamic_island::ffi::Span;
    std::vector<Span> wordEdges;
    IslandPixelLyric pixelLyric;
    std::weak_ptr<const std::vector<dynamic_island::LyricCue>> measuredCues;
    float measuredSize=0;
    WidgetTextWeight measuredWeight=WidgetTextWeight::Semibold;
    WidgetTextWeight CaptionWeight() const {
        return CompactCaption()?WidgetTextWeight::Medium:WidgetTextWeight::Semibold;
    }
    void ClearLyric(){
        pixelLyric={};
        lyricText.clear();lyricFrom.clear();lyricNext.clear();
        const auto checked=captionState.checked;
        const auto motion=captionState.motion;
        captionState={};captionState.checked=checked;captionState.motion=motion;
        measuredCues.reset();wordEdges.clear();measuredSize=0;
    }
    double Position() const {
        const auto& media=view.media;
        return island_paint::lens_island_position(media.position,media.duration,GetTickCount64()-mediaAt,
            media.playing,media.positionKnown,media.app.empty());
    }
    float RollDuration() const {
        return island_paint::lens_island_roll_duration(static_cast<unsigned>(display.animationSpeed),CompactCaption());
    }
    bool Rolling() const {
        return lens_island_line_phase(captionState,GetTickCount64(),view.media.playing,RollDuration(),false,false).rolling;
    }
    void MeasureWords(const dynamic_island::LyricLine& line,float size){
        wordEdges.clear();measuredSize=size;measuredWeight=CaptionWeight();measuredCues=view.media.lyrics;
        if(!line.cue||line.live)return;
        const auto ranges=dynamic_island::TimedWordRanges(*line.cue,line.end);
        if(ranges.empty())return;
        wordEdges.reserve(ranges.size());
        float edge=0.f;
        std::size_t last=0;
        const auto measure=[&](std::size_t count){
            return pixelLyric.ink?pixelLyric.edges[count]:canvas->MeasureText(lyricText.substr(0,count),size,measuredWeight);
        };
        for(std::size_t i=0;i<ranges.size();++i){
            const auto& span=ranges[i];const auto& word=line.cue->words[i];
            const float begin=last==span.begin?edge:measure(span.begin);
            const float end=measure(span.end);
            if(!island_window::lens_island_valid_edges(edge,begin,end)){wordEdges.clear();return;}
            wordEdges.push_back({word.start,word.end,begin,end});
            edge=end;last=span.end;
        }
    }
    void TrackLyric() {
        const auto now=GetTickCount64();
        if(lens_island_motion_due(&captionState,now))captionState.motion=Animations();
        const bool dragging=ShowScrub();
        const auto playhead=dragging?view.media.duration*scrubFraction:Position();
        const auto line=LineAt(playhead,dragging);
        const auto size=CaptionSize();
        const auto pixelDpi=CompactCaption()?CanvasDpi():0u;
        using island_window::View;
        const island_window::Line input{View(lyricText),View(lyricNext),View(line.text),View(line.next),
            line.start,line.end,playhead,now,view.media.lyricOffsetMs,RollDuration(),
            line.live,view.media.playing,dragging,
            measuredSize!=size||measuredWeight!=CaptionWeight()||pixelLyric.dpi!=pixelDpi,
            measuredCues.lock()!=view.media.lyrics};
        const auto plan=lens_island_track_line(&captionState,input);
        if(plan.roll)lyricFrom=std::move(lyricText);
        if(plan.dropPrevious)lyricFrom.clear();
        if(plan.change)lyricText.assign(line.text);
        if(plan.reflow)pixelLyric.Prepare(lyricText,size,pixelDpi);
        if(plan.measure)MeasureWords(line,size);
        if(plan.next)lyricNext.assign(line.next);
        Pulse();
    }
    bool ShowLyric() {
        if(!dynamic_island::HasLyrics(view.media))return false;
        TrackLyric();return !lyricText.empty();
    }
    island_paint::Media PaintMedia(bool dragging=false) const {
        const auto& m=view.media;
        return {island_paint::View(m.title),island_paint::View(m.artist),
            island_paint::Image(cover),island_paint::Image(playerIcon.Image()),GetTickCount64(),
            dragging?m.duration*scrubFraction:Position(),m.duration,m.spectrum,m.energy,
            TrackInk(),Feedback(artAt),Feedback(playAt),accent,m.available,m.playing,
            !expanded&&SingleLine()&&!faceMotion,Glass()||Acrylic(),view.english};
    }
    island_paint::Lyrics PaintLyrics() const {
        const auto now=GetTickCount64();
        const auto& s=captionState;
        const auto phase=lens_island_line_phase(s,now,view.media.playing,RollDuration(),CompactCaption(),!lyricNext.empty());
        const bool lift=phase.lookahead&&LineAt(Position()+.12).start>s.start;
        const auto& px=pixelLyric;
        return {island_paint::View(lyricText),island_paint::View(lyricFrom),island_paint::View(lyricNext),
            s.start,s.end,s.now,phase.elapsed,wordEdges.data(),wordEdges.size(),
            px.ink?&px.ink:nullptr,px.sung?&px.sung:nullptr,px.width,px.height,px.dpi/96.f,
            px.ink?px.ink->width:0u,px.ink?px.ink->height:0u,CaptionSize(),TrackInk(),s.progress,s.previous,
            phase.phase,static_cast<unsigned>(display.bounce),CompactCaption(),!expanded||Workspace(),
            expanded&&dynamic_island::CaptionOnly(view.media),view.media.playing,s.live,s.motion,lift};
    }
    void CommitInk(island_paint::Ink ink) {
        if(lens_island_caption_ink(&captionState,ink.drawn,ink.progress,ink.moving))Pulse();
    }
    void Compact(float w,float h,float alpha) {
        if(alpha<=.01f)return;
        const auto media=PaintMedia();
        const auto paint=island_paint::Paint(*canvas);
        const auto lane=island_paint::lens_island_compact(paint,&media,{
            compactData.time,blink.start,w,h,alpha,shape.x,ClockMix(),MediaMix(),Feedback(styleAt),
            static_cast<unsigned char>(display.face),static_cast<unsigned char>(display.timeFont),
            faceMotion,ReduceMotionForIdle(),ShowingRow(),display.leftWidget!=dynamic_island::CompactWidget::None,
            display.rightWidget!=dynamic_island::CompactWidget::None,MediaLane(),
            !expanded&&!view.media.playing&&MusicEnabled(2)
        });
        resumeHit=lane.resume;
        if(lane.widgets){
            DrawCompact(*canvas,display.leftWidget,lane.left,compactData,weather,performanceSample,view.english,lane.widgetAlpha);
            DrawCompact(*canvas,display.rightWidget,lane.right,compactData,weather,performanceSample,view.english,lane.widgetAlpha,true);
        }
        if(lane.alpha<=0)return;
        // Keep the cached raster, measured word edges and cue timestamp together
        // until the exit finishes. A paused player can drop its lyric source.
        const bool lyric=view.media.playing?ShowLyric():!lyricText.empty();
        if(!lane.widgets&&lastCaption!=lyric){
            lastCaption=lyric;
            captionAt=lane.single?StartFeedback(.13):-1;
        }
        const auto timing=PaintLyrics();
        CommitInk(island_paint::lens_island_lane(paint,&media,&timing,lane,Progress(captionAt,.13)));
    }
#include "platform/windows/dynamic_island/music_page.inl"
    void Navigation(float w,float alpha) {
        if(alpha<=.01f)return;
        auto& c=*canvas;
        navigationX=island_paint::lens_island_navigation(island_paint::Paint(c),{
            Tabs(),{highlight(150),0,highlight(151),highlight(152),highlight(HistoryTabHit),highlight(radar::Tab)},
            navigationFrom,pageFade.x,alpha,history&&inbox.HasUnread(*history)
        });
        if(page==IslandPage::Music&&!Workspace())MusicHeader(w,alpha);
        if(page==IslandPage::History&&history&&w>=454){
            inbox.Filters(c,w,4,alpha,highlight,view.english,island_paint::View(view.time));
            c.Offset(-5,4);SettingsGear(w,alpha);c.Offset(0,0);
        }
    }
    static std::size_t FileColumns(float w) {return island_tray::lens_island_file_columns(w);}
    island_tray::Grid ToolGrid(float w,float h) const {
        const bool clips=page==IslandPage::Clipboard;
        return {clips?tools->history.size():tools->files.size(),clips?clipboardOffset:fileOffset,w,h,viewSlide,clips};
    }
    std::vector<std::string> ToolIds(bool clipboard) const {
        std::vector<std::string> ids;
        if(clipboard)for(const auto& entry:tools->history)ids.push_back(std::to_string(entry->id));
        else for(const auto& path:tools->files)ids.push_back(text::Utf8(path));
        return ids;
    }
    island_tray::Point ToolPoint(LPARAM l) const {
        const float scale=96.f/static_cast<float>(CanvasDpi());
        return {GET_X_LPARAM(l)*scale-viewSlide,GET_Y_LPARAM(l)*scale};
    }
    bool SameToolOrder() const {
        return toolDragPage==page&&ToolIds(page==IslandPage::Clipboard)==toolDragOrigin;
    }
    void ReleaseToolDrag(){
        toolPointer.reset();toolPrimary.clear();toolDragOrigin.clear();
        pressed=hoverHit=-1;
        if(hwnd&&GetCapture()==hwnd)ReleaseCapture();
    }
    void CancelToolDrag(){
        if(!toolPointer)return;
        lens_island_tray_end(tray.get(),ToolGrid(width.x,height.x),false);
        ReleaseToolDrag();
    }
    void BeginToolDrag(LPARAM l){
        if(!ToolPage())return;
        const auto start=ToolPoint(MAKELPARAM(pressPoint.x,pressPoint.y));
        if(!lens_island_tray_begin(tray.get(),ToolGrid(width.x,height.x),pressed,start,ToolPoint(l),Seconds()))return;
        toolDragPage=page;toolPointer=ToolPoint(l);
        const bool clipboard=page==IslandPage::Clipboard;
        toolDragOrigin=ToolIds(clipboard);
        toolPrimary=toolDragOrigin[static_cast<std::size_t>(pressed-(clipboard?ClipboardItemFirst:3100))];
        copiedHit=-1;KillTimer(hwnd,CopyFeedbackTimer);KillTimer(hwnd,CollapseTimer);
    }
    void PreviewToolDrag(bool scroll=false){
        if(!toolPointer)return;
        if(!SameToolOrder()){CancelToolDrag();return;}
        auto& offset=page==IslandPage::Clipboard?clipboardOffset:fileOffset;
        offset=lens_island_tray_move(tray.get(),ToolGrid(width.x,height.x),*toolPointer,Seconds(),scroll);
    }
    void EndToolDrag(bool commit) {
        if(!toolPointer)return;
        const auto change=lens_island_tray_end(tray.get(),ToolGrid(width.x,height.x),commit&&SameToolOrder());
        const auto move=[change](auto& items){
            const auto from=items.begin()+static_cast<std::ptrdiff_t>(change.from);
            const auto to=items.begin()+static_cast<std::ptrdiff_t>(change.to);
            if(from<to)std::rotate(from,from+1,to+1);
            else std::rotate(to,from,from+1);
        };
        const bool changed=change.from!=change.to;
        if(changed){
            if(page==IslandPage::Clipboard)move(tools->history);
            else move(tools->files);
        }
        ReleaseToolDrag();
        if(changed)NotifyTools();
        Activity();if(hwnd)Place();
    }
    void DragStagedOutside() {
        if(!toolPointer||toolDragPage!=IslandPage::Files||!SameToolOrder()){CancelToolDrag();return;}
        const auto& ids=toolDragOrigin;
        const auto found=std::find(ids.begin(),ids.end(),toolPrimary);
        if(found==ids.end()){EndToolDrag(false);return;}
        const auto path=tools->files[static_cast<std::size_t>(found-ids.begin())];
        EndToolDrag(false);
        draggingFile=true;KillTimer(hwnd,CollapseTimer);
        const auto effect=DragPathsOutWithEffect(hwnd,{path},DROPEFFECT_COPY|DROPEFFECT_MOVE|DROPEFFECT_LINK);
        draggingFile=false;
        const auto held=std::find(tools->files.begin(),tools->files.end(),path);
        const auto index=static_cast<std::size_t>(held-tools->files.begin());
        const bool moved=(effect&DROPEFFECT_MOVE)!=0;
        const bool exists=!moved&&GetFileAttributesW(path.c_str())!=INVALID_FILE_ATTRIBUTES;
        if(island_window::lens_island_file_action(index,tools->files.size(),moved,exists)==island_window::File::Remove)
            RemoveStaged(index);
        if(hwnd){Hover(false);Activity();Animate();}
    }
    void ToolsView(float w,float h,float alpha){
        if(toolPointer&&!SameToolOrder())CancelToolDrag();
        auto& offset=page==IslandPage::Clipboard?clipboardOffset:fileOffset;
        const auto count=ToolGrid(w,h).count;
        const auto shown=page==IslandPage::Clipboard?5u:FileColumns(w);
        offset=std::min(offset,count>shown?count-shown:0);
        // Materialize only the visible labels, keeping the image lease alive
        // until Rust finishes the current row. No clipboard payload is loaded.
        struct Row { Impl* owner; std::wstring label; std::shared_ptr<const WidgetBitmap> image; };
        Row row{this,{},{}};
        island_tray::Frame frame{ToolGrid(w,h),Seconds(),fileArrivalAt,&row,
            [](void* context,std::size_t index) noexcept ->island_tray::Item {
                auto& r=*static_cast<Row*>(context);
                auto& ui=*r.owner;
                int arrival=-1;
                unsigned kind=0;
                if(ui.page==IslandPage::Clipboard){
                    const auto& clip=*ui.tools->history[index];
                    kind=static_cast<unsigned>(clip.kind);
                    r.label=IslandClipLabel(clip,ui.view.english);
                    r.image=clip.thumbnail;
                }else{
                    const auto& path=ui.tools->files[index];
                    r.label=std::filesystem::path(path).filename().wstring();
                    r.image=ui.fileIcons.Find(path);
                    const auto it=std::find(ui.arrivingFiles.begin(),ui.arrivingFiles.end(),path);
                    if(it!=ui.arrivingFiles.end())arrival=static_cast<int>(it-ui.arrivingFiles.begin());
                }
                return {island_paint::View(r.label),island_paint::Image(r.image),kind,
                    r.image?r.image->width:0u,r.image?r.image->height:0u,arrival};
            },highlight,alpha,copiedHit,stagedCount,view.english,!Animations(),fileDragOver};
        const bool moving=lens_island_tray_draw(tray.get(),island_paint::Paint(*canvas),&frame);
        if(hwnd){
            if(moving)SetTimer(hwnd,ToolReorderTimer,16,nullptr);
            else KillTimer(hwnd,ToolReorderTimer);
        }
    }
    // --- Calendar module ---------------------------------------------------------
    static constexpr double HoverSeconds=.14;
    void ResetCalendar() { island_paint::lens_island_calendar_reset(&calendarState,today); }
    float Progress(double start,double seconds,island_motion::Curve curve=island_motion::Curve::Linear) const {
        return start<0?1.f:island_motion::lens_island_feedback(MotionStyle().speed,Seconds(),start,seconds,curve);
    }
    double StartFeedback(double seconds=.17){
        if(Paused())return -1;
        const auto plan=island_window::lens_island_animation_start({Seconds(),feedbackUntil,seconds,MotionStyle().speed,
            hwnd!=nullptr,visible,suppressed,sampleRendering,faceMotion,ReduceMotionForIdle()});
        if(plan.timer&&!SetTimer(hwnd,ContentTimer,plan.timer,nullptr))return -1;
        feedbackUntil=plan.until;
        return plan.start;
    }
    float Feedback(double at,double seconds=.17)const{
        return Progress(at,seconds,island_motion::Curve::Cubic);
    }
    void SettleFeedback(){
        clockAt=mediaFadeAt=captionAt=-1;
        if(!expanded&&SingleLine()&&CompactPlaying())
            lastCaption=dynamic_island::HasLyrics(view.media)&&!LineAt(Position()).text.empty();
        hoverAt=artAt=trackAt=playAt=styleAt=historyAt=intervalAt=copyAt=feedbackUntil=-1;
        highlight={};
        highlight.current=hoverHit>0&&hoverHit!=299?hoverHit:-1;
    }
    bool ContentAnimating() const {
        const double now=Seconds();
        return now<feedbackUntil||island_paint::lens_island_calendar_active(&calendarState,now);
    }
    void ContentTick() {
        if(!hwnd)return;
        if(!ContentAnimating()){KillTimer(hwnd,ContentTimer);if(!clock.Running())Place();return;}
        if(!clock.Running())Place();
    }
    void CalendarAction(int hit,int wheel=0) {
        const bool animate=hwnd&&Animations();
        if(!island_paint::lens_island_calendar_action(&calendarState,today,hit,wheel,Seconds(),animate,
                                                  display.calendarStyle==IslandCalendarStyle::ChineseAlmanac))return;
        if(animate)SetTimer(hwnd,ContentTimer,15,nullptr);
        Place();
    }
    static int CalendarKey(calendar::Date d) { return d.year * 10000 + d.month * 100 + d.day; }
    const CalendarInfo& CachedCalendarInfo(calendar::Date d) {
        const int key = CalendarKey(d);
        const auto found = calendarInfo.find(key);
        if (found != calendarInfo.end()) return found->second;
        const auto lunar = calendar::LookupLunar(d);
        CalendarInfo info;
        info.lunarDate = text::Wide(lunar.lunarDate);
        if (!lunar.festivals.empty()) {
            info.mark = text::Wide(lunar.festivals.front());
            info.festival = true;
        } else if (!lunar.solarTerm.empty()) {
            info.mark = text::Wide(lunar.solarTerm);
        }
        if (calendarInfo.size() >= 256) calendarInfo.clear();
        return calendarInfo.emplace(key, std::move(info)).first->second;
    }
    void CalendarCard(WidgetRect card,float alpha) {
        if(alpha<=.01f)return;
        if(!calendarState.month.year)ResetCalendar();
        if(display.calendarStyle==IslandCalendarStyle::ChineseAlmanac){
            const auto calendarSelected=calendarState.selected;
            if(!almanacReading||almanacReading->date!=calendarSelected)almanacReading=ReadIslandAlmanac(calendarSelected);
            const bool sun=calendarSelected==today&&weather.available&&!weather.failed;
            DrawIslandAlmanacCard(*canvas,card,*almanacReading,sun?weather.sunrise:L"",sun?weather.sunset:L"",view.english,alpha);
            return;
        }
        island_paint::CalendarView data{this,[](void* ctx,calendar::Date d) noexcept -> island_paint::LunarInfo {
            const auto& info=static_cast<Impl*>(ctx)->CachedCalendarInfo(d);
            return {island_paint::View(info.lunarDate),island_paint::View(info.mark),info.festival};
        },island_paint::View(weather.condition),today,weather.temperature,weather.low,weather.high,weather.code,
            viewSlide,{},highlight(CalendarPrevHit),highlight(CalendarNextHit),highlight(CalendarTodayHit),
            view.english,weather.available,weather.isDay,weather.hasRange};
        for(int day=1;day<=31;++day)data.hot[day]=highlight(CalendarDayHit+day);
        const auto previous=calendarState.pillAt;
        const bool animate=hwnd&&Animations();
        const auto hits=island_paint::lens_island_calendar(island_paint::Paint(*canvas),&calendarState,&data,card,alpha,Seconds(),animate);
        if(animate&&previous!=calendarState.pillAt)SetTimer(hwnd,ContentTimer,15,nullptr);
        for(unsigned i=0;i<hits.count;++i)workspaceHits.push_back({hits.values[i].area,hits.values[i].id});
    }
    void EnsureTodoRows() {
        if(todoCacheValid)return;
        todoRows=todos.forDay?todos.forDay(today):std::vector<IslandTodo>{};
        std::stable_partition(todoRows.begin(),todoRows.end(),[](const auto& task){return !task.completed;});
        todoWritable=!todos.writable||todos.writable();
        todoCacheValid=true;
        todoScroll=island_paint::lens_island_todo_scroll(todoRows.size(),todoScroll,0);
    }
    void TodoCard(WidgetRect card,float alpha) {
        if(alpha<=.01f)return;
        EnsureTodoRows();
        const auto done=static_cast<std::size_t>(std::count_if(todoRows.begin(),todoRows.end(),[](const auto& task){return task.completed;}));
        island_paint::TodoView data{todoRows.data(),todoRows.size(),done,
            [](const void* rows,std::size_t index) noexcept -> island_paint::TodoText {
                const auto& task=static_cast<const IslandTodo*>(rows)[index];
                return {island_paint::View(task.title),island_paint::View(task.time),task.color,task.completed};
            },todoScroll,highlight(720),{},{},todoWritable,view.english};
        for(int slot=0;slot<TodoVisibleHitSlots;++slot){
            data.toggle[slot]=highlight(800+slot);
            data.edit[slot]=highlight(810+slot);
        }
        const auto hits=island_paint::lens_island_todos(island_paint::Paint(*canvas),card,&data,alpha);
        for(unsigned i=0;i<hits.count;++i){
            const auto& hit=hits.values[i];
            if(hit.id!=720){
                const auto slot=static_cast<std::size_t>(hit.id%10);
                if(hit.row>=todoRows.size()||slot>=todoHitIds.size())continue;
                todoHitIds[slot]=todoRows[hit.row].id;
            }
            workspaceHits.push_back({hit.area,hit.id});
        }
    }
    bool ClockFlipShown()const{
        return island_window::lens_island_flip_visible({linkSheet.Active(),visible,suppressed,expanded,static_cast<bool>(notice),
            notificationDetail,sampleRendering,!(tuck.target<1),page==IslandPage::Music,display.clockStyle==IslandClockStyle::Flip,
            dynamic_island::HasExpandedWidget(display.expandedWidgets,dynamic_island::ExpandedWidget::Clock)});
    }
    void StopClockFlip(){clockFlip.Stop();if(hwnd)KillTimer(hwnd,ClockFlipTimer);}
    void TickClockFlip(){
        const auto now=GetTickCount64();
        if(clockFlip.Observe(compactData.time,now,ClockFlipShown())){
            // A short-lived timer for this transition only; no idle polling or worker.
            if(!SetTimer(hwnd,ClockFlipTimer,16,nullptr))clockFlip.Stop();
        }else if(!clockFlip.Active(now))KillTimer(hwnd,ClockFlipTimer);
    }
    void ClockCard(WidgetRect card,float alpha) {
        const auto now=GetTickCount64();
        const bool flipping=ClockFlipShown()&&clockFlip.Active(now);
        DrawIslandClockCard(*canvas,card,compactData.time,view.english,display.clockStyle,alpha,
            flipping?&clockFlip.previous:nullptr,flipping?clockFlip.Progress(now):1.f);
    }
    void CountdownCard(WidgetRect card,float alpha) {
        DrawIslandCountdownCard(*canvas,card,display,today,view.english,alpha);
    }
    static int WorkspaceEditAction(dynamic_island::ExpandedWidget widget) {
        return WorkspaceEditFirst+static_cast<int>(widget);
    }
    void WorkspaceView(float w,float,float alpha) {
        workspaceHits.clear();todoHitIds.fill({});
        using W=dynamic_island::ExpandedWidget;
        const auto& widgets=display.expandedWidgets;
        const island_paint::Deck deck{
            this,[](void* ctx,W kind,WidgetRect card,float ink,float slide)noexcept{
                auto& ui=*static_cast<Impl*>(ctx);
                ui.viewSlide=slide;
                switch(kind){
                case W::Countdown:ui.CountdownCard(card,ink);break;
                case W::CalendarWeather:ui.CalendarCard(card,ink);break;
                case W::Clock:ui.ClockCard(card,ink);break;
                case W::System:DrawIslandPerformanceCard(*ui.canvas,card,ui.performanceSample,ReadIslandBatteries(),ui.view.english,ink);break;
                case W::Music:ui.DrawMusicCard(card,ink);break;
                case W::Focus:{
                    const auto hit=island_paint::lens_island_focus_card(island_paint::Paint(*ui.canvas),card,ink,ui.view.remaining,
                        ui.view.focusing,ui.view.finished,ui.view.english,ui.highlight(ui.view.focusing?701:700));
                    ui.workspaceHits.push_back({hit.area,hit.id});
                    break;
                }
                case W::Todos:ui.TodoCard(card,ink);break;
                }
            },widgets.data(),widgets.size(),WorkspaceSize(w),w,alpha,viewSlide,view.english};
        workspaceMap=island_paint::lens_island_cards(island_paint::Paint(*canvas),&deck);
        viewSlide=deck.slide;
    }

    void PaintNotice(float w,float h) {
        const auto now=GetTickCount64();
        const auto currentLease=notice;
        const auto& n=*currentLease;
        const auto kind=!MessagePopup()?0u:n.coalesceKey=="ai"?3u:n.coalesceKey=="qq"?2u:1u;
        const bool voice=static_cast<bool>(n.audioLevel);
        const bool captioned=n.transient&&static_cast<bool>(n.voiceCaption);
        // Borrow only the sanitized, already-visible payload. The receiver
        // retains ownership of permission checks, callbacks and audio devices.
        const auto progress=island_runtime::lens_island_message(now,messageStart,messageExit);
        const auto caption=captioned&&!kind? n.voiceCaption():std::wstring{};
        const island_paint::Notice current{
            island_paint::View(n.time),island_paint::View(n.title),island_paint::View(caption),island_paint::Image(n.icon),
            w,h,highlight(410),voice?n.audioLevel():0.f,
            progress.enter,progress.leave,
            notificationScroll,kind,view.english,n.transient,n.update,voice,captioned,static_cast<bool>(n.activate),notificationDetail
        };
        const auto scroll=island_paint::lens_island_notice(island_paint::Paint(*canvas),&current);
        if(scroll.changed){notificationContentHeight=scroll.height;notificationScroll=scroll.position;}
    }
    void OpenNotificationDetail() {
        if(!notice||!island_window::lens_island_detail(notice->transient,bool(notice->activate),
            MessagePopup(),bool(notice->voiceCaption),notificationDetail))return;
        StopMessageMotion();
        if(MessagePopup())KillTimer(hwnd,NoticeTimer);
        notificationDetail = true;
        notificationScroll = notificationContentHeight = 0;
        // While reading a message, wait for explicit collapse or outside click.
        // Opening the reminder does not create another delivery or history entry.
        Expand(true);
    }
    bool ShowNotice(const std::string& id, const std::wstring& title, const std::wstring& time,
                    std::function<void()> shown) {
        if(linkSheet.Active())return false;
        // In the desktop layer windows may cover the island, so the reminder
        // would count as delivered unseen; the normal popup takes it instead.
        if (!hwnd || Paused() || suppressed || window_layer::Suppressed(hwnd)) return false;
        if(window_layer::enabled && window_layer::ReadContext().foreignForeground)return false;
        auto input=OfferFor(id);
        input.reminder=true;
        auto pending=popup;
        const auto plan=lens_island_popup_offer(&pending,input,0);
        if(plan.change==island_runtime::Change::Reject)return false;
        copyFeedback=false;copiedHit=-1;KillTimer(hwnd,CopyFeedbackTimer);
        homeSelectedExplicitly=false;
        const Notice next{id, title, time, false, {}, {}};
        reminders.erase(std::remove_if(reminders.begin(), reminders.end(), [&](const Notice& n) { return n.id == id; }), reminders.end());
        reminders.insert(reminders.begin(), next);
        if (reminders.size() > static_cast<std::size_t>(MaxReminders)) reminders.resize(static_cast<std::size_t>(MaxReminders));
        auto lease=std::make_shared<Notice>(next);
        lease->shown=std::move(shown);
        leases[plan.write]=lease;
        Publish(pending,plan.keep);
        if(plan.change==island_runtime::Change::Queue)return true;
        if (expanded) Expand(false);
        if(notice==lease)ArmNotice();
        return true;
    }
    const char* NotificationBlockReason() const {
        if (!hwnd || !prefs.enabled) return "stopped";
        if (Paused() || suppressed || window_layer::Suppressed(hwnd)) return "suppressed";
        MONITORINFO monitor{sizeof(monitor)}; RECT area{};
        if(ReadMonitor(monitor))area=monitor.rcWork;else GetWindowRect(hwnd,&area);
        // Use the target screen, including while the idle capsule is tucked
        // above its edge. Global BUSY can describe a different monitor.
        const bool protectedOnTarget=window_layer::Protected(area,window_layer::ReadContext(),true);
        if(protectedOnTarget)return "fullscreen";
        if(notificationAllowed)return notificationAllowed()?"ready":"unavailable";
        const auto desktop=OpenInputDesktop(0,FALSE,DESKTOP_READOBJECTS);
        if(!desktop)return "locked";
        wchar_t name[80]{};DWORD bytes=0;
        const bool present=GetUserObjectInformationW(desktop,UOI_NAME,name,sizeof(name),&bytes)&&_wcsicmp(name,L"Default")==0;
        CloseDesktop(desktop);
        if(!present)return "locked";
        QUERY_USER_NOTIFICATION_STATE state=QUNS_NOT_PRESENT;
        if(FAILED(SHQueryUserNotificationState(&state)))return "system-unavailable";
        if(AllowIslandNotificationState(state,protectedOnTarget))return "ready";
        switch(state){
        case QUNS_NOT_PRESENT:return "not-present";
        case QUNS_RUNNING_D3D_FULL_SCREEN:return "exclusive-fullscreen";
        case QUNS_PRESENTATION_MODE:return "presentation";
        case QUNS_QUIET_TIME:return "quiet-time";
        default:return "system-unavailable";
        }
    }
    bool NotificationsAllowed() const {
        const auto* reason=NotificationBlockReason();
        if(notificationDisplayStatus!=reason){
            notificationDisplayStatus=reason;
            diag::Log("island-notifications",std::string("display-gate=")+reason);
        }
        return notificationDisplayStatus=="ready";
    }
    bool HideInFullscreen() const {
        return transientLayer || (captionLayer ? !captionFullscreen : display.hideFullscreen);
    }
    void SyncNoticeLayer(bool force=false) {
        const bool next = linkSheet.Active() || copyFeedback || (notice && notice->transient);
        const bool caption=CaptionSurface();
        const bool fullscreen=caption&&view.media.lyricsFullscreen;
        if (!force&&transientLayer == next&&captionLayer==caption&&captionFullscreen==fullscreen) return;
        const bool wasAbove=AboveApplications();
        transientLayer = next;
        captionLayer=caption;
        captionFullscreen=fullscreen;
        if (!hwnd) return;
        window_layer::ConfigureIsland(hwnd, AboveApplications(), HideInFullscreen(), LiveOverlay());
        if(!force&&wasAbove==AboveApplications())return;
        if (AboveApplications()) {
            RemovePropW(hwnd, lume::window_ids::DesktopWidgetProp);
            desktop_level::Forget(hwnd);
            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        } else {
            SetPropW(hwnd, lume::window_ids::DesktopWidgetProp, reinterpret_cast<HANDLE>(1));
            SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
            desktop_level::Place(hwnd, false);
        }
    }
    void ArmNotice() {
        const auto lease=notice;
        copyFeedback=false;copiedHit=-1;KillTimer(hwnd,CopyFeedbackTimer);
        SyncNoticeLayer();
        if (!notice || notice!=lease || !hwnd) return;
        StopMessageMotion();
        if(MessagePopup()&&Animations()&&SetTimer(hwnd,MessageFrameTimer,16,nullptr))messageStart=GetTickCount64();
        const UINT duration = notice->transient ? notice->durationMs : NoticeMilliseconds;
        SetTimer(hwnd, NoticeTimer, duration, nullptr);
        PresentNotice(true);
        if(!hwnd||notice!=lease)return;
        Activity(duration);
        Animate();
        if(!hwnd||notice!=lease)return;
        if(notice&&notice->transient)diag::Log("island-notifications","capsule-start type="+
            (notice->coalesceKey.empty()?std::string("reminder"):notice->coalesceKey)+" durationMs="+std::to_string(duration));
        if (notice) {
            auto shown = std::exchange(notice->shown, {});
            if (shown) shown();
        }
    }
    void PresentNotice(bool present) {
        if (!notice || !notice->transient || notice->presentationActive == present) return;
        const auto current=notice;
        current->presentationActive = present;
        if (current->presented) current->presented(present);
        Pulse();
    }
    bool ShowNotification(const IslandNotification& value) {
        using island_runtime::Change;
        if(linkSheet.Active()||!NotificationsAllowed())return false;
        const bool message=island_window::lens_notice_is_message(island_window::Borrow(value.icon));
        const auto& key=message?value.icon:value.coalesceKey;
        auto input=OfferFor(value.id,key);
        input.title=value.title.size();input.key=value.coalesceKey.size();input.duration=value.durationMs;
        input.detail=notificationDetail;input.voiced=notice&&notice->presented;
        input.message=message;input.immediate=value.immediate;input.requireImmediate=value.requireImmediate;
        auto pending=popup;
        const auto revision=popupRevision;
        const auto plan=lens_island_popup_offer(&pending,input,GetTickCount64());
        if(plan.change==Change::Reject)return false;
        auto next=std::make_shared<Notice>(Notice{value.id, LimitMessage(value.body,plan.body),
            LimitMessage(value.title,plan.title),true,value.activate,notificationIcons.Load(value.icon,value.app),
            key,plan.duration,value.presented,false,value.audioLevel,value.audioPlaying,value.voiceCaption,
            value.shown,value.icon=="update"});
        if(revision!=popupRevision)return false;
        bool revised=false;
        if(plan.change==Change::Refresh){
            // Keep the existing audio lease and timer when only text changes.
            next->presented=notice->presented;
            next->presentationActive=notice->presentationActive;
            next->audioLevel=notice->audioLevel;
            next->audioPlaying=notice->audioPlaying;
            next->voiceCaption=notice->voiceCaption;
            revised=message&&(notice->title!=next->title||notice->time!=next->time);
        }else if(plan.change==Change::Interrupt||plan.change==Change::Replace){
            const auto previous=notice;
            PresentNotice(false);
            if(revision!=popupRevision){
                if(hwnd&&notice==previous)PresentNotice(true);
                return false;
            }
        }
        leases[plan.write]=next;
        Publish(pending,plan.keep);
        if(plan.change==Change::Queue)return true;
        if(plan.change==Change::Refresh){
            auto shown=std::exchange(next->shown,{});
            if(revised)notificationScroll=0;
            Place();
            if(revised&&shown)shown();
            return true;
        }
        if(plan.change==Change::Interrupt){
            notificationDetail=false;
            notificationScroll=notificationContentHeight=0;
        }
        if(plan.change!=Change::Replace&&expanded)Expand(false);
        if(notice==next)ArmNotice();
        return plan.change!=Change::Present||(notice&&notice->transient);
    }
    void ClearNotifications() {RemovePopups(~0u);}
    void DismissNotice(bool all = false) {
        StopMessageMotion();
        if (!notice) return;
        const auto previous=notice;
        PresentNotice(false);
        if(notice!=previous)return;
        if (notificationDetail) {
            notificationDetail = false;
            notificationScroll = notificationContentHeight = 0;
            Expand(false);
        }
        if(notice!=previous)return;
        if(notice->transient)diag::Log("island-notifications","capsule-end type="+
            (notice->coalesceKey.empty()?std::string("reminder"):notice->coalesceKey));
        if (hwnd) KillTimer(hwnd, NoticeTimer);
        auto pending=popup;
        const auto revision=popupRevision;
        const auto keep=lens_island_popup_advance(&pending,all,hwnd!=nullptr,suppressed,this,
            []()noexcept{return GetTickCount64();},
            [](void* ctx)noexcept{return static_cast<Impl*>(ctx)->NotificationsAllowed();});
        if(revision!=popupRevision){
            // A nested display check changed the waiting cards. Let the next
            // tick consider the current queue without dropping its new arrivals.
            if(hwnd&&notice==previous)SetTimer(hwnd,NoticeTimer,16,nullptr);
            return;
        }
        Publish(pending,keep);
        if(notice){ArmNotice();return;}
        SyncNoticeLayer();
        Activity(LeaveDelay, false);
        if (hwnd && previous->transient && Paused() && visible && !suppressed &&
            !window_layer::Suppressed(hwnd)) {
            // A soft pause retains the submitted pixels. Once the notice is
            // gone, replace those pixels once, then leave the island parked.
            ParkRendering();
            const bool prior = std::exchange(userFrame, true);
            Settle();
            userFrame = prior;
            return;
        }
        Animate();
    }
    island_paint::Tabs Tabs() const {
        return {static_cast<unsigned>(page),tools->clipboardEnabled,tools->stashEnabled,
            static_cast<bool>(history),!reminders.empty()};
    }
    const IslandHistoryEntry* HistoryEntry(std::uint64_t id) const {
        if (!history || !id) return nullptr;
        const auto found = std::find_if(history->begin(), history->end(),
            [id](const auto& row) { return row.id == id; });
        return found == history->end() ? nullptr : &*found;
    }
#include "platform/windows/dynamic_island/notice_search.inl"
    void SetHistoryDetail(std::uint64_t id) {
        EndHistorySearch(true);
        inbox.ResetSelection();inbox.selected=id;
        pressed=hoverHit=-1;
    }
    void DrawHistoryIcon(const IslandHistoryEntry& entry, float x, float y, float alpha) {
        auto& c = *canvas;
        if (const auto iconBitmap = notificationIcons.Load(entry.icon);
            iconBitmap && c.ImageBitmap(iconBitmap, {x, y, 26, 26}, alpha)) return;

        const auto kind=island_window::lens_island_history_icon(island_window::Borrow(entry.icon),entry.update);
        notice_columns::lens_island_inbox_fallback(island_paint::Paint(c),x,y,alpha,kind);
    }
    void HistoryView(float w,float h,float alpha) {
        if(!history){inbox.actions.clear();return;}
        inbox.Draw(*canvas,*history,w,h,alpha,viewSlide,view.english,highlight,copiedHit,
                   static_cast<bool>(openHistoryEntry),static_cast<bool>(deleteHistoryEntry),
                   [this](const IslandHistoryEntry& entry,float x,float y,float size,float opacity){
            const auto art=notificationIcons.Load(entry.icon,entry.app);
            if(entry.icon=="ai"){island_paint::lens_island_agent(island_paint::Paint(*canvas),island_paint::Image(art),{x,y,size,size},opacity);return;}
            if(!art||!canvas->ImageBitmap(art,{x,y,size,size},opacity))
                DrawHistoryIcon(entry,x+(size-26)*.5f,y+(size-26)*.5f,opacity);
        });
    }
    // Reminders shown this session, with their live todo state: complete one
    // with its circle, open it in the calendar by clicking the row.
    void ReminderPage(float w,float,float alpha) {
        if(alpha<=.01f)return;
        reminderRows.clear();
        const auto paint=island_paint::Paint(*canvas);
        const auto rows=std::min<std::size_t>(reminders.size(),3);
        island_paint::lens_island_reminders(paint,w,alpha,highlight(540),reminders.size()-rows);
        for(std::size_t i=0;i<rows;++i) {
            const auto& entry=reminders[i];
            const auto live=todos.find?todos.find(entry.id):std::optional<IslandTodo>{};
            const auto hot=std::max(highlight(520+static_cast<int>(i)),highlight(500+static_cast<int>(i)));
            const island_paint::Reminder row{
                island_paint::View(live?live->title:entry.title),
                island_paint::View(live&&!live->time.empty()?live->time:entry.time),
                live?island_paint::View(live->notes):island_paint::Text{},
                live?live->color:0u,hot,live.has_value(),live&&live->completed
            };
            reminderRows.push_back(island_paint::lens_island_reminder(paint,w,alpha,i,&row));
        }
    }
    void SetPage(IslandPage next, int direction = 0) {
        if((next==IslandPage::Clipboard&&!tools->clipboardEnabled)||(next==IslandPage::Files&&!tools->stashEnabled))next=IslandPage::Music;
        if (next == page) return;
        musicFocused=false;
        CancelToolDrag();
        copiedHit=-1;
        homeSelectedExplicitly=next==IslandPage::Music;
        if(!direction)direction=island_paint::lens_island_direction(Tabs(),static_cast<unsigned>(next));
        navigationFrom=navigationX;
        pageDirection = direction;
        page = next;
        SyncNoticeLayer();
        hoverHit = -1;
        SetHistoryDetail(0);
        if (next == IslandPage::History) inbox.listScroll = 0;
        SyncPerformance();
        pageFade.Snap(0);
        pageFade.target = 1;
        Animate();
    }
    void Wheel(int delta,bool horizontal=false,LPARAM position=0) {
        using island_input::Scroll;
        POINT local{GET_X_LPARAM(position),GET_Y_LPARAM(position)};
        ScreenToClient(hwnd,&local);
        const float scale=96.f/static_cast<float>(CanvasDpi()),x=local.x*scale,y=local.y*scale;
        const bool files=page==IslandPage::Files;
        const auto size=files?tools->files.size():tools->history.size();
        const auto shown=files?FileColumns(width.target):5;
        const auto limit=size>shown?size-shown:0;
        const bool overTodos=island_paint::lens_island_over_todos(&workspaceMap,x,y);
        island_input::Wheel wheel{Tabs(),x,y,width.x,height.x,hoverHit,delta,linkSheet.Active(),horizontal,
            expanded,notificationDetail,notice&&notice->transient,notice&&notice->activate,MessagePopup(),
            toolPointer.has_value(),Workspace(),overTodos,limit!=0};
        auto route=island_input::lens_island_wheel(&wheel);
        if(route.action==Scroll::Todos){
            EnsureTodoRows();
            if(todoRows.size()<=4){
                wheel.todos=false;
                route=island_input::lens_island_wheel(&wheel);
            }
        }
        switch(route.action){
        case Scroll::Ignore:return;
        case Scroll::Detail:
            notificationScroll=island_paint::lens_island_scroll_detail(notificationScroll,notificationContentHeight,delta);
            break;
        case Scroll::OpenDetail:OpenNotificationDetail();return;
        case Scroll::History:
            inbox.Scroll(x-viewSlide,-static_cast<float>(delta)*notice_columns::RowStep/WHEEL_DELTA);
            hoverHit=pressed=-1;
            break;
        case Scroll::Tools:{
            auto& offset=files?fileOffset:clipboardOffset;
            if(route.step>0)offset=std::min(limit,offset+1);
            else if(offset)--offset;
            hoverHit=-1;
            if(!toolPointer.has_value())lens_island_tray_reset(tray.get());
            PreviewToolDrag();
            break;
        }
        case Scroll::Todos:{
            const auto next=island_paint::lens_island_todo_scroll(todoRows.size(),todoScroll,delta);
            if(next==todoScroll)return;
            todoScroll=next;hoverHit=pressed=-1;
            break;
        }
        case Scroll::Calendar:CalendarAction(hoverHit,delta);return;
        case Scroll::Expand:page=IslandPage::Music;Expand(true);return;
        case Scroll::Page:SetPage(static_cast<IslandPage>(route.page),route.step);return;
        }
        if(!clock.Running())Place();
    }
    bool Draw(const POINT* screenOrigin=nullptr) {
        hoverPaintPending=false;
        const auto frame=MeasureFrame(true);
        const float w=drawnWidth=frame.width,h=drawnHeight=frame.height;
        surfaceSize=frame.surface;
        if(!canvas->Begin(surfaceSize.width,surfaceSize.height,CanvasDpi()))return false;
        closingLyricRow=frame.closing;
        const int hoveredControl=hoverHit>0&&hoverHit!=299?hoverHit:-1;
        if(highlight.current!=hoveredControl){
            highlight.Move(hoveredControl);
            hoverAt=StartFeedback(HoverSeconds);
        }
        highlight.progress=Feedback(hoverAt,HoverSeconds);
        resumeHit={};
        if (view.media.artwork != coverKey && (expanded||view.media.playing||MediaMix()<=0||!cover)) {
            coverKey = view.media.artwork;
            cover = DecodeMediaArtwork(coverKey);
            accent = AlbumAccent(cover);
        }
        const float e=frame.expansion;
        const auto foreground=island_paint::Paint(*canvas);
        const float paneRadius=island_paint::lens_island_surface(foreground,w,h,Radius(),shape.x>0,Glass()||Acrylic());
        if(Acrylic()&&hwnd&&screenOrigin)
            PaintAcrylic(*canvas,hwnd,glass_scope::DynamicIsland,{0,0,w,h},paneRadius,screenOrigin,0,CanvasDpi());
        using island_runtime::Layer;
        const island_runtime::Scene scene{this,[](void* context,Layer layer,float liveW,float liveH,float ink,float slide) noexcept {
            auto& ui=*static_cast<Impl*>(context);
            switch(layer){
            case Layer::Destinations:ui.linkSheet.Draw(*ui.canvas,liveW,liveH,ink,ui.view.english,ui.highlight,
                ui.pressed,ui.Glass()||ui.Acrylic());return;
            case Layer::Notice:ui.PaintNotice(liveW,liveH);return;
            case Layer::Compact:ui.Compact(liveW,liveH,ink);return;
            case Layer::Navigation:ui.Navigation(liveW,ink);return;
            default:break;
            }
            ui.viewSlide=slide;
            switch(layer){
            case Layer::Workspace:ui.WorkspaceView(liveW,liveH,ink);return;
            case Layer::Music:ui.DrawMusicPage(liveW,ink);return;
            case Layer::Reminder:ui.ReminderPage(liveW,liveH,ink);return;
            case Layer::History:ui.HistoryView(liveW,liveH,ink);return;
            case Layer::Radar:radar::Draw(*ui.canvas,liveW,ink,ui.highlight,ui.view.english,ui.previousInterval,ui.Feedback(ui.intervalAt));return;
            case Layer::Tools:ui.ToolsView(liveW,liveH,ink);return;
            default:return;
            }
        },Tabs(),w,h,e,tuck.x,pageFade.x,pageDirection,workspaceReveal,Feedback(copyAt),Feedback(historyAt),
            linkSheet.Active(),copyFeedback,static_cast<bool>(notice),notificationDetail,expanded,Workspace(),view.english};
        workspaceReveal=island_runtime::lens_island_scene(foreground,&scene);
        if(!canvas->Finish(bitmap))return false;
        return frame.maskMix<=0||shapeMask.Apply(bitmap,frame.maskWidth,frame.maskHeight,
            frame.maskRadius,frame.maskMix,frame.scale);
    }

    // --- Fullscreen and games ------------------------------------------------

    // Returns true when an exclusive fullscreen game, a presentation, or a
    // window covering this monitor is in front. QUNS_BUSY alone is not used: it
    // also reports fullscreen windows on other monitors.
    bool FullscreenInFront() const {
        RECT area{}; MONITORINFO monitorInfo{sizeof(monitorInfo)};
        if(hwnd)GetWindowRect(hwnd,&area);
        if(IsRectEmpty(&area)&&ReadMonitor(monitorInfo))area=monitorInfo.rcMonitor;
        const bool hide=HideInFullscreen();
        return (window_layer::balancedIdle&&hide) || window_layer::Suppressed(hwnd) ||
            window_layer::Protected(area,window_layer::ReadContext(),hide);
    }
    void CheckForeground() {
        const bool hasNotifications=popup.transient!=0;
        if (hasNotifications && !NotificationsAllowed()) ClearNotifications();
        const bool next = FullscreenInFront();
        const bool wasParked=renderParked;
        if(Paused()){
            ParkRendering();
            suppressed=next;
            return;
        }
        if (next == suppressed && !wasParked) return;
        renderParked=false;
        suppressed = next;
        if(suppressed)ResetLink();
        if (suppressed) { EndHistorySearch(true);copyFeedback=false;copiedHit=-1;PresentNotice(false); expanded = hoverExpanded = notificationDetail = false; Publish({},0); SyncNoticeLayer(); WatchOutside(false); SyncPerformance(); Settle(); }  // Leave at once, no animation over a game.
        else {
            if(wasParked){
                compactData.Refresh();compactData.files=static_cast<unsigned>(tools->files.size());
                if(expanded)WatchOutside(true);
                SyncIdleTimer();
            }
            SyncPerformance();
            if(wasParked)Settle();else Animate();
        }
        Pulse();
    }
    // --- Lifecycle -----------------------------------------------------------

    bool Start(const widget::Preferences& next, const IslandDisplay& options) {
        if (stopping) return false;
        prefs = next;
        if (hwnd && display.topmost!=options.topmost) Stop();
        if(display.compactTimeEnabled!=options.compactTimeEnabled){
            clockFrom=ClockMix();
            clockAt=StartFeedback(.2);
        }
        if(display.face!=options.face||display.timeFont!=options.timeFont||
           display.leftWidget!=options.leftWidget||display.rightWidget!=options.rightWidget)
            styleAt=StartFeedback();
        const bool popupChanged = display.autoPopupEnabled != options.autoPopupEnabled;
        display = options;
        todoCacheValid = false;
        calendarInfo.clear();
        if (hwnd) {
            if (popupChanged) ReconcileAutoPopup();
            SyncNoticeLayer(true);
            SyncFileIcons();
            SyncPerformance();
            CheckForeground();Animate();return true;
        }
        expanded = hoverExpanded = hovered = visible = false;
        clock.InvalidateDisplayTiming();
        MONITORINFO target{sizeof(target)};
        ReadMonitor(target);
        hwnd=lens_island_host_create(instance,this,Procedure,target.rcWork,display.topmost);
        if (!hwnd) return false;
        if(!window_layer::Register(hwnd,window_layer::Kind::Island,nullptr,display.topmost,display.hideFullscreen)){Stop();return false;}
        lastClipboardSequence=GetClipboardSequenceNumber();
        fileIconTarget=hwnd;
        playerIcon.Select(hwnd,PlayerIconMessage,view.media.available?view.media.app:std::string{});
        compactData.Refresh();compactData.files=static_cast<unsigned>(tools->files.size());
        dpi = GetDpiForWindow(hwnd);
        if (!dpi) dpi = 96;
        SyncFileIcons();
        canvas = std::make_unique<WidgetCanvas>();
        RefreshTools(false);
        faceMotion=Animations();
        if (!lens_island_host_online(hwnd,this)) { Stop(); return false; }
        if(CaptionSurface())SyncNoticeLayer(true);
        suppressed = FullscreenInFront();
        SyncPerformance();
        Targets();
        width.Snap(width.target);
        height.Snap(height.target);
        shape.Snap(shape.target);
        presence.Snap(0);
        tuck.Snap(0);
        Activity();
        Animate();
        return true;
    }
    bool CompactPerformance() const {
        using W=dynamic_island::CompactWidget;
        const auto needsSample=[](W value){return value==W::Network||value==W::Cpu||value==W::Memory||value==W::CpuMemory;};
        return needsSample(display.leftWidget)||needsSample(display.rightWidget);
    }
    bool ExpandedPerformance() const {
        return dynamic_island::HasExpandedWidget(display.expandedWidgets,dynamic_island::ExpandedWidget::System);
    }
    island_runtime::Sampling MeterState() const {
        // Match the actual layout. A focused music card hides its siblings.
        const island_runtime::MeterView state{
            preview!=nullptr,hwnd!=nullptr,hwnd&&!suppressed&&window_layer::ContentVisible(hwnd),
            CompactPerformance(),ExpandedPerformance(),expanded,page==IslandPage::Music&&Workspace(),
            notificationDetail||linkSheet.Active()||copyFeedback||bool(notice)};
        return island_runtime::lens_island_sampling(&state);
    }
    void SyncPerformance() {
        using island_runtime::Sampling;
        const auto state=MeterState();
        if(state!=Sampling::Sample){
            performanceTarget=nullptr;
            if(state==Sampling::Sleep){
                if(performance.Running())performance.SetActive(false);
            }else{
                if(performance.Running())performance.Stop();
                performanceSample.reset();
            }
            return;
        }
        performanceTarget=hwnd;
        performance.SetActive(true);
        if(!performance.Running()){
            performanceSample.reset();
            performance.Start();
        }else performanceSample=performance.Latest();
    }
    void Stop() {
        if(stopping)return;
        stopping=true;
        ResetLink();
        CancelToolDrag();lens_island_tray_reset(tray.get());
        if(hwnd)RemovePropW(hwnd,lume::window_ids::FileDropProp);
        fileDrop.Detach();
        fileDropAttached=false;
        draggingFile=false;
        fileDragOver=false;fileArrivalAt=-1;arrivingFiles.clear();stagedCount=0;clipboardRetries=0;
        copyFeedback=false;copiedHit=-1;
        activity.automatic=0;quietClipboardSequence=0;
        fileIconTarget=nullptr;fileIcons.Stop();
        playerIcon.Clear();
        ClearNotifications();
        notificationDetail = false;
        notificationScroll = notificationContentHeight = 0;
        SetHistoryDetail(0);
        expanded = false;
        // Join before destroying the HWND; late posted messages are ignored.
        performanceTarget = nullptr;
        performance.Stop();
        performanceSample.reset();
        StopClock();
        clock.InvalidateDisplayTiming();
        WatchOutside(false);
        DetachGlass();
        clipboardListening=false;
        if (const auto old=std::exchange(hwnd,nullptr)) lens_island_host_destroy(old,this);
        surface.Release();
        shapeMask.Reset();
        canvas.reset();
        preview.reset();
        notificationIcons.Clear();
        notificationDisplayStatus.clear();
        bitmap = {};
        surfaceSize={480,260};
        captionLayer=captionFullscreen=transientLayer=false;
        blink.start=0;pulseInterval=0;ClearLyric();
        pauseUntil=resumeAfter=0;resumeHit={};
        expanded = hoverExpanded = hovered = visible = renderParked = false;
        trackingLeave=hoverPaintPending=false;
        pressed = hoverHit = -1;
        SettleFeedback();
        stopping=false;
    }
    void WatchOutside(bool watch) { lens_island_host_watch(hwnd,this,watch); }
    void SetMenuOpen(bool open) {
        menuOpen=open;
        lens_island_host_menu(hwnd,this,open);
    }
    void Expand(bool next, bool byHover = false) {
        if(!next)ResetLink();
        if(!next)CancelToolDrag();
        const auto change=island_input::lens_island_change({
            Tabs(),hwnd!=nullptr,expanded,next,byHover,notificationDetail,notice&&notice->transient,
            notice&&notice->activate,MessagePopup(),copyFeedback,homeSelectedExplicitly});
        switch(change.action){
        case island_input::Action::Ignore:return;
        case island_input::Action::Dismiss:DismissNotice();return;
        case island_input::Action::Detail:OpenNotificationDetail();return;
        case island_input::Action::Apply:break;
        }
        musicFocused=false;
        if(change.clipboard){page=IslandPage::Clipboard;homeSelectedExplicitly=false;}
        copyFeedback=false;copiedHit=-1;KillTimer(hwnd,CopyFeedbackTimer);SyncNoticeLayer();
        if(!next)SetHistoryDetail(0);
        StopClockFlip();GetLocalTime(&compactData.time);clockFlip.Observe(compactData.time,GetTickCount64(),false);
        if(change.clear)ClearNotifications();
        expanded=next;
        page=static_cast<IslandPage>(change.page);
        homeSelectedExplicitly=change.home;
        if(next){ResetCalendar();pageFade.Snap(1);}
        SyncNoticeLayer();
        hoverExpanded=change.hovered;
        SyncPerformance();
        WatchOutside(next);
        if (!next) Activity(LeaveDelay, false);
        KillTimer(hwnd, CollapseTimer);
        Animate();
        if (act) act(dynamic_island::Action::ExpansionChanged);
    }

    // --- Input -----------------------------------------------------------------

    island_dispatch::Gesture PointerMove(LPARAM l,bool down)const{
        const bool captured=GetCapture()==hwnd;
        const bool files=page==IslandPage::Files;
        POINT point{GET_X_LPARAM(l),GET_Y_LPARAM(l)};
        RECT client{};
        const bool outside=files&&captured&&GetClientRect(hwnd,&client)&&!PtInRect(&client,point);
        // Hover changes the HWND bounds under a stationary pointer.
        if(pressed==island_input::Resume)ClientToScreen(hwnd,&point);
        return island_dispatch::lens_island_move({pressed,
            static_cast<int>(point.x-pressPoint.x),static_cast<int>(point.y-pressPoint.y),
            captured?GetSystemMetrics(SM_CXDRAG):0,captured?GetSystemMetrics(SM_CYDRAG):0,
            captured,down,sizingColumns,toolPointer.has_value(),files,outside});
    }
    int Hit(LPARAM l) const {
        const float scale = 96.f / static_cast<float>(CanvasDpi());
        const float x = static_cast<float>(GET_X_LPARAM(l)) * scale, y = static_cast<float>(GET_Y_LPARAM(l)) * scale;
        using W=dynamic_island::CompactWidget;
        const island_input::Pointer pointer{Tabs(),width.x,height.x,shape.x,
            expanded||notificationDetail||linkSheet.Active()?Expansion():0.f,pageFade.x,WidgetReserve(),
            linkSheet.Active(),copyFeedback,static_cast<bool>(notice),expanded,MessagePopup(),
            notice&&notice->activate,MediaLane(),display.leftWidget!=W::None,display.rightWidget!=W::None,notificationDetail,
            pauseUntil?resumeHit:WidgetRect{}};
        const auto target=island_input::lens_island_pointer(&pointer,x,y);
        if(target==island_input::Link)return linkSheet.Hit(x,y,width.x,height.x);
        if(target!=island_input::Page)return target;
        if(page==IslandPage::Radar)return radar::Hit(x-viewSlide,y,width.x);
        if(page==IslandPage::History)
            return notice_columns::lens_island_history_hit(inbox.actions.data(),inbox.actions.size(),x,y);
        if(page==IslandPage::Reminder)
            return island_paint::lens_island_reminder_hit(reminderRows.data(),reminderRows.size(),x,y);
        if(ToolPage())return lens_island_tray_hit(tray.get(),x,y);
        if(Workspace())return island_paint::lens_island_card_hit(&workspaceMap,workspaceHits.data(),workspaceHits.size(),
            x,y,static_cast<bool>(editWidget),calendarState.selected!=today);
        return MusicHit(x-viewSlide,y,width.x);
    }
    void RefreshTools(bool repaint=true) {
        CancelToolDrag();lens_island_tray_reset(tray.get());pressed=hoverHit=-1;
        compactData.files=tools->stashEnabled?static_cast<unsigned>(tools->files.size()):0;
        clipboardOffset=std::min(clipboardOffset,tools->history.size()>5?tools->history.size()-5:0);
        if((page==IslandPage::Clipboard&&!tools->clipboardEnabled)||(page==IslandPage::Files&&!tools->stashEnabled)){
            page=IslandPage::Music;homeSelectedExplicitly=false;pageFade.Snap(1);SyncPerformance();
        }
        if(!hwnd)return;
        if(clipboardListening!=tools->clipboardEnabled){
            clipboardListening=lens_island_host_clipboard(hwnd,this,tools->clipboardEnabled);
            // Re-enabling starts with future copies, preserving the stored list.
            lastClipboardSequence=GetClipboardSequenceNumber();
        }
        if(!tools->clipboardEnabled){
            KillTimer(hwnd,ClipboardRetryTimer);clipboardRetries=0;
            copyFeedback=false;copiedHit=-1;KillTimer(hwnd,CopyFeedbackTimer);SyncNoticeLayer();
        }
        linkEnabled=IslandLinkAvailable();
        if(linkSheet.Active())linkSheet.stash=tools->stashEnabled;
        const bool acceptFiles=tools->stashEnabled||linkEnabled;
        DragAcceptFiles(hwnd,acceptFiles?TRUE:FALSE);
        // While the tray is on, icons dragged out of the organizer are taken too.
        if(acceptFiles)SetPropW(hwnd,lume::window_ids::FileDropProp,reinterpret_cast<HANDLE>(1));
        else RemovePropW(hwnd,lume::window_ids::FileDropProp);
        if(!acceptFiles){
            fileDrop.Detach();fileDropAttached=false;fileDragOver=false;fileDragCount=0;
        }else if(!fileDropAttached){
            fileDropAttached=fileDrop.Attach(hwnd,[this](const OrganizerDropFeedback& feedback){
                if(feedback.phase==OrganizerDropFeedback::Phase::Leave){
                    // OLE also delivers Leave immediately after an accepted
                    // Drop. Keep that user's device picker available.
                    if(linkSheet.mode==island_link::Sheet::Mode::Drag)CloseLink(linkWasExpanded);
                    if(linkSheet.Active()){fileDragOver=false;fileDragCount=0;return;}
                    fileDragOver=false;fileDragCount=0;Hover(false);if(hwnd&&!clock.Running())Place();return;
                }
                if(!feedback.supported||draggingFile||suppressed||window_layer::Suppressed(hwnd)){
                    if(linkSheet.mode==island_link::Sheet::Mode::Drag)CloseLink(linkWasExpanded);
                    return;
                }
                if(linkEnabled){
                    if(!linkSheet.Active()){
                        linkWasExpanded=expanded;
                        linkSheet.Drag(static_cast<unsigned>(feedback.count),tools->stashEnabled);
                        OpenLink();
                    }
                    if(linkSheet.Aim(LinkZone(feedback.point),GetTickCount64()))Animate();
                    return;
                }
                if(!tools->stashEnabled)return;
                Hover(true);const bool changed=!fileDragOver;
                fileDragOver=true;fileDragCount=static_cast<unsigned>(feedback.count);OpenFileTray();
                if(changed)Animate();
            },[this](const std::vector<std::string>& paths,POINT point){
                std::vector<std::wstring> wide;wide.reserve(std::min<std::size_t>(paths.size(),64));
                for(std::size_t i=0;i<paths.size()&&i<64;++i)wide.push_back(text::Wide(paths[i]));
                return DropFiles(wide,LinkZone(point));
            });
        }
        SyncFileIcons();
        if(repaint){Activity();Animate();}
    }
    void ResetLink(){
        if(!linkSheet.Active())return;
        linkSheet.Clear();pressedPhone.clear();pressed=hoverHit=-1;
        if(hwnd)KillTimer(hwnd,LinkExpiryTimer);
        SyncNoticeLayer();
    }
    void CloseLink(bool keepExpanded=false){
        ResetLink();
        if(!hwnd)return;
        if(!keepExpanded&&expanded)Expand(false);
        else {pageFade.Snap(0);pageFade.target=1;Animate();}
    }
    void UpdateLinkTargets(){
        const bool enabled=IslandLinkAvailable();
        if(!enabled&&linkSheet.Active())CloseLink();
        if(enabled!=linkEnabled)RefreshTools(false);
        if(linkSheet.Refresh()){
            // Never send to a replacement device which appeared under a held pointer.
            pressed=hoverHit=-1;pressedPhone.clear();Animate();
        }
    }
    void OpenLink(bool fromDrag=false){
        CancelToolDrag();StopClockFlip();fileDragOver=false;fileDragCount=0;
        if(copyFeedback){copyFeedback=false;KillTimer(hwnd,CopyFeedbackTimer);}
        if(notice&&notice->transient)ClearNotifications();
        if(!expanded)Expand(true);
        if(!hwnd||!linkSheet.Active())return;
        KillTimer(hwnd,CollapseTimer);KillTimer(hwnd,HoverTimer);
        KillTimer(hwnd,ToolReorderTimer);KillTimer(hwnd,LinkExpiryTimer);
        if(linkSheet.mode==island_link::Sheet::Mode::Pick)SetTimer(hwnd,LinkExpiryTimer,45000,nullptr);
        pressed=hoverHit=-1;pressedPhone.clear();hoverExpanded=false;
        pageFade.Snap(fromDrag?.8f:0.f);pageFade.target=1;SyncNoticeLayer();Activity(IdleDelay,false);Animate();
    }
    island_link::Sheet::Zone LinkZone(POINT point)const{
        using Sheet=island_link::Sheet;
        if(linkSheet.mode!=Sheet::Mode::Drag||Expansion()<.94f||pageFade.x<.92f)return Sheet::Zone::None;
        // OLE provides client pixels, while sheet geometry includes the
        // current island size preference and monitor DPI in CanvasDpi().
        const float scale=96.f/static_cast<float>(CanvasDpi());
        return linkSheet.ZoneAt(point.x*scale,point.y*scale,width.x,height.x);
    }
    bool DropFiles(const std::vector<std::wstring>& paths,
                   island_link::Sheet::Zone release=island_link::Sheet::Zone::None){
        if(!hwnd||suppressed||draggingFile||window_layer::Suppressed(hwnd)||paths.empty())return false;
        using Sheet=island_link::Sheet;
        // Only a single pending choice is allowed. A second drag cannot
        // replace a selection on its way to a device.
        if(linkSheet.mode==Sheet::Mode::Pick||linkSheet.mode==Sheet::Mode::Queued)return false;
        const bool inDrag=linkSheet.mode==Sheet::Mode::Drag;
        const bool directStage=inDrag&&tools->stashEnabled&&linkSheet.stash&&
            release==Sheet::Zone::Tray&&linkSheet.zone==release&&linkSheet.count==paths.size();
        if(!IslandLinkAvailable()){
            // Do not silently change a right-side drop into a tray action
            // if the connection was disabled between DragOver and Drop.
            if(inDrag||linkEnabled)return false;
            return StageFiles(paths);
        }
        auto problem=paths.size()>32?Sheet::Problem::Count:Sheet::Problem::None;
        if(problem==Sheet::Problem::None)for(const auto& path:paths){
            // Do not walk directories or start shell handlers for .apk/.exe.
            if(path.size()<4||path.size()>32760||path[1]!=L':'||(path[2]!=L'\\'&&path[2]!=L'/')||
               path.find(L'\0')!=std::wstring::npos||path.find(L':',2)!=std::wstring::npos){
                problem=Sheet::Problem::File;break;
            }
            const auto attrs=GetFileAttributesW(path.c_str());
            if(attrs==INVALID_FILE_ATTRIBUTES||(attrs&(FILE_ATTRIBUTE_DIRECTORY|FILE_ATTRIBUTE_REPARSE_POINT))){
                problem=Sheet::Problem::File;break;
            }
        }
        if(directStage&&paths.size()<=32){
            if(TrayFits(paths)){
                ResetLink();
                const bool accepted=StageFiles(paths);
                if(!accepted)Expand(false);
                return accepted;
            }
            if(problem==Sheet::Problem::None)problem=Sheet::Problem::Stash;
        }
        linkSheet.Pick(paths,tools->stashEnabled,problem);
        OpenLink(inDrag);
        return linkSheet.Active();
    }
    bool TrayFits(const std::vector<std::wstring>& paths)const{
        auto room=tools->files;
        for(const auto& path:paths)if(std::none_of(room.begin(),room.end(),[&](const auto& file){
            return CompareStringOrdinal(file.c_str(),-1,path.c_str(),-1,TRUE)==CSTR_EQUAL;
        }))room.push_back(path);
        return room.size()<=32;
    }
    void ClickLink(int hit){
        using Sheet=island_link::Sheet;
        if(hit==Sheet::Cancel){CloseLink();return;}
        if(hit==Sheet::Local&&linkSheet.CanStage()&&tools->stashEnabled){
            if(!TrayFits(linkSheet.paths)){
                if(linkSheet.problem!=Sheet::Problem::File)linkSheet.problem=Sheet::Problem::Stash;
                Place();return;
            }
            auto files=std::move(linkSheet.paths);
            ResetLink();
            if(!StageFiles(files))Expand(false);
            return;
        }
        const auto id=linkSheet.DeviceAt(hit);
        if(id.empty())return;
        const auto index=static_cast<std::size_t>(hit-Sheet::FirstPhone);
        const auto name=linkSheet.devices[index].name;
        const auto owner=hwnd;
        const auto files=linkSheet.paths;
        const bool accepted=LinkSend(id,files);
        if(!IsWindow(owner)||reinterpret_cast<Impl*>(GetWindowLongPtrW(owner,GWLP_USERDATA))!=this||
           linkSheet.mode!=Sheet::Mode::Pick)return;
        if(!accepted){
            linkSheet.problem=Sheet::Problem::Send;linkSheet.Refresh();
            SetTimer(hwnd,LinkExpiryTimer,45000,nullptr);Animate();return;
        }
        linkSheet.Queued(name.empty()?(view.english?L"Android phone":L"安卓手机"):name);
        pressed=hoverHit=-1;pressedPhone.clear();pageFade.Snap(0);pageFade.target=1;
        SetTimer(hwnd,LinkExpiryTimer,1500,nullptr);Animate();
    }
    void SyncFileIcons() {
        if(!fileIconTarget.load())return;
        fileIcons.SetPaths(tools->files,[this]{
            if(const auto target=fileIconTarget.load())PostMessageW(target,FileIconMessage,0,0);
        },OrganizerIconPixelsForDpi(CanvasDpi()));
    }
    void OpenFileTray() {
        if(!tools->stashEnabled)return;
        if(copyFeedback){copyFeedback=false;KillTimer(hwnd,CopyFeedbackTimer);SyncNoticeLayer();}
        if(notice&&notice->transient)ClearNotifications();
        if(!expanded)Expand(true);
        SetPage(IslandPage::Files);
    }
    bool StageFiles(const std::vector<std::wstring>& paths) {
        if(!tools->stashEnabled||!hwnd||suppressed||window_layer::Suppressed(hwnd))return false;
        bool accepted=false;
        arrivingFiles.clear();
        for(const auto& path:paths){
            if(!island_window::lens_island_file_allowed(path.size())||GetFileAttributesW(path.c_str())==INVALID_FILE_ATTRIBUTES)continue;
            const auto found=std::find_if(tools->files.begin(),tools->files.end(),[&](const auto& held){
                return CompareStringOrdinal(held.c_str(),-1,path.c_str(),-1,TRUE)==CSTR_EQUAL;
            });
            const auto stage=island_window::lens_island_stage(tools->files.size(),found!=tools->files.end());
            if(stage==island_window::Stage::Skip)continue;
            if(stage==island_window::Stage::Add){
                tools->files.push_back(path);
                arrivingFiles.push_back(path);
            }
            accepted=true;
        }
        if(!accepted)return false;
        const auto columns=arrivingFiles.empty()?0:FileColumns(ToolPanelWidth());
        const auto plan=island_window::lens_island_arrival(tools->files.size(),columns,!arrivingFiles.empty(),paths.size());
        compactData.files=static_cast<unsigned>(tools->files.size());fileOffset=plan.offset;
        fileDragOver=false;fileDragCount=0;stagedCount=plan.feedback;
        fileArrivalAt=Animations()?Seconds():-1;
        if(fileArrivalAt>=0)SetTimer(hwnd,ToolMotionTimer,16,nullptr);
        SetTimer(hwnd,StageFeedbackTimer,plan.timer,nullptr);
        copiedHit=-1;SyncFileIcons();NotifyTools();OpenFileTray();Activity();Animate();return true;
    }
    void ShowCopyFeedback(int hit=-1) {
        if(linkSheet.Active())return;
        if(!hwnd||suppressed||window_layer::Suppressed(hwnd))return;
        const auto plan=island_window::lens_island_copy_feedback(expanded,display.autoPopupEnabled,static_cast<bool>(notice));
        if(plan.expanded)copiedHit=hit;
        else {
            if(!plan.popup)return;
            copyAt=StartFeedback();copyFeedback=true;SyncNoticeLayer();
        }
        if(!SetTimer(hwnd,CopyFeedbackTimer,CopyFeedbackDurationMs,nullptr)){
            copyFeedback=false;copiedHit=-1;SyncNoticeLayer();return;
        }
        if(expanded)Activity(CopyFeedbackDurationMs,false);
        else AutomaticActivity(CopyFeedbackDurationMs,false);
        Animate();
    }
    void NotifyTools(bool save=true,DWORD clipboardSequence=0){
        CancelToolDrag();pressed=-1;
        if(save)tools->Changed();
        EachWindow([&](Impl* other){
            if(other!=this&&other->tools==tools&&other->hwnd)
                PostMessageW(other->hwnd,ToolsChangedMessage,!save,static_cast<LPARAM>(clipboardSequence));
        });
    }
    void RemoveStaged(std::size_t index){
        if(island_window::lens_island_file_action(index,tools->files.size(),true,false)!=island_window::File::Remove)return;
        tools->files.erase(tools->files.begin()+static_cast<std::ptrdiff_t>(index));
        compactData.files=static_cast<unsigned>(tools->files.size());copiedHit=-1;stagedCount=0;
        SyncFileIcons();NotifyTools();Activity();Animate();
    }
    void OpenStaged(std::size_t index){
        if(index>=tools->files.size())return;
        const auto path=tools->files[index];
        const auto action=island_window::lens_island_file_action(index,tools->files.size(),false,
            GetFileAttributesW(path.c_str())!=INVALID_FILE_ATTRIBUTES);
        if(action==island_window::File::Remove){RemoveStaged(index);return;}
        if(action!=island_window::File::Open)return;
        if(tools->openFile)tools->openFile(path);else OpenOrganizerTarget(path);
    }
    void CaptureClipboardText() {
        if(!tools->clipboardEnabled||!clipboardListening||!hwnd)return;
        using island_runtime::Read;
        static_assert(static_cast<unsigned>(IslandClipboardRead::Ready)==0&&static_cast<unsigned>(IslandClipboardRead::Busy)==1&&
            static_cast<unsigned>(IslandClipboardRead::Excluded)==2&&static_cast<unsigned>(IslandClipboardRead::Unsupported)==3);
        const auto sequence=GetClipboardSequenceNumber();
        const island_runtime::Capture capture{sequence,lastClipboardSequence,selfCopySequence,tools->selfCopySequence,
            quietClipboardSequence,clipboardRetries,display.autoPopupEnabled,expanded,static_cast<bool>(notice)};
        const auto query=lens_island_clipboard(&capture,4);
        if(query.op==Read::Own)lastClipboardSequence=sequence;
        if(query.op!=Read::Request)return;
        IslandClip clip;
        const auto result=lens_island_clipboard(&capture,static_cast<unsigned>(ReadIslandClipboard(hwnd,clip)));
        clipboardRetries=result.retries;
        if(result.op==Read::Wait){
            if(result.retryMs)SetTimer(hwnd,ClipboardRetryTimer,result.retryMs,nullptr);
            return;
        }
        KillTimer(hwnd,ClipboardRetryTimer);lastClipboardSequence=sequence;
        if(result.op==Read::Excluded)return;
        if(result.op==Read::Ready&&tools->Remember(std::move(clip))){
            clipboardOffset=0;NotifyTools(false,sequence);
            // A fresh copy is immediately actionable at the first row. Keep
            // reorder animation for user drags, without overlapping new rows.
            if(page==IslandPage::Clipboard)lens_island_tray_reset(tray.get());
        }
        copiedHit=-1;
        if(result.notify&&NotificationsAllowed())ShowCopyFeedback();
        if(visible&&expanded&&page==IslandPage::Clipboard&&!clock.Running())Place();
    }
    void CopyEntry(const IslandClip& clip,int hit=-1){
        if(!WriteIslandClipboard(hwnd,clip))return;
        selfCopySequence=tools->selfCopySequence=GetClipboardSequenceNumber();ShowCopyFeedback(hit);
    }
    void CopyFiles(const std::vector<std::wstring>& chosen,int hit=-1,DWORD effect=DROPEFFECT_COPY){
        IslandClip clip;clip.kind=IslandClip::Kind::Files;clip.files=chosen;clip.effect=effect;CopyEntry(clip,hit);
    }
    void StagedMenu(std::size_t index,POINT point){
        if(index>=tools->files.size())return;
        const auto original=tools->files[index];
        const std::vector<LumeWidgetMenu::Action> actions{
            {view.english?L"Open":L"打开",1,true},
            {view.english?L"Copy":L"复制",2,true},
            {view.english?L"Cut":L"剪切",3,true},
            {view.english?L"Remove from tray":L"移出暂存",4,true}};
        SetMenuOpen(true);KillTimer(hwnd,CollapseTimer);
        const auto chosen=LumeWidgetMenu::ShowItems(hwnd,point,actions,true);
        SetMenuOpen(false);
        using island_window::File;
        const auto plan=island_window::lens_island_file_menu(chosen,tools->stashEnabled,
            index<tools->files.size()&&tools->files[index]==original,false,tools->files.size());
        if(plan==File::Open)OpenStaged(index);
        else if(plan==File::Copy||plan==File::Cut)CopyFiles({tools->files[index]},3100+static_cast<int>(index),
            plan==File::Cut?DROPEFFECT_MOVE:DROPEFFECT_COPY);
        else if(plan==File::Remove)RemoveStaged(index);
    }
    void FileMenu() {
        if(!tools->stashEnabled)return;
        const auto original=tools->files;
        POINT at{};GetCursorPos(&at);
        std::vector<LumeWidgetMenu::Action> actions;
        actions.push_back({view.english?L"Copy all files":L"复制全部暂存文件",1,!tools->files.empty()});
        actions.push_back({view.english?L"Clear file tray":L"清空暂存（不删除文件）",2,!tools->files.empty()});
        for(std::size_t i=0;i<tools->files.size();++i)actions.push_back({std::filesystem::path(tools->files[i]).filename().wstring(),static_cast<UINT>(100+i),true});
        if(tools->files.empty())actions.push_back({view.english?L"Drop files onto the island":L"将文件拖到灵动岛即可暂存",0,false});
        SetMenuOpen(true);const auto command=LumeWidgetMenu::ShowItems(hwnd,at,actions);SetMenuOpen(false);
        using island_window::File;
        const auto plan=island_window::lens_island_file_menu(command,tools->stashEnabled,tools->files==original,true,tools->files.size());
        if(plan==File::Clear){tools->files.clear();compactData.files=0;stagedCount=0;SyncFileIcons();NotifyTools();Activity();if(page==IslandPage::Files)Place();else Animate();return;}
        if(plan==File::All)CopyFiles(tools->files);
        else if(plan==File::One)CopyFiles({tools->files[command-100]});
    }
    void SyncReadMarkers(){
        EachWindow([&](Impl* mirror){
            if(mirror!=this&&mirror->inbox.read==inbox.read&&mirror->hwnd&&
               mirror->visible&&mirror->expanded&&!mirror->clock.Running()){
                mirror->pressed=mirror->hoverHit=-1;mirror->Place();
            }
        });
    }
    island_dispatch::Click ClickState() const {
        using W=dynamic_island::CompactWidget;
        return {Tabs(),MusicControls(),static_cast<unsigned>(inbox.actions.size()),static_cast<unsigned>(tools->history.size()),
            static_cast<unsigned>(tools->files.size()),static_cast<unsigned>(reminders.size()),
            linkSheet.Active(),copyFeedback,musicFocused,display.leftWidget==W::Files,display.rightWidget==W::Files,
            MessagePopup(),notice&&notice->transient,notice&&notice->activate,notice&&notice->update,ResumeReady()};
    }
    void Click(int hit) {
        const auto state=ClickState();
        const auto command=island_dispatch::lens_island_click(&state,hit);
        // Act can synchronously publish the new state. Debounce before calling
        // it, but let a rejected command be retried within this same hold.
        if(hit==island_input::Resume&&command.op==island_dispatch::Op::Session)
            resumeAfter=GetTickCount64()+std::min(GetDoubleClickTime(),500u);
        ApplyClick(command,hit);
    }
    void ApplyClick(island_dispatch::Command command,int hit){
        using island_dispatch::Op;
        const auto index=command.index;
        switch(command.op){
        case Op::Ignore:return;
        case Op::Link:ClickLink(hit);return;
        case Op::ShowClipboard:page=IslandPage::Clipboard;homeSelectedExplicitly=false;pageFade.Snap(1);Expand(true);return;
        case Op::Page:SetPage(static_cast<IslandPage>(index));return;
        case Op::ResetHistory:SetHistoryDetail(0);inbox.listScroll=0;Place();return;
        case Op::Refresh:if(radar::Refresh()){Activity();Place();}return;
        case Op::Interval:
            previousInterval=radar::Read().interval;
            if(radar::ChangeInterval(radar::Intervals[index]))intervalAt=StartFeedback();
            Activity();Place();return;
        case Op::Source:{
            const auto target=index==0?L"https://aihot.news/codex-reset":L"https://aihot.news/antigravity-reset";
            ShellExecuteW(hwnd,L"open",target,nullptr,nullptr,SW_SHOWNORMAL);
            return;
        }
        case Op::Focus:
            musicFocused=index!=0;hoverHit=-1;pageFade.Snap(0);pageFade.target=1;
            SyncPerformance();Animate();return;
        case Op::History:{
            using Kind=notice_columns::Kind;
            const auto action=inbox.actions[index];
            copiedHit=hoverHit=pressed=-1;
            if(action.kind!=Kind::Copy&&action.kind!=Kind::Open)historyAt=StartFeedback();
            if(action.kind==Kind::Search){BeginHistorySearch();return;}
            if(action.kind==Kind::CloseSearch){EndHistorySearch(true);Place();return;}
            if(action.kind==Kind::Fold){inbox.folded=!inbox.folded;Place();return;}
            if(action.kind==Kind::More){HistoryMenu();return;}
            if(action.kind==Kind::Back){inbox.ResetSelection();Place();return;}
            if(action.kind==Kind::All||action.kind==Kind::WeChat||action.kind==Kind::QQ||action.kind==Kind::AI||
               action.kind==Kind::Unread||action.kind==Kind::ReadAll){
                inbox.Choose(action.kind,*history);if(action.kind==Kind::ReadAll)SyncReadMarkers();Place();return;
            }
            const auto* entry=HistoryEntry(action.id);
            if(!entry)return;
            if(action.kind==Kind::Remove){
                const auto remove=deleteHistoryEntry;
                if(remove)remove(action.id);
                return;
            }
            if(action.kind==Kind::Toggle){inbox.ToggleGroup(*history,*entry);SyncReadMarkers();Place();return;}
            if(action.kind==Kind::Copy){
                if(notice_columns::HasText(*entry)){
                    IslandClip clip;clip.text=entry->body;
                    CopyEntry(clip,hit);
                }
                return;
            }
            if(action.kind==Kind::Pick||
               (action.kind==Kind::Select&&notice_columns::Message(*entry))){
                inbox.Select(*history,*entry,action.kind==Kind::Select);SyncReadMarkers();
                Place();return;
            }
            // Calendar/tasks keep their direct action. Reading a conversation
            // never launches it: only the explicit Open app button does.
            const auto open=openHistoryEntry;
            const HWND owner=hwnd;
            if(notice_columns::Message(*entry)){inbox.Select(*history,*entry,false);SyncReadMarkers();}
            const bool navigated=open&&open(action.id);
            if(reinterpret_cast<Impl*>(GetWindowLongPtrW(owner,GWLP_USERDATA))!=this)return;
            if(navigated)Expand(false);
            else if(expanded&&page==IslandPage::History&&HistoryEntry(action.id)){
                SetHistoryDetail(action.id);Place();
            }
            return;
        }
        case Op::ClearClips:tools->history.clear();clipboardOffset=0;copiedHit=-1;NotifyTools();Place();return;
        case Op::ClearFiles:tools->files.clear();fileOffset=0;compactData.files=0;stagedCount=0;SyncFileIcons();NotifyTools();Place();return;
        case Op::CopyFiles:CopyFiles(tools->files,hit);return;
        case Op::RemoveFile:RemoveStaged(index);return;
        case Op::OpenFile:OpenStaged(index);return;
        case Op::RemoveClip:
            tools->history.erase(tools->history.begin()+index);copiedHit=-1;NotifyTools();Activity();Place();return;
        case Op::CopyClip:CopyEntry(*tools->history[index],hit);return;
        case Op::Widget:if(editWidget)editWidget(static_cast<dynamic_island::ExpandedWidget>(index),hwnd);return;
        case Op::Calendar:CalendarAction(hit);return;
        case Op::NewTodo:if(todos.edit&&(!todos.writable||todos.writable()))todos.edit({},today);return;
        case Op::EditTodo:case Op::ToggleTodo:{
            const auto slot=static_cast<std::size_t>(hit%10);
            if(slot>=todoHitIds.size()||todoHitIds[slot].empty())return;
            const auto id=todoHitIds[slot];
            if(todos.writable&&!todos.writable())return;
            if(command.op==Op::EditTodo){if(todos.edit)todos.edit(id,today);return;}
            if(!todos.toggle)return;
            const auto rows=todos.forDay?todos.forDay(today):std::vector<IslandTodo>{};
            const auto task=std::find_if(rows.begin(),rows.end(),[&](const auto& value){return value.id==id;});
            if(task!=rows.end()){const auto current=*task;todos.toggle(current);Place();}
            return;
        }
        case Op::FileMenu:FileMenu();return;
        case Op::Toggle:Expand(!expanded);return;
        case Op::Activate:{const auto activate=notice->activate;DismissNotice();activate();return;}
        case Op::Detail:OpenNotificationDetail();return;
        case Op::Reminders:
            DismissNotice(true);
            if(!reminders.empty()){page=IslandPage::Reminder;pageFade.Snap(1);Expand(true);}
            return;
        case Op::Exit:BeginMessageExit();return;
        case Op::ClearReminders:reminders.clear();Expand(false);Animate();return;
        case Op::OpenTask:case Op::ToggleTask:{
            const auto id=reminders[index].id;
            if(command.op==Op::OpenTask){if(todos.openTask)todos.openTask(id);return;}
            if(const auto live=todos.find?todos.find(id):std::optional<IslandTodo>{};live&&todos.toggle){
                todos.toggle(*live);Place();
            }
            return;
        }
        case Op::Session:if(act)act(static_cast<dynamic_island::Action>(index));return;
        case Op::Face:setCompactStyle(static_cast<IslandFace>(index),display.timeFont);return;
        case Op::Font:setCompactStyle(display.face,static_cast<IslandTimeFont>(index));return;
        case Op::CloseMenu:if(hwnd&&expanded&&!hovered)SetTimer(hwnd,CollapseTimer,3500,nullptr);return;
        }
    }
    void Menu(POINT at,bool editCountdown) {
        Gdiplus::GdiplusStartupInput input;
        ULONG_PTR token = 0;
        if (Gdiplus::GdiplusStartup(&token, &input, nullptr) != Gdiplus::Ok) return;
        SetMenuOpen(true);
        KillTimer(hwnd, CollapseTimer);
        const bool frosted = display.material == IslandMaterial::Frosted, none = display.material == IslandMaterial::None;
        constexpr UINT faceFirst=1540, fontFirst=1560;
        std::vector<LumeWidgetMenu::StyleChoices> styles;
        if(setCompactStyle){
            const auto hidden=view.english?L"None":L"无";
            styles.push_back({L"表情样式",faceFirst,static_cast<UINT>(display.face),
                              {L"微笑",L"眨眼",L"小猫",L"星星眼",L"爱心眼",L"困困脸",hidden}});
            styles.push_back({L"时间字体",fontFirst,static_cast<UINT>(display.timeFont),
                              {L"默认",L"等宽",L"圆体",L"经典衬线",L"电子钟",L"像素",hidden}});
        }
        const UINT command=LumeWidgetMenu::ShowIsland(hwnd,at,frosted,none,editCountdown,true,Acrylic(),styles);
        SetMenuOpen(false);
        Gdiplus::GdiplusShutdown(token);
        static_assert(LumeWidgetMenu::AcrylicCommand==1461);
        ApplyClick(island_dispatch::lens_island_menu(command,static_cast<bool>(setCompactStyle)),-1);
    }
    island_input::Delays HoverDelays() const {
        return island_input::lens_island_hover({SnapIslandHoverDelay(display.hoverDelayMs),
            display.hoverExpand&&hoverHit!=island_input::Resume&&pressed!=island_input::Resume,
            hovered,expanded,hoverExpanded,suppressed,menuOpen,notice&&notice->transient,
            linkSheet.Active(),noticeSearch!=nullptr});
    }
    void SyncHoverExpansion() {
        if(!hwnd)return;
        KillTimer(hwnd,HoverTimer);
        if(const auto delay=HoverDelays().open)SetTimer(hwnd,HoverTimer,delay,nullptr);
    }
    void Hover(bool inside) {
        if(!inside&&(draggingFile||toolPointer.has_value()))return;
        if (inside == hovered) return;
        hovered = inside;
        if (inside) {
            KillTimer(hwnd, CollapseTimer);
            SyncHoverExpansion();
        } else {
            KillTimer(hwnd, HoverTimer);
            hoverHit = -1;
            // Collapse after leaving: quickly when opened by hover, otherwise after a pause.
            if(const auto delay=HoverDelays().close)SetTimer(hwnd,CollapseTimer,delay,nullptr);
            Activity(LeaveDelay, false);
        }
        Animate(true);
    }
    void RequestHoverPaint() {
        // Windows coalesces internal paints behind pending pointer input.
        // Any intervening animation/content frame satisfies the same request.
        if(clock.Running()||hoverPaintPending||!visible||suppressed||Paused())return;
        hoverPaintPending=RedrawWindow(hwnd,nullptr,nullptr,RDW_INTERNALPAINT)!=FALSE;
        if(!hoverPaintPending)Place();
    }

    void RefreshSecond(){
        SyncPerformance();
        compactData.Refresh();
        // Align the next update to the local second, even after sleep or a busy UI frame.
        if(!SetTimer(hwnd,TickTimer,1005u-compactData.time.wMilliseconds,nullptr))
            SetTimer(hwnd,TickTimer,1000,nullptr);
        compactData.files=static_cast<unsigned>(tools->files.size());
        TickClockFlip();
        Pulse(true);
        if(visible&&!clock.Running())Place();
        CheckForeground();
        if (const auto now = Today(); now != today) {
            today = now;
            todoCacheValid = false;
            todoScroll = 0;
            calendarInfo.clear();
            if (visible && !clock.Running()) Place();
        }
    }
    void Timer(UINT_PTR id){
        using island_runtime::Effect;
        const auto now=GetTickCount64();
        if(Paused()){
            ParkRendering();
            // Keep logical reminders, clipboard retries and transfer state
            // alive. The primary island also delivers the shared shell tick.
            if(id==TickTimer){if(act)act(dynamic_island::Action::Tick);return;}
            if(id==BarsTimer||id==ClockFlipTimer||id==ContentTimer||id==AnimationTimer||
               id==HoverTimer||id==CollapseTimer||id==IdleTimer||id==ToolMotionTimer||id==ToolReorderTimer){
                KillTimer(hwnd,id);return;
            }
        }else if(renderParked)CheckForeground();
        if(id==PauseTimer){PauseTimeout(now);return;}
        if(id==TickTimer&&pauseUntil&&now>=pauseUntil)PauseTimeout(now);
        const bool finished=id==BarsTimer&&Pulse();
        const auto hover=id==HoverTimer||id==CollapseTimer?HoverDelays():island_input::Delays{};
        const island_runtime::Timer state{
            now,messageStart,messageExit,id==ToolMotionTimer&&fileArrivalAt>=0?Seconds()-fileArrivalAt:-1.,
            static_cast<unsigned>(arrivingFiles.size()),static_cast<unsigned>(page),
            linkSheet.Active(),id==CopyFeedbackTimer&&pressed==299&&GetCapture()==hwnd,expanded,clock.Running(),
            id==ToolReorderTimer&&toolPointer&&(GetAsyncKeyState(VK_ESCAPE)&0x8000),
            ReduceMotionForIdle(),id==TickTimer&&window_layer::balancedIdle&&window_layer::Suppressed(hwnd),
            captionFullscreen,suppressed,visible,id==ClockFlipTimer&&ClockFlipShown(),
            id==ClockFlipTimer&&clockFlip.Active(now),finished,pulseInterval!=0,notice&&notice->voiceCaption,
            id==BarsTimer&&!finished&&pulseInterval&&LyricLayoutChanged(),
            hover.mayOpen,hover.mayClose,static_cast<bool>(notice),MessagePopup(),notificationDetail,hovered};
        const auto plan=island_runtime::lens_island_timer(id,&state);
        if(plan.kill)KillTimer(hwnd,id);
        if(plan.rearm)SetTimer(hwnd,id,plan.rearm,nullptr);
        switch(plan.effect){
        case Effect::None:break;
        case Effect::Tick:case Effect::ClockTick:case Effect::QuietTick:
            if(plan.effect==Effect::Tick)RefreshSecond();
            if(plan.effect==Effect::ClockTick)GetLocalTime(&compactData.time);
            if(act)act(dynamic_island::Action::Tick);
            return;
        case Effect::Frame:Frame();return;
        case Effect::Expand:Expand(true,true);return;
        case Effect::Collapse:Expand(false);return;
        case Effect::Animate:Animate();return;
        case Effect::Idle:SyncIdleTimer();Animate();return;
        case Effect::Exit:BeginMessageExit();return;
        case Effect::Content:ContentTick();return;
        case Effect::StopFlip:StopClockFlip();break;
        case Effect::ClearCopy:copyFeedback=false;copiedHit=-1;SyncNoticeLayer();Animate();return;
        case Effect::Retry:CaptureClipboardText();return;
        case Effect::ClearArrival:fileArrivalAt=-1;arrivingFiles.clear();break;
        case Effect::ClearStage:stagedCount=0;break;
        case Effect::CancelDrag:EndToolDrag(false);return;
        case Effect::MoveDrag:PreviewToolDrag(true);break;
        case Effect::CloseLink:CloseLink();return;
        case Effect::StopMessage:StopMessageMotion();break;
        case Effect::Dismiss:DismissNotice();return;
        }
        if(plan.place)Place();
    }
    static LRESULT Procedure(void* owner,HWND hwnd,UINT message,WPARAM w,LPARAM l) {
        auto* self=static_cast<Impl*>(owner);
        // A synchronous command can release the session while its handler is
        // still unwinding. Keep the implementation alive for this dispatch.
        const auto live=self->weak_from_this().lock();
        if(message==WM_NCCREATE)self->hwnd=hwnd;
        if(message!=WM_NCDESTROY&&(!live||self->stopping||self->hwnd!=hwnd))
            return DefWindowProcW(hwnd,message,w,l);
        // While parked, deliver one settled frame per actual gesture, never
        // per hover/timer. Scope it to this dispatch even for a nested menu.
        const bool input=message==WM_LBUTTONDOWN||message==WM_LBUTTONUP||message==WM_RBUTTONUP||
            message==WM_MOUSEWHEEL||message==WM_MOUSEHWHEEL||message==WM_KEYDOWN||
            message==OutsideMessage||(message==WM_MOUSEMOVE&&(w&MK_LBUTTON));
        if(input && self->Paused() && (self->suppressed || window_layer::Suppressed(hwnd)))return 0;
        struct InputScope {
            bool& frame;
            const bool prior;
            ~InputScope(){frame=prior;}
        } scope{self->userFrame,self->userFrame};
        self->userFrame=input && self->Paused();
        if(self->userFrame && (message==WM_LBUTTONDOWN || message==WM_RBUTTONUP)) {
            const auto priorHit=self->Hit(l);
            self->Settle();
            if(!self->hwnd||self->Hit(l)!=priorHit)return 0;
        }
        if(message==window_layer::ContentVisibilityMessage()) {
            self->CheckForeground();
            if(!self->Paused())self->SyncPerformance();
            return 0;
        }
        if(message==desktop_level::Message()) {
            self->CheckForeground();
            if(!self->Paused()&&!self->suppressed&&!window_layer::Suppressed(hwnd)) {
                self->Animate();
                if(!self->AboveApplications()&&IsWindowVisible(hwnd))desktop_level::Place(hwnd,false);
            }
            return 0;
        }
        if (!self->AboveApplications()) {
            if (message == WM_WINDOWPOSCHANGING) desktop_level::Changing(l);
        }
        switch (message) {
        case WM_DROPFILES: {
            const auto drop=reinterpret_cast<HDROP>(w);
            std::vector<std::wstring> paths;
            const UINT count=DragQueryFileW(drop,0xffffffff,nullptr,0);
            for(UINT i=0;i<count&&i<64;++i){
                const UINT length=DragQueryFileW(drop,i,nullptr,0);if(!length||length>32760)continue;
                std::wstring path(length+1,L'\0');DragQueryFileW(drop,i,path.data(),length+1);path.resize(length);
                paths.push_back(std::move(path));
            }
            POINT point{};const bool client=DragQueryPoint(drop,&point)!=FALSE;
            DragFinish(drop);self->DropFiles(paths,client?self->LinkZone(point):island_link::Sheet::Zone::None);return 0;
        }
        case WM_KILLFOCUS:self->CancelResumePress();break;
        case WM_CANCELMODE:
            self->trackingLeave=self->hoverPaintPending=false;
            self->CancelResumePress();
            self->CancelToolDrag();
            if(window_layer::Suppressed(hwnd)) {
                self->ResetLink();
                self->suppressed=true;
                self->PresentNotice(false);
                self->copyFeedback=false;self->copiedHit=-1;self->Publish({},0);self->SyncNoticeLayer();
                self->notificationDetail=false;self->WatchOutside(false);
                if(self->Paused()){
                    self->ParkRendering();
                }else{
                    self->expanded=self->hoverExpanded=false;
                    self->DetachGlass();self->StopClock();self->Pulse();
                    self->performance.SetActive(false);
                    ForgetAcrylicWindow(hwnd);
                }
            }
            return 0;
        case ForegroundMessage: self->CheckForeground(); return 0;
        case LinkChangedMessage:self->UpdateLinkTargets();return 0;
        case PerformanceMessage:
            if (!self->performanceTarget.load()) return 0;  // a late sample after shutdown
            self->performanceSample = self->performance.Latest();
            if(self->visible&&!self->clock.Running()&&self->MeterState()==island_runtime::Sampling::Sample)
                self->Place();
            return 0;
        case PlayerIconMessage:
            if(self->playerIcon.Complete()&&self->visible&&!self->clock.Running())self->Place();
            return 0;
        case FileIconMessage:
            if(self->fileIconTarget.load()&&self->visible&&self->expanded&&self->page==IslandPage::Files&&!self->clock.Running())self->Place();
            return 0;
        case ToolsChangedMessage: {
            self->copiedHit=-1;
            // Clipboard history is shared across displays. A refresh from a
            // peer must also respect the popup preference and quiet sequence.
            const bool quietCopy=w&&(!self->display.autoPopupEnabled||
                (self->quietClipboardSequence&&self->quietClipboardSequence==static_cast<DWORD>(l)));
            self->RefreshTools(!quietCopy);
            if(quietCopy)self->Animate();
            return 0;
        }
        case FrameMessage:
            if (self->clock.Consumed(l)) self->Frame();
            return 0;
        case WM_MOUSEWHEEL: self->Wheel(GET_WHEEL_DELTA_WPARAM(w),false,l); return 0;
        // Tilting the wheel or swiping sideways on a touchpad: right moves to the next page.
        case WM_MOUSEHWHEEL: self->Wheel(-GET_WHEEL_DELTA_WPARAM(w),true,l); return 0;
        case OutsideMessage: if (!self->menuOpen && GetCapture()!=hwnd) self->Expand(false); return 0;
        case EndSearchMessage:
            if(self->noticeSearch==reinterpret_cast<HWND>(l)){self->EndHistorySearch(w!=0);self->Place();}
            return 0;
        case WM_MOUSEACTIVATE: return MA_NOACTIVATE;
        case WM_CLIPBOARDUPDATE:
            self->clipboardRetries=0;KillTimer(hwnd,ClipboardRetryTimer);self->CaptureClipboardText();return 0;
        case WM_ERASEBKGND: return 1;
        case WM_PAINT: {
            PAINTSTRUCT paint{};
            BeginPaint(hwnd, &paint);
            EndPaint(hwnd, &paint);
            if(std::exchange(self->hoverPaintPending,false)&&!self->clock.Running())self->Place();
            return 0;
        }
        case WM_TIMER:self->Timer(w);return 0;
        case WM_LBUTTONDOWN:
            self->pressed = self->Hit(l);
            if(self->DividerHit(self->pressed)){
                const auto now=GetMessageTime();
                if(self->lastDividerClick&&static_cast<DWORD>(now)-self->lastDividerClick<=GetDoubleClickTime()){
                    self->inbox.share=notice_columns::Columns::DefaultShare;
                    self->lastDividerClick=0;self->pressed=-1;self->Place();return 0;
                }
                self->lastDividerClick=static_cast<DWORD>(now);
                self->sizingColumns=true;
            }
            if(self->pressed==MusicSeek)self->Scrub(l);
            self->pressedPhone=self->linkSheet.DeviceAt(self->pressed);
            self->pressPoint={GET_X_LPARAM(l),GET_Y_LPARAM(l)};
            if(self->pressed==island_input::Resume)ClientToScreen(hwnd,&self->pressPoint);
            if (self->pressed >= 0) SetCapture(hwnd);
            if(self->linkSheet.Active()&&!self->clock.Running())self->Place();
            return 0;
        case WM_MOUSEMOVE: {
            if(self->Paused()&&!self->userFrame)return 0;
            using island_dispatch::Gesture;
            const auto gesture=self->PointerMove(l,(w&MK_LBUTTON)!=0);
            switch(gesture){
            case Gesture::CancelPress:self->CancelResumePress();break;
            case Gesture::Size:
                self->inbox.Resize(self->width.x,self->ToolPoint(l).x);
                SetCursor(LoadCursorW(nullptr,IDC_SIZEWE));self->Place();return 0;
            case Gesture::Scrub:self->Scrub(l);return 0;
            case Gesture::Cancel:self->EndToolDrag(false);return 0;
            case Gesture::Begin:case Gesture::BeginOutside:self->BeginToolDrag(l);break;
            default:break;
            }
            if(self->toolPointer){
                self->toolPointer=self->ToolPoint(l);
                if(gesture==Gesture::Outside||gesture==Gesture::BeginOutside){self->DragStagedOutside();return 0;}
                self->PreviewToolDrag();SetCursor(LoadCursorW(nullptr,IDC_SIZEALL));
                if(!self->clock.Running())self->Place();
                return 0;
            }
            self->Hover(true);
            const auto hit=self->Hit(l);
            const auto state=self->ClickState();
            SetCursor(LoadCursorW(nullptr,self->DividerHit(hit)?IDC_SIZEWE:
                island_dispatch::lens_island_hand(&state,hit)?IDC_HAND:IDC_ARROW));
            if (self->hoverHit != hit) {
                const bool resume=self->hoverHit==island_input::Resume||hit==island_input::Resume;
                self->hoverHit = hit;
                if(resume)self->SyncHoverExpansion();
                self->RequestHoverPaint();
            }
            if(!self->trackingLeave){
                TRACKMOUSEEVENT tracking{sizeof(tracking), TME_LEAVE, hwnd, 0};
                self->trackingLeave=TrackMouseEvent(&tracking)!=FALSE;
            }
            return 0;
        }
        case WM_MOUSELEAVE: self->trackingLeave=false;self->Hover(false);return 0;
        case WM_LBUTTONUP: {
            if(self->sizingColumns){self->sizingColumns=false;self->pressed=-1;if(GetCapture()==hwnd)ReleaseCapture();return 0;}
            if(self->toolPointer.has_value()){
                self->toolPointer=self->ToolPoint(l);self->PreviewToolDrag();
                self->EndToolDrag(true);
                return 0;
            }
            const auto hit = self->pressed;
            if(hit==MusicSeek&&GetCapture()==hwnd){
                self->Scrub(l);
                self->ClearLyric();
                self->pressed=-1;ReleaseCapture();
                const auto seek=island_window::lens_island_seek_release(GetTickCount64(),
                    self->view.media.duration,self->scrubFraction,self->expanded,self->notificationDetail,
                    self->page==IslandPage::Music,self->Workspace(),self->MusicEnabled(hit));
                if(seek.send){
                    self->scrubUntil=seek.until;
                    self->seekHandler(self->view.media,seek.position);
                }
                if(!self->clock.Running())self->Place();
                return 0;
            }
            const bool clicked = GetCapture() == hwnd && hit >= 0 && self->Hit(l) == hit &&
                (hit!=island_input::Resume||self->PointerMove(l,true)!=island_dispatch::Gesture::CancelPress)&&
                self->pressedPhone==self->linkSheet.DeviceAt(hit);
            self->pressed = -1;
            if (GetCapture() == hwnd) ReleaseCapture();
            if (clicked) self->Click(hit);
            return 0;
        }
        case WM_CAPTURECHANGED: {
            self->sizingColumns=false;
            const bool dragging=self->toolPointer.has_value();self->CancelToolDrag();self->pressed=-1;
            if(dragging&&self->visible&&!self->clock.Running())self->Place();return 0;
        }
        case WM_KEYDOWN:
            if(w==VK_ESCAPE&&self->linkSheet.Active()){self->CloseLink();return 0;}
            if(w==VK_ESCAPE&&self->toolPointer.has_value()){self->EndToolDrag(false);return 0;}
            break;
        case WM_CONTEXTMENU: return 0;
        case WM_RBUTTONUP: {
            if(self->linkSheet.Active()){self->CloseLink();return 0;}
            self->hoverHit = self->Hit(l);
            POINT point{GET_X_LPARAM(l), GET_Y_LPARAM(l)};
            ClientToScreen(hwnd, &point);
            if(self->expanded&&self->page==IslandPage::Files&&self->hoverHit>=3100&&self->hoverHit<3132){
                self->StagedMenu(static_cast<std::size_t>(self->hoverHit-3100),point);return 0;
            }
            self->Menu(point,self->hoverHit==WorkspaceEditAction(dynamic_island::ExpandedWidget::Countdown));
            return 0;
        }
        case WM_DPICHANGED:
            self->EndHistorySearch(false);
            self->clock.InvalidateDisplayTiming();
            self->dpi = HIWORD(w);
            self->SyncFileIcons();
            if(self->canvas)self->Animate();
            return 0;
        case WM_DISPLAYCHANGE:
            self->clock.InvalidateDisplayTiming();
            self->Place();
            return 0;
        case WM_SETTINGCHANGE:
            self->faceMotion=Animations();
            if(!self->faceMotion)self->SettleFeedback();
            self->Pulse();
            self->clock.InvalidateDisplayTiming();
            if(w==SPI_SETDESKWALLPAPER && self->Acrylic())InvalidateAcrylicWallpaper();
            break;
        case LumeAcrylicChangedMessage:
            if(self->Acrylic()&&!self->suppressed&&!self->clock.Running())self->Place();
            return 0;
        case WM_CLOSE: if (self->act) self->act(dynamic_island::Action::Close); return 0;
        case WM_NCDESTROY:
            ForgetAcrylicWindow(hwnd);
            if (!self->display.topmost) desktop_level::Forget(hwnd);
            if (self->hwnd==hwnd) {
                self->hwnd=nullptr;
                self->Stop();
            }
            break;
        default: break;
        }
        return DefWindowProcW(hwnd, message, w, l);
    }
};
void RefreshIslandLink(){
    // Sessions live on the shell UI thread. Reconciliation is deferred so a
    // send callback never mutates the drop handler while it is dispatching.
    const bool available=IslandLinkAvailable();
    IslandWindow::Impl::EachWindow([available](IslandWindow::Impl* island){
        if(island->hwnd&&(island->linkEnabled!=available||island->linkSheet.TracksDevices()))
            PostMessageW(island->hwnd,LinkChangedMessage,0,0);
    });
}
IslandWindow::IslandWindow(HINSTANCE i, Act act, std::function<bool()> allow, EditWidget edit)
    : impl_(std::make_shared<Impl>(i, std::move(act), std::move(allow), std::move(edit))) {}
IslandWindow::~IslandWindow() = default;
void IslandWindow::SetSeekHandler(SeekHandler value){impl_->seekHandler=std::move(value);}
void IslandWindow::SetCompactStyleHandler(CompactStyleHandler value){impl_->setCompactStyle=std::move(value);}
void IslandWindow::SetToolsData(std::shared_ptr<IslandToolsData> value){
    if(!value)return;
    impl_->tools=std::move(value);impl_->clipboardOffset=impl_->fileOffset=0;
    impl_->RefreshTools();
    if(impl_->hwnd&&!impl_->clock.Running())impl_->Place();
}
void IslandWindow::RefreshTools(){impl_->RefreshTools();}
std::optional<performance::Snapshot> IslandWindow::PerformanceReading() const { return impl_->performanceSample; }
bool IslandWindow::Start(const widget::Preferences& p, const IslandDisplay& d) { return impl_->Start(p, d); }
void IslandWindow::SetMonitor(const IslandMonitor& monitor) {
    if(impl_->targetMonitor&&*impl_->targetMonitor==monitor)return;
    impl_->targetMonitor=monitor;
    impl_->clock.InvalidateDisplayTiming();
    if(!impl_->hwnd)return;
    impl_->DetachGlass();
    impl_->StopClock();
    RECT current{};GetWindowRect(impl_->hwnd,&current);
    SetWindowPos(impl_->hwnd,nullptr,monitor.work.left+(monitor.work.right-monitor.work.left-(current.right-current.left))/2,
        monitor.work.top,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE);
    impl_->dpi=GetDpiForWindow(impl_->hwnd);if(!impl_->dpi)impl_->dpi=96;
    impl_->SyncFileIcons();
    impl_->CheckForeground();impl_->Activity();impl_->Place();impl_->Animate();
}
void IslandWindow::Stop() { impl_->Stop(); }
bool IslandWindow::SetDisplay(const IslandDisplay& d) {
    if(impl_->display.expandedWidgets!=d.expandedWidgets)impl_->musicFocused=false;
    if (!impl_->hwnd) { impl_->display = d; return true; }
    const auto previous = impl_->display;
    static_assert(static_cast<unsigned>(IslandMaterial::Acrylic)==3);
    const auto style=[](const IslandDisplay& value)->island_window::Style{
        return {static_cast<unsigned>(value.shape),static_cast<unsigned>(value.size),static_cast<unsigned>(value.material),
            static_cast<unsigned>(value.face),static_cast<unsigned>(value.timeFont),value.hoverDelayMs,
            value.autoHide,value.compactTimeEnabled,value.hoverExpand};
    };
    const auto policy=[&]{return lens_island_style_change(style(previous),style(d),
        impl_->hoverExpanded,impl_->expanded,impl_->hovered);};
    if(policy().detach)ForgetAcrylicWindow(impl_->hwnd);
    impl_->StopClockFlip();
    if (!impl_->Start(impl_->prefs, d)) {
        // A layering change destroys the window before creating the new one:
        // bring the previous window back so the island does not vanish.
        if (!impl_->hwnd) impl_->Start(impl_->prefs, previous);
        else impl_->display = previous;
        return false;
    }
    const auto change=policy();
    if(change.reveal)impl_->Activity();
    if(change.sync)impl_->SyncHoverExpansion();
    if(change.reset)impl_->hoverExpanded=false;
    if(change.collapse)SetTimer(impl_->hwnd,CollapseTimer,change.collapse,nullptr);
    return true;
}
void IslandWindow::SetAutoPopupEnabled(bool enabled) {
    if (impl_->display.autoPopupEnabled == enabled) return;
    impl_->display.autoPopupEnabled = enabled;
    impl_->ReconcileAutoPopup();
    if (!enabled) impl_->Animate();
}
void IslandWindow::Update(IslandPresentation view) {
    const bool had = impl_->HasMedia();
    const auto& old=impl_->view.media;
    const auto& next=view.media;
    const auto now=GetTickCount64();
    const island_window::Context context{now,impl_->Position(),impl_->scrubFraction,
        impl_->expanded,impl_->SingleLine(),impl_->CompactMedia(),impl_->HasCompactWidgets(),had,
        impl_->notice||impl_->copyFeedback||impl_->linkSheet.Active(),old.artwork!=next.artwork,
        (impl_->pressed>=1&&impl_->pressed<=Impl::MusicSeek)||impl_->pressed==island_input::Resume,
        impl_->display.autoHide,impl_->pauseUntil};
    const auto plan=lens_island_window_update(&impl_->captionState,
        island_window::Snapshot(old),island_window::Snapshot(next),context);
    if(plan.scrub)impl_->scrubUntil=0;
    if(plan.release){
        impl_->pressed=-1;
        if(impl_->hwnd&&GetCapture()==impl_->hwnd)ReleaseCapture();
    }
    if(plan.fade)impl_->FadeMedia();
    else if(plan.clear&&!next.playing&&!plan.pauseUntil)impl_->mediaFadeAt=-1;
    impl_->SetPause(plan.pauseUntil,now);
    if(plan.track)impl_->trackAt=impl_->StartFeedback();
    if(plan.play)impl_->playAt=impl_->StartFeedback();
    if(plan.art)impl_->artAt=impl_->StartFeedback();
    if(plan.clear)impl_->ClearLyric();
    else if(plan.pause)impl_->lyricFrom.clear();
    impl_->view = std::move(view);
    impl_->mediaAt = now;
    if (!impl_->hwnd) return;
    impl_->playerIcon.Select(impl_->hwnd,PlayerIconMessage,impl_->view.media.available?impl_->view.media.app:std::string{});
    if(plan.layer){
        impl_->SyncNoticeLayer();
        impl_->CheckForeground();
    }
    impl_->Pulse();
    if(plan.activity){
        const bool titleOnly=impl_->playerIcon.NetEase()&&!impl_->view.media.positionKnown&&!impl_->view.media.playing;
        impl_->AutomaticActivity(titleOnly?12000:IdleDelay,false);
    }
    if(had!=impl_->HasMedia()||plan.animate||impl_->LyricLayoutChanged())impl_->Animate();
    else if (impl_->visible && !impl_->clock.Running() && !IsIconic(impl_->hwnd) &&
             !(impl_->ReduceMotionForIdle()&&impl_->pulseInterval&&!impl_->expanded)) impl_->Place();
}
void IslandWindow::Expand(bool expanded) { impl_->Expand(expanded); }
void IslandWindow::SetTodoSource(IslandTodoSource source) {
    impl_->todos=std::move(source);impl_->todoCacheValid=false;impl_->todoScroll=0;
}
void IslandWindow::SetHistorySource(std::shared_ptr<const std::vector<IslandHistoryEntry>> history,
                                    std::function<bool(std::uint64_t)> openEntry,
                                    std::function<void(std::uint64_t)> deleteEntry,ReadMarkers read,std::array<int,3> limits) {
    if(read)impl_->inbox.read=std::move(read);
    const auto change = island_window::lens_island_history_change(impl_->history == history, history != nullptr,
        impl_->inbox.limits.data(), limits.data(), !!impl_->deleteHistoryEntry, !!deleteEntry);
    impl_->openHistoryEntry = std::move(openEntry);
    impl_->deleteHistoryEntry = std::move(deleteEntry);
    if (change == island_window::SourceChange::Unchanged) return;
    if (change == island_window::SourceChange::Detach) impl_->EndHistorySearch(true);
    impl_->inbox.limits=limits;
    impl_->inbox.Update(history.get(),impl_->history.get());
    impl_->history = std::move(history);
    impl_->RefreshFeed(island_window::FeedKind::History, impl_->page == IslandPage::History);
}
void IslandWindow::SetWeather(dynamic_island::Weather value) {
    impl_->weather = std::move(value);
    impl_->RefreshFeed(island_window::FeedKind::Weather, true);
}
void IslandWindow::RefreshTodos() {
    impl_->todoCacheValid = false;
    impl_->RefreshFeed(island_window::FeedKind::Todos, impl_->page == IslandPage::Reminder || impl_->Workspace());
}
IslandPage IslandWindow::Page() const { return impl_->page; }
bool IslandWindow::ShowNotice(const std::string& id, const std::wstring& title, const std::wstring& time,
                              std::function<void()> shown) {
    return impl_->ShowNotice(id, title, time, std::move(shown));
}
bool IslandWindow::ShowNotification(const IslandNotification& value) { return impl_->ShowNotification(value); }
void IslandWindow::ClearNotifications() { impl_->ClearNotifications(); }
void IslandWindow::CancelOffWorkCountdown() {
    // Timed countdowns present immediately. Dismiss just that overlay and resume queued messages.
    if (impl_->notice && impl_->notice->voiceCaption) impl_->DismissNotice();
}
void IslandWindow::ClearMessageNotifications(bool qq,bool wechat,bool ai){
    const NotificationReceiverOptions active{true,qq,wechat,false,false,ai};
    const auto selected=[&](const auto& n){
        return n.transient&&notice_policy::lens_notice_selected(&active,notice_policy::Borrow(n.coalesceKey));
    };
    unsigned remove=0;
    for(unsigned i=0;i<impl_->leases.size();++i)
        if(impl_->leases[i]&&selected(*impl_->leases[i]))remove|=1u<<i;
    impl_->RemovePopups(remove);
}
HWND IslandWindow::Handle() const { return impl_->hwnd; }
bool IslandWindow::Expanded() const { return impl_->expanded; }
bool IslandWindow::Shown() const { return impl_->hwnd && impl_->visible && !impl_->suppressed && !window_layer::Suppressed(impl_->hwnd); }
WidgetBitmap IslandWindow::Frame() const { return impl_->bitmap; }
IslandPreviewFrame IslandWindow::Preview(const IslandDisplay& display,bool expanded,float advanceSeconds) {
    if(!impl_->preview) {
        impl_->preview=std::make_unique<Impl>(impl_->instance,Act{});
        auto& sample=impl_->preview->view.media;
        sample.available=true;sample.playing=true;sample.title=L"Forest";sample.artist=L"Lens";
        sample.position=35;sample.duration=180;sample.energy=.35f;
        sample.spectrum={.3f,.45f,.7f,.5f,.8f,.6f,.4f,.55f,.7f,.45f,.6f,.35f,.5f,.8f,.65f,.4f};
        sample.artwork=IslandPreviewRenderer::SampleCover();
    }
    auto& p=*impl_->preview;
    impl_->compactData.Refresh();impl_->compactData.files=static_cast<unsigned>(impl_->tools->files.size());
    impl_->SyncPerformance();impl_->performanceSample=impl_->performance.Latest();
    p.compactData=impl_->compactData;p.weather=impl_->weather;p.performanceSample=impl_->performanceSample;p.view.english=impl_->view.english;
    wchar_t time[16]{};swprintf_s(time,L"%02u:%02u",p.compactData.time.wHour,p.compactData.time.wMinute);
    p.view.time=time;p.today=Today();p.todos.forDay=impl_->todos.forDay;
    p.view.remaining=impl_->view.remaining;p.view.focusing=impl_->view.focusing;p.view.finished=impl_->view.finished;
    if(!p.canvas)p.canvas=std::make_unique<WidgetCanvas>();
    p.display=display;p.dpi=96;p.page=IslandPage::Music;p.mediaAt=GetTickCount64();
    p.expanded=expanded;p.hovered=false;p.suppressed=false;p.pageFade.Snap(1);p.tuck.Snap(0);
    const bool first=!p.sampleRendering;
    p.sampleRendering=true;
    p.Targets();p.previewScale.target=Scale(display.size);
    Spring axes[]{p.width,p.height,p.shape,p.previewScale};
    const auto advance=first||advanceSeconds<=0||!Impl::Animations()?0.f:advanceSeconds;
    const bool moving=island_motion::lens_island_preview(&axes,advance,p.MotionStyle());
    p.width=axes[0];p.height=axes[1];p.shape=axes[2];p.previewScale=axes[3];
    if(!p.Draw())return {};
    const auto frame=island_window::lens_island_preview_frame(p.drawnWidth,p.drawnHeight,p.CanvasDpi(),
        p.Radius(),p.ScaleFactor(),p.shape.x,p.bitmap.width,p.bitmap.height);
    if(!frame.valid)return {};
    IslandPreviewFrame result;result.width=frame.width;result.height=frame.height;
    result.cornerRadius=frame.radius;result.accent=p.accent;
    result.shapeMix=frame.mix;result.topOffset=frame.offset;
    result.contentScale=frame.scale;
    result.animating=moving;
    result.pixels.width=result.width;result.pixels.height=result.height;
    result.pixels.pixels.resize(static_cast<std::size_t>(result.width)*result.height);
    for(unsigned y=0;y<result.height;++y)
        std::copy_n(p.bitmap.pixels.data()+static_cast<std::size_t>(y)*p.bitmap.width,result.width,
                    result.pixels.pixels.data()+static_cast<std::size_t>(y)*result.width);
    return result;
}
void IslandWindow::ReleasePreview(){impl_->preview.reset();impl_->SyncPerformance();}
CompactSample IslandWindow::ReadCompactSample(){
    impl_->compactData.Refresh();impl_->compactData.files=static_cast<unsigned>(impl_->tools->files.size());
    impl_->performanceSample=impl_->performance.Latest();
    return CollectCompact(impl_->compactData,impl_->weather,impl_->performanceSample,impl_->view.english,true);
}
std::wstring IslandWindow::CompactReadings(){return EncodeCompact(ReadCompactSample());}
void IslandWindow::Settle() { impl_->Settle(); }
}
namespace lume::platform::windows {
}
