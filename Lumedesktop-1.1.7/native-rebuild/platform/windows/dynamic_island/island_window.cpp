#include "platform/windows/dynamic_island/island_window.h"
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
#include "platform/windows/organizer/organizer_motion.h"
#include "core/organizer/organizer_interaction.h"
#include "vendor/nlohmann/json.hpp"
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
#include <wincodec.h>
#include <wincrypt.h>
#include <wrl/client.h>
#include <algorithm>
#include <atomic>
#include <deque>
#include <cmath>
#include <iterator>
#include <map>
#include <optional>
#include <utility>
#include <filesystem>
#include <fstream>

namespace lume::platform::windows {
namespace {
constexpr wchar_t ClassName[] = L"LumeWindowsDynamicIsland";
constexpr UINT_PTR TickTimer = 1, AnimationTimer = 2, HoverTimer = 3, CollapseTimer = 4, BarsTimer = 5, IdleTimer = 6, NoticeTimer = 7,
    ContentTimer = 8, ClockFlipTimer = 9, CopyFeedbackTimer = 11,
    ClipboardRetryTimer=12,ToolMotionTimer=13,StageFeedbackTimer=14,ToolReorderTimer=15,LinkExpiryTimer=16,MessageFrameTimer=17;
constexpr UINT ForegroundMessage = WM_APP + 0x6e2, OutsideMessage = WM_APP + 0x6e3, FrameMessage = WM_APP + 0x6e4,
               PerformanceMessage = WM_APP + 0x6e5, FileIconMessage = WM_APP + 0x6e6,ToolsChangedMessage=WM_APP+0x6e7;
constexpr UINT LinkChangedMessage=WM_APP+0x6e8;
constexpr UINT PlayerIconMessage=WM_APP+0x6e9;
// Base sizes in DIP before the size option scales them.
constexpr float CompactWidth = 196, CompactHeight = 34;
constexpr float PlainWidth = 120, PlainHeight = 30;
constexpr float CompactLyricWidth = 304, CompactLyricHeight = 30;
constexpr float CompactStatusWidth = 100;
constexpr float HoverGrowWidth = 12, HoverGrowHeight = 3;
constexpr float ExpandedWidth = 540, ExpandedHeight = 236;
constexpr float PageWidth = 404, PageHeight = 208;  // Reminder page.
constexpr float ReminderHeight = 228, ToolWidth = 360, ToolHeight = 184;
constexpr float HistoryWidth=notice_columns::Width,HistoryHeight=notice_columns::Height;
constexpr int HistoryTabHit=153,HistoryRowHit=notice_columns::FirstHit;
constexpr UINT CopyFeedbackDurationMs=1100;
constexpr float NoticeWidth = 340, NoticeHeight = 62;
constexpr UINT NoticeMilliseconds = 9000;
constexpr UINT NotificationMilliseconds = 10000;
constexpr UINT MessageMilliseconds = 3000;
constexpr int MaxReminders = 10;
// The canvas keeps this fixed size during animations, so no bitmap or render
// target is reallocated per frame; each frame presents only the live area.
// Leave room for the strongest bounce on the 404 x 208 reminder panel.
constexpr float CanvasWidth = 1536, CanvasHeight = 440;
constexpr std::uint32_t Green = 0x30d158;
constexpr float TopMargin = 8;
constexpr unsigned IslandMarkResource = 6209;
constexpr int ClipboardItemFirst=10000,ClipboardDeleteFirst=12000;
// Auto-hide: how long without activity before tucking, and what stays visible.
constexpr ULONGLONG IdleDelay = 3000, LeaveDelay = 1200;
constexpr float TuckedSliver = 6;
constexpr std::size_t MaxArtworkBytes = 2 * 1024 * 1024;
using Microsoft::WRL::ComPtr;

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
std::wstring Duration(unsigned seconds) {
    const auto s = seconds % 60;
    return std::to_wstring(seconds / 60) + L":" + (s < 10 ? L"0" : L"") + std::to_wstring(s);
}
// Days since 1970-01-01 for a proleptic Gregorian date.
long long CivilDays(calendar::Date d) {
    const int y = d.year - (d.month <= 2 ? 1 : 0);
    const int era = (y >= 0 ? y : y - 399) / 400;
    const int yoe = y - era * 400;
    const int doy = (153 * (d.month + (d.month > 2 ? -3 : 9)) + 2) / 5 + d.day - 1;
    const int doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    return static_cast<long long>(era) * 146097 + doe - 719468;
}
int IsoWeek(calendar::Date d) {
    const int weekday = calendar::Weekday(d), iso = weekday == 0 ? 7 : weekday;
    const auto thursday = calendar::AddDays(d, 4 - iso).value_or(d);
    return (calendar::DayOfYear(thursday) - 1) / 7 + 1;
}
// A light spring settle (about 6% overshoot) for positions, and an ease-out
// cubic for opacity; both reach exactly 1 at the end of the transition.
float SpringSettle(float t) {
    if (t >= 1) return 1;
    return 1 - std::exp(-6 * t) * std::cos(7 * t);
}
float EaseOut(float t) { t = std::clamp(t, 0.f, 1.f); return 1 - (1 - t) * (1 - t) * (1 - t); }
// The day's first festival, else its solar term; the flag marks a festival.
std::pair<std::wstring, bool> CalendarMark(calendar::Date d) {
    const auto lunar = calendar::LookupLunar(d);
    if (!lunar.festivals.empty()) return {text::Wide(lunar.festivals.front()), true};
    if (!lunar.solarTerm.empty()) return {text::Wide(lunar.solarTerm), false};
    return {};
}
// A solid triangle pointing left or right, its corners slightly rounded (the
// outline adds 1 DIP all round, so the outline is inset by that much).
void Triangle(WidgetCanvas& canvas, float cx, float cy, float width, float height, bool left, float alpha) {
    const float w = width - 2, h = height - 2;
    const float tip = cx + (left ? -w / 2 : w / 2), base = cx + (left ? w / 2 : -w / 2);
    canvas.Polygon({base, cy - h / 2, tip, cy, base, cy + h / 2}, 0xffffff, alpha, 2);
}
std::vector<BYTE> ArtworkBytes(const std::string& value) {
    constexpr std::string_view png = "data:image/png;base64,", jpeg = "data:image/jpeg;base64,";
    const auto prefix = value.rfind(png, 0) == 0 ? png.size() : value.rfind(jpeg, 0) == 0 ? jpeg.size() : 0;
    if (!prefix || value.size() > 2800000 || value.size() <= prefix) return {};
    DWORD bytes = 0;
    const auto count = static_cast<DWORD>(value.size() - prefix);
    if (!CryptStringToBinaryA(value.data() + prefix, count, CRYPT_STRING_BASE64 | CRYPT_STRING_STRICT, nullptr, &bytes,
                              nullptr, nullptr) || !bytes || bytes > MaxArtworkBytes)
        return {};
    std::vector<BYTE> result(bytes);
    if (!CryptStringToBinaryA(value.data() + prefix, count, CRYPT_STRING_BASE64 | CRYPT_STRING_STRICT, result.data(),
                              &bytes, nullptr, nullptr))
        return {};
    result.resize(bytes);
    return result;
}
std::shared_ptr<const WidgetBitmap> DecodeArtwork(const std::string& value) {
    const auto bytes = ArtworkBytes(value);
    if (bytes.empty()) return {};
    ComPtr<IWICImagingFactory> factory;
    ComPtr<IWICStream> stream;
    ComPtr<IWICBitmapDecoder> decoder;
    ComPtr<IWICBitmapFrameDecode> frame;
    ComPtr<IWICBitmapClipper> clip;
    ComPtr<IWICBitmapScaler> scale;
    ComPtr<IWICFormatConverter> convert;
    UINT w = 0, h = 0;
    if (FAILED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&factory))) ||
        FAILED(factory->CreateStream(&stream)) ||
        FAILED(stream->InitializeFromMemory(const_cast<BYTE*>(bytes.data()), static_cast<DWORD>(bytes.size()))) ||
        FAILED(factory->CreateDecoderFromStream(stream.Get(), nullptr, WICDecodeMetadataCacheOnDemand, &decoder)) ||
        FAILED(decoder->GetFrame(0, &frame)) || FAILED(frame->GetSize(&w, &h)) || !w || !h || w > 2048 || h > 2048)
        return {};
    const auto side = std::min(w, h);
    WICRect crop{static_cast<INT>((w - side) / 2), static_cast<INT>((h - side) / 2), static_cast<INT>(side),
                 static_cast<INT>(side)};
    const auto output = std::min(128u, side);
    if (FAILED(factory->CreateBitmapClipper(&clip)) || FAILED(clip->Initialize(frame.Get(), &crop)) ||
        FAILED(factory->CreateBitmapScaler(&scale)) ||
        FAILED(scale->Initialize(clip.Get(), output, output, WICBitmapInterpolationModeFant)) ||
        FAILED(factory->CreateFormatConverter(&convert)) ||
        FAILED(convert->Initialize(scale.Get(), GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, nullptr, 0,
                                   WICBitmapPaletteTypeCustom)))
        return {};
    auto bitmap = std::make_shared<WidgetBitmap>();
    bitmap->width = bitmap->height = output;
    bitmap->pixels.resize(static_cast<std::size_t>(output) * output);
    if (FAILED(convert->CopyPixels(nullptr, output * 4, output * output * 4,
                                   reinterpret_cast<BYTE*>(bitmap->pixels.data()))))
        return {};
    return bitmap;
}
struct Spring {
    float x = 0, v = 0, target = 0;
    void Snap(float value) { x = target = value; v = 0; }
    // Damped spring; stiffness/damping chosen for a short, slight overshoot.
    void Step(float dt, float stiffness, float damping) {
        const float a = -stiffness * (x - target) - damping * v;
        v += a * dt;
        x += v * dt;
    }
    bool Settled() const { return std::abs(x - target) < .05f && std::abs(v) < .05f; }
};
struct SpringParameters { float stiffness, damping; };
// Scaling stiffness by rate squared and damping by rate changes duration
// without changing the damping ratio. Only the size springs gain overshoot.
SpringParameters MotionParameters(int axis, const IslandDisplay& display) {
    static constexpr float stiffness[6] = {210,260,300,170,260,230};
    static constexpr float damping[6] = {21,24,34,24,30,30};
    const float rate=display.animationSpeed==IslandAnimationSpeed::Slow?.55f:
        display.animationSpeed==IslandAnimationSpeed::Fast?1.75f:1.f;
    const float bounce=axis<2?(display.bounce==IslandBounce::Subtle?1.25f:
        display.bounce==IslandBounce::Bouncy?.64f:1.f):1.f;
    return {stiffness[axis]*rate*rate,damping[axis]*rate*bounce};
}
}  // namespace

std::vector<IslandMonitor> ConnectedIslandMonitors() { return ConnectedDisplayMonitors(); }

struct IslandWindow::Impl {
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
    Spring width, height, presence, tuck, shape; // shape: 0 capsule, 1 attached.
    Spring pageFade;  // 0 right after a page change, 1 settled.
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
    organizer::Interaction toolInteraction;
    OrganizerMotion toolMotion;
    std::optional<OrganizerPoint> toolPointer;
    OrganizerPoint toolDragOffset;
    std::string toolPrimary;
    std::vector<std::string> toolDragOrigin;
    IslandPage toolDragPage=IslandPage::Clipboard;
    double toolMotionAt=0,toolScrollAt=0;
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
        ULONGLONG expiresAt = 0;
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
    std::optional<Notice> notice;
    ULONGLONG messageStart=0,messageExit=0;
    static constexpr float MessageHeight=112.f;
    static constexpr UINT MessageEnterMs=335,MessageExitMs=155;
    bool MessagePopup()const{return notice&&notice->transient&&
        (notice->coalesceKey=="wechat"||notice->coalesceKey=="qq"||notice->coalesceKey=="ai");}
    const wchar_t* MessageName()const{
        if(notice&&notice->coalesceKey=="ai")return view.english?L"AI messages":L"AI 消息";
        return notice&&notice->coalesceKey=="qq"?L"QQ":view.english?L"WeChat":L"微信";
    }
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
    void StepMessage(){
        const auto now=GetTickCount64();
        if(!MessagePopup()||notificationDetail){StopMessageMotion();return;}
        if(messageExit&&now-messageExit>=MessageExitMs){DismissNotice();return;}
        if(!messageExit&&now-messageStart>=MessageEnterMs)StopMessageMotion();
        if(!animating&&visible&&!suppressed)Place();
    }
    static std::wstring LimitMessage(const std::wstring& input,std::size_t limit){
        auto part=input.substr(0,limit);
        if(!part.empty()&&part.back()>=0xd800&&part.back()<=0xdbff)part.pop_back();
        return part;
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
    std::deque<Notice> queued;      // Notices waiting for the current one to finish.
    NotificationIconCache notificationIcons;
    mutable std::string notificationDisplayStatus;
    std::function<bool()> notificationAllowed;
    bool transientLayer = false, captionLayer = false, captionFullscreen = false;
    int pageDirection = 1;          // +1 slides in from the right, -1 from the left.
    std::vector<WidgetRect> reminderRows;
    struct WorkspaceHit { WidgetRect rect; int action; std::optional<IslandTodo> todo; };
    struct WorkspaceWidgetHit { WidgetRect rect; dynamic_island::ExpandedWidget widget; };
    std::vector<WorkspaceHit> workspaceHits;
    std::vector<WorkspaceHit> toolHits;
    std::vector<WorkspaceWidgetHit> workspaceWidgets;
    // Calendar module: the shown month and selected day reset to today on
    // every expansion. Transitions are short time-based curves repainted by
    // ContentTimer only while they run.
    static constexpr int CalendarDayHit=900,CalendarPrevHit=940,CalendarNextHit=941,CalendarTodayHit=942,CalendarAreaHit=950;
    static constexpr int WorkspaceEditFirst=1000;
    struct CalendarMotion { double start=-1; int direction=1; calendar::Date from{}; };
    calendar::Date calendarSelected{};
    std::optional<IslandAlmanacReading> almanacReading;
    int calendarYear=0,calendarMonth=0;
    CalendarMotion monthMotion,dayMotion;
    double calendarPillAt=-1,calendarWheelAt=-1;
    bool calendarPill=false;
    float viewSlide=0;  // Horizontal page offset applied around the expanded content.
    FrameClock clock;
    HMONITOR refreshMonitor = nullptr;
    LONGLONG refreshPeriod = 0;
    ULONGLONG refreshRetryAt = 0;
    double lastSeconds = 0;
    float drawnWidth = 0, drawnHeight = 0;
    // Retain a stable allocation through transitions; release expanded high
    // water pixels once the compact shape has settled.
    float canvasWidth=480,canvasHeight=260;
    ULONGLONG activeUntil = 0;
    ULONGLONG automaticActiveUntil = 0;
    HWINEVENTHOOK foregroundHook = nullptr;
    bool watchingOutside=false;
    bool menuOpen = false, animating = false;
    WidgetMaterialRuntime glass;
    LumeMaterialParameters lastGlass{};
    EditWidget editWidget;
    CompactStyleHandler setCompactStyle;
    static inline std::vector<Impl*> instances;
    static inline HHOOK outsideHook=nullptr;  // Shared only while at least one island is expanded.

    Impl(HINSTANCE i, Act a, std::function<bool()> allow = {}, EditWidget edit = {})
        : instance(i), act(std::move(a)), notificationAllowed(std::move(allow)), editWidget(std::move(edit)) {}
    ~Impl() { Stop(); }

    float ScaleFactor() const {
        if(!sampleRendering)return Scale(display.size);
        // The large, strongest-bounce workspace can exceed the fixed preview
        // viewport mid-flight. Fit that foreground while keeping desktop size.
        return std::min({previewScale.x,936.f/std::max(1.f,width.x),284.f/std::max(1.f,height.x)});
    }
    // Effective DPI folds the size option into the canvas, so layouts stay in base DIP.
    unsigned CanvasDpi() const { return static_cast<unsigned>(std::lround(static_cast<float>(dpi) * ScaleFactor())); }
    int Px(float value) const { return static_cast<int>(std::lround(value * static_cast<float>(CanvasDpi()) / 96.f)); }
    bool HasMedia() const { return view.media.available; }
    bool CompactPlaying() const { return HasMedia() && view.media.playing; }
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
    bool CaptionPlayback() const { return view.media.playing && dynamic_island::HasLyrics(view.media); }
    bool KeepMediaVisible()const{
        // This affects idle tucking only. Above-game priority still requires lyrics.
        return CaptionPlayback()||(CompactPlaying()&&playerIcon.NetEase());
    }
    bool MediaLane()const{return HasMedia()&&(!view.media.title.empty()||dynamic_island::HasLyrics(view.media));}
    float CaptionSize() const {
        const float size=static_cast<float>(std::clamp(view.media.lyricFontSize,11,17));
        if(CompactCaption())return size+1.5f;
        return expanded&&page==IslandPage::Music&&!Workspace()?std::min(19.f,size+3.5f):size;
    }
    float WidgetReserve() const {
        using W=dynamic_island::CompactWidget;
        return (display.leftWidget!=W::None?108.f:0.f)+(display.rightWidget!=W::None?108.f:0.f);
    }
    bool CompactWidgetsFit(float w) const { return !MediaLane()||w>=WidgetReserve()+148.f; }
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
    struct WorkspaceGeometry { float width,height; };
    // One row: retain each module's proportions, fitting the complete row on
    // narrow displays rather than wrapping or squeezing individual contents.
    static constexpr float WorkspacePad=18,WorkspaceTop=30,WorkspaceBottom=14,WorkspaceGap=18,ModuleHeight=144;
    static constexpr float TodoRowHeight=24,TodoListTop=28,TodoListBottom=ModuleHeight-20;
    static constexpr int TodoVisibleHitSlots=6;
    float WidgetWidth(dynamic_island::ExpandedWidget value) const {
        using W=dynamic_island::ExpandedWidget;
        switch(value){case W::Music:return 232;case W::CalendarWeather:return display.calendarStyle==IslandCalendarStyle::ChineseAlmanac?IslandAlmanacWidth:300;
        case W::Focus:return 130;case W::System:return 276;case W::Todos:return 232;case W::Clock:return 200;
        case W::Countdown:return 200;}
        return 180;
    }
    float WidgetHeight(dynamic_island::ExpandedWidget value) const {
        if(value==dynamic_island::ExpandedWidget::Focus)return 154.f;
        return value==dynamic_island::ExpandedWidget::CalendarWeather&&display.calendarStyle==IslandCalendarStyle::ChineseAlmanac
            ?208.f:ModuleHeight;
    }
    float WorkspaceHeight() const {
        float result=ModuleHeight;
        for(const auto item:display.expandedWidgets)result=std::max(result,WidgetHeight(item));
        return result;
    }
    float WorkspaceNaturalWidth() const {
        const auto count=display.expandedWidgets.size();
        if(!count)return 372;
        float result=WorkspacePad*2+static_cast<float>(count-1)*WorkspaceGap;
        for(const auto item:display.expandedWidgets)result+=WidgetWidth(item);
        return result;
    }
    WorkspaceGeometry WorkspaceSize() const {
        if(display.expandedWidgets.empty())return {372,WorkspaceTop+WorkspaceHeight()+WorkspaceBottom};
        const float desired=WorkspaceNaturalWidth();
        float available=CanvasWidth;
        MONITORINFO monitor{sizeof(monitor)};
        if(!sampleRendering&&ReadMonitor(monitor))
            available=std::max(280.f,static_cast<float>(monitor.rcWork.right-monitor.rcWork.left)*96.f/
                (static_cast<float>(dpi)*Scale(display.size))-24);
        available=std::min(available,CanvasWidth);
        const float fit=std::min(1.f,available/desired);
        return {desired*fit,WorkspaceTop+(WorkspaceHeight()+WorkspaceBottom)*fit};
    }
    float ToolPanelWidth(float panelWidth = ToolWidth) const {
        float available=CanvasWidth;
        MONITORINFO monitor{sizeof(monitor)};
        if(!sampleRendering&&ReadMonitor(monitor))
            available=std::max(280.f,static_cast<float>(monitor.rcWork.right-monitor.rcWork.left)*96.f/
                (static_cast<float>(dpi)*Scale(display.size))-24);
        return std::min(panelWidth,std::min(available,CanvasWidth));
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
        return clockFrom+(target-clockFrom)*Smooth(Progress(clockAt,FeedbackSeconds(.2)));
    }
    float MediaMix()const{
        const float target=CompactPlaying()?1.f:0.f;
        return mediaFrom+(target-mediaFrom)*Smooth(Progress(mediaFadeAt,FeedbackSeconds(.16)));
    }
    float IdleWidth() const {
        if(HasFace())return HasTime()?CompactWidth:100.f;
        return HasTime()?128.f:64.f;
    }
    dynamic_island::LyricLine LineAt(double position,bool dragging=false) const {
        const bool follow=!dragging&&!liveLine&&!lyricText.empty()&&measuredCues.lock()==view.media.lyrics;
        return dynamic_island::CurrentLyric(view.media,position,follow?lyricStart:-1);
    }
    bool WantsLyricRow() const {
        if(!display.compactTimeEnabled||HasCompactWidgets()||!CompactPlaying())return false;
        const auto& media=view.media;
        // Identified music keeps the same layout while artwork or the next cue is pending.
        if(!media.title.empty()&&(media.app.empty()||media.app=="LumaDesk:caption"||
           !media.neteaseSongId.empty()||system_media::LyricPlayer(text::Wide(media.app))))return true;
        return CaptionPlayback()&&!LineAt(Position()).text.empty();
    }
    bool LyricLayoutChanged() const {
        return !expanded&&!notice&&!linkSheet.Active()&&!copyFeedback&&compactLyricRow!=WantsLyricRow();
    }
    void Targets() {
        if(!expanded){
            const bool wanted=WantsLyricRow();
            if(wanted||notice||copyFeedback||linkSheet.Active()||HasCompactWidgets())closingLyricRow=false;
            else if(compactLyricRow)closingLyricRow=true;
            compactLyricRow=wanted;
        }else closingLyricRow=false;
        shape.target=Attached()?1.f:0.f;
        if (reminders.empty() && page == IslandPage::Reminder) page = IslandPage::Music;
        if (!homeSelectedExplicitly&&!Workspace() && !HasMedia() && page == IslandPage::Music && !reminders.empty()) page = IslandPage::Reminder;
        if(linkSheet.Active()){width.target=ToolPanelWidth(linkSheet.Width());height.target=linkSheet.Height();}
        else if(copyFeedback){width.target=236;height.target=34;}
        else if (notificationDetail && notice) { width.target = PageWidth; height.target = PageHeight; }
        else if (notice && !expanded) {width.target=MessagePopup()?ToolPanelWidth(384.f):NoticeWidth;height.target=MessagePopup()?MessageHeight:NoticeHeight;}
        else if (expanded && page == IslandPage::Reminder) { width.target = PageWidth; height.target = ReminderHeight; }
        else if (expanded && page == IslandPage::Radar) {width.target=ToolPanelWidth(radar::Width);height.target=radar::Height;}
        else if (expanded && page == IslandPage::History) { width.target = ToolPanelWidth(HistoryWidth); height.target = HistoryHeight; }
        else if (expanded && ToolPage()) { width.target = ToolPanelWidth(); height.target = ToolHeight; }
        else if (expanded) {
            const auto size=WorkspaceSize();
            width.target=Workspace()?size.width:ToolPanelWidth(ExpandedWidth);
            height.target=Workspace()?size.height:ExpandedHeight;
        }
        else if(HasCompactWidgets()){
            if(MediaLane()){
                const float wide=std::min(440.f,246.f+WidgetReserve());
                width.target=ToolPanelWidth(wide+(hovered?8.f:0.f));
                height.target=36.f+(hovered?2.f:0.f);
            }else{
                width.target=260.f;height.target=36.f;
            }
        }else if(!display.compactTimeEnabled){
            if(!CompactPlaying()){
                width.target=PlainWidth+(hovered?HoverGrowWidth*.5f:0.f);
                height.target=PlainHeight+(hovered?HoverGrowHeight*.5f:0.f);
            }else if(dynamic_island::HasLyrics(view.media)){
                width.target=ToolPanelWidth(344.f+(hovered?8.f:0.f));
                height.target=36.f+(hovered?2.f:0.f);
            }else{
                width.target=236.f+(hovered?HoverGrowWidth:0.f);
                height.target=CompactHeight+(hovered?HoverGrowHeight:0.f);
            }
        }else{
            width.target=(compactLyricRow?ToolPanelWidth(CompactLyricWidth):IdleWidth())+(hovered?HoverGrowWidth:0);
            height.target=CompactHeight+(compactLyricRow?CompactLyricHeight:0.f)+(hovered?HoverGrowHeight:0);
        }
        presence.target = Wanted() ? 1.f : 0.f;
        const bool idle = display.autoHide && GetTickCount64() >= std::max(activeUntil, automaticActiveUntil);
        tuck.target = idle && !hovered && !expanded && !notice && !KeepMediaVisible() ? 1.f : 0.f;
    }
    void SyncIdleTimer() {
        if (!hwnd) return;
        const auto now = GetTickCount64();
        const auto until = std::max(activeUntil, automaticActiveUntil);
        if (display.autoHide && until > now) SetTimer(hwnd, IdleTimer, static_cast<UINT>(until - now) + 20, nullptr);
        else KillTimer(hwnd, IdleTimer);
    }
    // Keeps the island out for a while after something happens, then tucks it.
    void Activity(ULONGLONG hold = IdleDelay, bool animate = true) {
        activeUntil = std::max(activeUntil, GetTickCount64() + hold);
        SyncIdleTimer();
        if (!hwnd || !display.autoHide) return;
        if (animate) Animate();
    }
    void AutomaticActivity(ULONGLONG hold = IdleDelay, bool animate = true) {
        if (!display.autoPopupEnabled) return;
        automaticActiveUntil = std::max(automaticActiveUntil, GetTickCount64() + hold);
        SyncIdleTimer();
        if (animate && hwnd && display.autoHide) Animate();
    }
    void ReconcileAutoPopup() {
        if (!hwnd) return;
        // Keep recording queued clipboard data, including a busy retry, without
        // showing a popup for the clipboard contents from before this change.
        quietClipboardSequence = GetClipboardSequenceNumber();
        if (!display.autoPopupEnabled) {
            automaticActiveUntil = 0;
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
    void Animate() {
        if (!hwnd) return;
        Targets();
        if (presence.target > 0 && !visible) {
            // Appear as a small droplet that springs open, like the iOS island.
            width.Snap(width.target * .5f);
            height.Snap(height.target * .72f);
            presence.Snap(0);
            Targets();  // Snap() also moved the targets.
            Show(true);
        }
        Pulse();
        if (suppressed || !Animations()) { Settle(); return; }
        // Step once per composed display frame (DwmFlush) with a precise clock;
        // a 15 ms timer drifts against the 15.6 ms tick and visibly judders.
        if (!animating) { animating = true; lastSeconds = Seconds(); clock.Start(hwnd, FrameMessage); }
        Frame();
    }
    void Settle() {
        if (!hwnd) return;
        SettleFeedback();
        Targets();
        width.Snap(width.target);
        height.Snap(height.target);
        presence.Snap(presence.target);
        tuck.Snap(tuck.target);
        pageFade.Snap(1);
        linkSheet.zoneTick=0;
        shape.Snap(shape.target);
        StopClock();
        if (presence.x <= 0) { Show(false); return; }
        if (!visible) Show(true);
        Place();
    }
    void StopClock() {
        if (animating) { animating = false; clock.Pause(); }
        if (hwnd) KillTimer(hwnd, AnimationTimer);
        trajectory.clear();
        keyframes.clear();
        shapeFrames.clear();
    }
    // The motion is sampled ahead (every TrajectoryStepMs, from the current
    // state to rest) whenever it starts or its targets change. Each frame reads
    // it at the moment the frame reaches the screen, and the glass is handed
    // the same curve, so the capsule's glass follows it on every refresh even
    // when this thread runs a frame late (it repeated a size, then jumped).
    static constexpr float TrajectoryStepMs = 2;
    struct Motion { float x[6], v[6]; };
    std::vector<Motion> trajectory;
    LONGLONG trajectoryStart = 0;
    float trajectoryTargets[6]{};
    IslandAnimationSpeed trajectorySpeed=IslandAnimationSpeed::Normal;
    IslandBounce trajectoryBounce=IslandBounce::Normal;
    Motion sampled{};
    std::vector<LumeMaterialKeyframe> keyframes;
    std::vector<float> shapeFrames;
    std::array<Spring*, 6> Springs() { return {&width, &height, &presence, &tuck, &pageFade,&shape}; }
    static LONGLONG QpcFrequency() {
        static const LONGLONG frequency = [] { LARGE_INTEGER f{}; QueryPerformanceFrequency(&f); return f.QuadPart; }();
        return frequency;
    }
    // The refresh this frame is shown on: the next vblank of the island's own
    // display, as the glass counts it. (DWM's timing info follows the fastest
    // monitor, 180 Hz next to a 100 Hz island, and was off by up to 8 ms.)
    void InvalidateDisplayTiming() {
        refreshMonitor = nullptr;
        refreshPeriod = 0;
        refreshRetryAt = 0;
    }
    LONGLONG NextDisplayQpc() {
        LARGE_INTEGER now{};
        QueryPerformanceCounter(&now);
        const HMONITOR current = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
        if (!refreshPeriod || current != refreshMonitor ||
            (refreshRetryAt && GetTickCount64() >= refreshRetryAt)) {
            // Display-mode enumeration belongs to configuration changes, not
            // every frame. Keep checking the monitor so crossing screens still
            // picks the correct period without changing the motion's clock.
            DEVMODEW mode{};
            mode.dmSize = sizeof(mode);
            MONITORINFOEXW monitor{};
            monitor.cbSize = sizeof(monitor);
            const bool read = GetMonitorInfoW(current, &monitor) &&
                EnumDisplaySettingsW(monitor.szDevice, ENUM_CURRENT_SETTINGS, &mode) && mode.dmDisplayFrequency > 1;
            const double hz = read ? mode.dmDisplayFrequency : 60.0;
            refreshMonitor = current;
            refreshPeriod = static_cast<LONGLONG>(static_cast<double>(QpcFrequency()) / hz);
            // Hot-plug and driver recovery may briefly make enumeration fail.
            // Retry without turning that transient fallback into a permanent
            // 60 Hz cache or querying a broken driver on every display frame.
            refreshRetryAt = read ? 0 : GetTickCount64() + 1000;
        }
        const LONGLONG period = refreshPeriod;
        const LONGLONG vblank = clock.LastVBlank();
        if (!vblank || now.QuadPart - vblank > 4 * period) return now.QuadPart + period;
        return vblank + std::max<LONGLONG>(1, (now.QuadPart - vblank + period - 1) / period) * period;
    }
    bool Resting(const Motion& m) const {
        const auto s = const_cast<Impl*>(this)->Springs();
        for (int i : {0, 1, 3, 4})
            if (std::abs(m.x[i] - s[i]->target) >= .05f || std::abs(m.v[i]) >= .05f) return false;
        return std::abs(m.x[2] - s[2]->target) < .02f&&std::abs(m.x[5]-s[5]->target)<.001f&&std::abs(m.v[5])<.005f;
    }
    void BuildTrajectory(LONGLONG start) {
        auto s = Springs();
        trajectory.clear();
        keyframes.clear();
        shapeFrames.clear();
        trajectoryStart = start;
        trajectorySpeed=display.animationSpeed;trajectoryBounce=display.bounce;
        Spring work[6];
        Motion m{};
        for (int i = 0; i < 6; ++i) { work[i] = *s[i]; m.x[i] = work[i].x; m.v[i] = work[i].v; trajectoryTargets[i] = work[i].target; }
        trajectory.push_back(m);
        sampled = m;
        SpringParameters parameters[6];
        for(int i=0;i<6;++i)parameters[i]=MotionParameters(i,display);
        for (int n = 0; n < 2000 && !Resting(m); ++n) {
            for (int i = 0; i < 6; ++i) work[i].Step(TrajectoryStepMs / 1000, parameters[i].stiffness, parameters[i].damping);
            work[2].x = std::clamp(work[2].x, 0.f, 1.f);
            for (int i = 0; i < 6; ++i) { m.x[i] = work[i].x; m.v[i] = work[i].v; }
            trajectory.push_back(m);
        }
    }
    double TrajectoryIndex(LONGLONG at) const {
        return static_cast<double>(at - trajectoryStart) * 1000.0 / static_cast<double>(QpcFrequency()) / TrajectoryStepMs;
    }
    void SampleTrajectory(LONGLONG at) {
        const double t = std::clamp(TrajectoryIndex(at), 0.0, static_cast<double>(trajectory.size() - 1));
        const auto index = static_cast<std::size_t>(t);
        const auto& a = trajectory[index];
        const auto& b = trajectory[std::min(index + 1, trajectory.size() - 1)];
        const float f = static_cast<float>(t - static_cast<double>(index));
        auto s = Springs();
        for (int i = 0; i < 6; ++i) {
            s[i]->x = sampled.x[i] = a.x[i] + (b.x[i] - a.x[i]) * f;
            s[i]->v = sampled.v[i] = a.v[i] + (b.v[i] - a.v[i]) * f;
        }
    }
    void Frame() {
        const LONGLONG shownAt = NextDisplayQpc();
        auto s = Springs();
        // Something snapped a spring since the last sample: start again from it.
        bool untouched = !trajectory.empty();
        for (int i = 0; i < 6 && untouched; ++i) untouched = s[i]->x == sampled.x[i] && s[i]->v == sampled.v[i];
        if (untouched) SampleTrajectory(shownAt);
        bool retarget = !untouched || trajectorySpeed!=display.animationSpeed || trajectoryBounce!=display.bounce;
        for (int i = 0; i < 6; ++i) retarget |= s[i]->target != trajectoryTargets[i];
        if (retarget) BuildTrajectory(shownAt);
        const bool done = TrajectoryIndex(shownAt) >= static_cast<double>(trajectory.size() - 1) &&
            !linkSheet.Transition(GetTickCount64());
        if (done) {
            StopClock();
            pageFade.Snap(1);
            width.Snap(width.target);
            height.Snap(height.target);
            presence.Snap(presence.target);
            tuck.Snap(tuck.target);
            shape.Snap(shape.target);
            if (presence.x <= 0) { Show(false); return; }
        }
        Place();
    }
    // A blink borrows the existing playback timer for just a quarter second.
    ULONGLONG blinkStart=0,lastBlink=GetTickCount64();
    bool faceMotion=true;
    bool FaceShown() const {
        return visible&&!suppressed&&!expanded&&!notice&&!copyFeedback&&!linkSheet.Active()&&
               display.compactTimeEnabled&&HasFace()&&!HasCompactWidgets()&&tuck.target<1&&!window_layer::balancedIdle;
    }
    void TickFace(){
        if(!faceMotion||!FaceShown())return;
        const auto now=GetTickCount64();
        if(now-lastBlink>=4600){
            lastBlink=blinkStart=now;
            Pulse();
        }
    }
    bool BarsShown() const {
        if(linkSheet.Active()||copyFeedback)return false;
        if(!expanded&&!notice&&SingleLine())
            return visible&&!suppressed&&tuck.target<1&&CompactPlaying()&&(CaptionPlayback()||faceMotion);
        if(!expanded&&!notice&&!HasCompactWidgets()&&!CaptionPlayback())
            return FaceShown()&&faceMotion&&(blinkStart||CompactPlaying());
        if (notice && notice->transient && notice->audioLevel)
            return visible && !suppressed && notice->presentationActive && tuck.target < 1 &&
                (!notice->audioPlaying || notice->audioPlaying());
        return visible && !suppressed && view.media.playing && !notice && tuck.target < 1 &&
               (!expanded ? CaptionPlayback() :
                page == IslandPage::Music && (!Workspace()||dynamic_island::HasExpandedWidget(display.expandedWidgets,dynamic_island::ExpandedWidget::Music)));
    }
    UINT pulseInterval=0;
    void Pulse() {
        if (!hwnd) return;
        if(!FaceShown()||!faceMotion)blinkStart=0;
        // Check approaching cues promptly without raising the idle or in-game frame rate.
        const bool nearCue=CompactCaption()&&lyricEnd>lyricNow&&lyricEnd-lyricNow<.16;
        const UINT interval=!BarsShown()?0u:notice&&notice->voiceCaption?30u:
            window_layer::balancedIdle?80u:(Rolling()||nearCue)?16u:(blinkStart||(lyricAnimatedInk&&CaptionSurface()))?32u:80u;
        if(interval==pulseInterval)return;
        pulseInterval=interval;
        if(interval)SetTimer(hwnd,BarsTimer,interval,nullptr);
        else KillTimer(hwnd,BarsTimer);
    }
    void Show(bool show) {
        if (!hwnd || visible == show) return;
        if(!show)StopClockFlip();
        visible = show;
        Pulse();
        if (!show) { DetachGlass(); ForgetAcrylicWindow(hwnd); window_layer::WantHidden(hwnd); ShowWindow(hwnd, SW_HIDE); return; }
        Place();
        if (AboveApplications())
            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        else {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            desktop_level::Place(hwnd, true);
        }
    }
    bool Place() {
        if (!hwnd || !canvas || !visible || suppressed || window_layer::Suppressed(hwnd)) return false;
        MONITORINFO info{sizeof(info)};
        if (!ReadMonitor(info)) return false;
        // Centre on the composed bitmap so every animation frame stays symmetric.
        const int center = info.rcWork.left + (info.rcWork.right - info.rcWork.left) / 2;
        // Tucked, the capsule slides up past the very top of the screen, leaving a
        // sliver that the pointer can reach to bring it back.
        const float mix=std::clamp(shape.x,0.f,1.f);
        const float floating=static_cast<float>(info.rcWork.top+Px(TopMargin));
        const float shown=floating+(static_cast<float>(info.rcMonitor.top)-floating)*mix;
        const int liveWidth = std::max(1, Px(std::clamp(width.x, 1.f, CanvasWidth)));
        const int liveHeight = std::max(1, Px(std::clamp(height.x, 1.f, CanvasHeight)));
        const float tucked = static_cast<float>(info.rcMonitor.top + Px(TuckedSliver) - liveHeight);
        POINT at{center - liveWidth / 2,
                 static_cast<LONG>(std::lround(shown + (tucked - shown) * std::clamp(tuck.x, 0.f, 1.2f)))};
        if (!Draw(&at)) return false;
        const auto opacity = static_cast<BYTE>(std::lround(std::clamp(presence.x, 0.f, 1.f) * 255));
        if (!surface.Upload(bitmap, static_cast<unsigned>(liveWidth), static_cast<unsigned>(liveHeight)) ||
            !surface.Compose(hwnd, at, {liveWidth, liveHeight}, {}, opacity)) return false;
        SubmitGlass();
        return true;
    }

    static float RadiusFor(float h) {
        const float e = std::clamp((h - CompactHeight) / (ExpandedHeight - CompactHeight), 0.f, 1.f);
        return std::min(h / 2, h / 2 + (30 - h / 2) * e);
    }
    float Radius() const { return RadiusFor(height.x); }
    // The glass's copy of the trajectory: where Place puts the capsule at each
    // sample, in DIP from the window's current origin (lensOverride 2 fixes
    // that origin when the timeline is handed over).
    bool BuildKeyframes() {
        MONITORINFO info{sizeof(info)};
        RECT window{};
        if (!ReadMonitor(info) || !GetWindowRect(hwnd, &window)) return false;
        const float px = static_cast<float>(CanvasDpi()) / 96, dipScale = static_cast<float>(dpi) / 96, scale = ScaleFactor();
        const float center = static_cast<float>(info.rcWork.left + (info.rcWork.right - info.rcWork.left) / 2);
        const float floating=static_cast<float>(info.rcWork.top+Px(TopMargin));
        keyframes.clear();
        keyframes.reserve(trajectory.size());
        shapeFrames.clear();shapeFrames.reserve(trajectory.size());
        for (const auto& m : trajectory) {
            const float mix=std::clamp(m.x[5],0.f,1.f);
            const float shown=floating+(static_cast<float>(info.rcMonitor.top)-floating)*mix;
            const float w = std::clamp(m.x[0], 1.f, CanvasWidth), h = std::clamp(m.x[1], 1.f, CanvasHeight);
            const float tucked = static_cast<float>(info.rcMonitor.top + Px(TuckedSliver)) - h * px;
            const float y = shown + (tucked - shown) * std::clamp(m.x[3], 0.f, 1.2f);
            LumeMaterialKeyframe k{};
            k.lensX = (center - w * px / 2 - static_cast<float>(window.left)) / dipScale;
            k.lensY = (y - static_cast<float>(window.top)) / dipScale;
            k.lensWidth = w * scale;
            k.lensHeight = h * scale;
            k.opacity = std::clamp(m.x[2], 0.f, 1.f);
            k.cornerRadius = RadiusFor(h) * scale;
            keyframes.push_back(k);
            shapeFrames.push_back(mix);
        }
        return true;
    }
    // Glass follows the capsule's live size, radius and fade.
    void SubmitGlass() {
        if (!Glass() || !visible || suppressed) { DetachGlass(); return; }
        const float scale = ScaleFactor();
        LumeMaterialParameters p{};
        p.size = sizeof(p);
        p.owner = hwnd;
        p.frosted = display.material == IslandMaterial::Frosted;
        p.opticalProfile = 5u; // One continuous capsule-to-attached outline.
        p.studioScope = lume::platform::windows::glass_scope::DynamicIsland;
        p.islandShape=std::clamp(shape.x,0.f,1.f);
        p.lightForeground = 1;
        p.reducedMotion = Animations() ? 0u : 1u;
        p.cornerRadius = Radius() * scale;
        p.opacityEnabled = 1;
        p.opacity = std::clamp(presence.x, 0.f, 1.f);
        // Frosted glass disables interaction input in the material worker. Keep
        // a stable sentinel so pointer motion over the island cannot turn into
        // a stream of identical visual material updates while it is expanding.
        if (p.frosted) { p.contactX = -.62f; p.contactY = -.85f; }
        else MaterialContact(hwnd, width.x * scale, height.x * scale, dpi, p.contactX, p.contactY);
        const bool timeline = animating && trajectory.size() > 1 && p.reducedMotion == 0 &&
            (!keyframes.empty() || BuildKeyframes());
        if (timeline) {
            // Radius, opacity and shape are sampled from the immutable timeline
            // by the glass worker. Keep the scalar sentinel stable so frosted
            // glass does not wake that worker once per UI frame for values it
            // deliberately ignores.
            p.islandShape = 0;
            // Repeated unchanged while the motion runs; the glass plays it.
            const auto& k = keyframes.front();
            p.lensOverride = 2;
            p.lensX = k.lensX; p.lensY = k.lensY; p.lensWidth = k.lensWidth; p.lensHeight = k.lensHeight;
            p.opacity = k.opacity;
            p.cornerRadius = k.cornerRadius;
            p.timeline = keyframes.data();
            p.timelineCount = static_cast<std::uint32_t>(keyframes.size());
            p.timelineStepMs = TrajectoryStepMs;
            p.timelineStart = trajectoryStart;
            p.islandShapeTimeline=shapeFrames.data();
        }
        if (timeline && p.frosted && lastGlass.owner == p.owner &&
            lastGlass.timeline == p.timeline && lastGlass.timelineCount == p.timelineCount &&
            lastGlass.timelineStepMs == p.timelineStepMs && lastGlass.timelineStart == p.timelineStart &&
            lastGlass.islandShapeTimeline == p.islandShapeTimeline) {
            return;
        }
        SubmitMaterial(glass, p, lastGlass);
    }
    void DetachGlass() {
        glass.Detach();
        lastGlass = {};
    }

    // --- Drawing -------------------------------------------------------------

    float Expansion() const {
        const float full=linkSheet.Active()?linkSheet.Height():notificationDetail?PageHeight:ToolPage()?ToolHeight:
            page==IslandPage::Radar?radar::Height:page==IslandPage::History?HistoryHeight:page==IslandPage::Reminder?ReminderHeight:
            Workspace()&&page==IslandPage::Music?WorkspaceSize().height:ExpandedHeight;
        const float base=CompactHeight+(compactLyricRow||closingLyricRow?CompactLyricHeight:0.f);
        return std::clamp((height.x-base)/(full-base),0.f,1.f);
    }
    float TrackInk()const{return .6f+.4f*Feedback(trackAt);}
    bool Art(const std::shared_ptr<const WidgetBitmap>& image,WidgetRect r,float alpha,float radius){
        if(!image)return false;
        const float t=Feedback(artAt),inset=r.width*.035f*(1-t);
        return canvas->ImageBitmap(image,{r.x+inset,r.y+inset,r.width-inset*2,r.height-inset*2},
            alpha*(.32f+.68f*t),radius);
    }
    void FadeImage(const std::shared_ptr<const WidgetBitmap>& image, WidgetRect r, float radius, float alpha) {
        if (alpha <= .01f) return;
        const bool transparentPane=Glass()||Acrylic();
        if (image) Art(image,r,alpha,radius);
        else if (transparentPane) canvas->Rounded(r, radius, 0xffffff, .16f*alpha);
        else canvas->Rounded(r, radius, 0x2c2c30, 1);
        if (!transparentPane && alpha < .99f) canvas->Rounded(r, radius, 0x000000, 1 - alpha);  // Background is black.
    }
    void Bars(float x, float bottom, float span, int count, float barWidth, float gap, float alpha) {
        const auto& media = view.media;
        const bool steady=!expanded&&SingleLine()&&!faceMotion;
        // Other players publish no spectrum: animate a gentle synthetic beat instead.
        const bool live = std::any_of(media.spectrum.begin(), media.spectrum.end(), [](float v) { return v > .01f; });
        const float time = static_cast<float>(GetTickCount64() % 100000) / 1000.f;
        for (int i = 0; i < count; ++i) {
            const auto index = static_cast<std::size_t>(i) * media.spectrum.size() / static_cast<std::size_t>(count);
            const float synthetic = .45f + .35f * std::sin(time * (6.1f + 1.7f * static_cast<float>(i)) + static_cast<float>(i) * 1.9f) *
                                               std::sin(time * 2.3f + static_cast<float>(i));
            float level = !media.playing||steady ? .2f : live ? std::clamp(media.spectrum[index] * 1.1f + media.energy * .15f, .15f, 1.f)
                                                      : std::clamp(synthetic, .18f, 1.f);
            const float bar = std::max(barWidth, span * level);
            canvas->Rounded({x + static_cast<float>(i) * (barWidth + gap), bottom - bar - (span - bar) / 2, barWidth, bar},
                            barWidth / 2, accent, alpha * (media.playing ? 1.f : .45f));
        }
    }
    // ---- lyrics ----
    // Words use absolute player timestamps. Only measured edges of the current
    // line are retained, never a borrowed pointer into an old playback frame.
    ULONGLONG mediaAt=0;
    std::wstring lyricText,lyricFrom,lyricNext;
    double lyricStart=0,lyricEnd=0,lyricNow=0;
    float lyricProgress=0,lyricFromProgress=0;
    ULONGLONG lyricChanged=0,liveSince=0,pausedAt=0,animationChecked=0;
    bool liveLine=false,lyricMotion=true,lyricAnimatedInk=false;
    struct Span {double start,end;float left,right;};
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
        lyricChanged=liveSince=pausedAt=0;
        lyricProgress=lyricFromProgress=0;
        lyricStart=lyricEnd=lyricNow=0;liveLine=false;
        measuredCues.reset();wordEdges.clear();measuredSize=0;lyricAnimatedInk=false;
    }
    double Position() const {
        const auto& media=view.media;
        double position=media.position;
        if(media.playing&&(media.positionKnown||(media.app.empty()&&media.duration>0)))
            position+=static_cast<double>(GetTickCount64()-mediaAt)/1000;
        return media.duration>0?std::min(position,media.duration):position;
    }
    static float Smooth(float t){
        t=std::clamp(t,0.f,1.f);
        return t*t*(3.f-2.f*t);
    }
    float RollDuration() const {
        const float duration=display.animationSpeed==IslandAnimationSpeed::Fast?375.f:
            display.animationSpeed==IslandAnimationSpeed::Slow?665.f:515.f;
        return CompactCaption()?duration*.35f:duration;
    }
    bool Rolling() const {
        return lyricChanged&&lyricMotion&&view.media.playing&&
            GetTickCount64()-lyricChanged<static_cast<ULONGLONG>(RollDuration());
    }
    // Closed-form damped step with zero initial velocity and a small settle.
    float LyricSpring(float t)const {
        if(t>=1.f)return 1.f;
        if(t<=0.f)return 0.f;
        const float decay=display.bounce==IslandBounce::Subtle?8.5f:display.bounce==IslandBounce::Bouncy?5.9f:7.1f;
        constexpr float frequency=7.1f;
        return 1.f-std::exp(-decay*t)*(std::cos(frequency*t)+(decay/frequency)*std::sin(frequency*t));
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
            if(begin<edge-.25f||end<begin){wordEdges.clear();return;}
            wordEdges.push_back({word.start,word.end,begin,end});
            edge=end;last=span.end;
        }
    }
    float SingingEdge()const{
        const auto it=std::upper_bound(wordEdges.begin(),wordEdges.end(),lyricNow,
            [](double t,const Span& span){return t<span.start;});
        if(it==wordEdges.begin())return 0;
        const auto& word=*(it-1);
        const auto part=lyricMotion?static_cast<float>(std::clamp((lyricNow-word.start)/(word.end-word.start),0.,1.)):1.f;
        return word.left+(word.right-word.left)*part;
    }
    void TrackLyric() {
        const auto now=GetTickCount64();
        if(!animationChecked||now-animationChecked>=500){lyricMotion=Animations();animationChecked=now;}
        const bool dragging=ShowScrub();
        const auto playhead=dragging?view.media.duration*scrubFraction:Position();
        lyricNow=playhead+std::clamp(view.media.lyricOffsetMs,-3000,3000)/1000.;
        const auto line=LineAt(playhead,dragging);
        const bool changed=std::wstring_view(lyricText)!=line.text||line.live!=liveLine||line.start!=lyricStart;
        if(changed){
            // Animate adjacent lines only. A seek, a hidden surface returning
            // after a gap, or an edited timing offset should snap to the cue.
            const bool adjacent=line.live||(line.start>=lyricStart&&lyricNow-line.start<.48&&
                (lyricNext.empty()||std::wstring_view(lyricNext)==line.text));
            const bool roll=!dragging&&!lyricText.empty()&&!line.text.empty()&&view.media.playing&&lyricMotion&&adjacent;
            if(roll)lyricFrom=std::move(lyricText);else lyricFrom.clear();
            lyricFromProgress=lyricProgress;lyricProgress=0;
            lyricText.assign(line.text);lyricStart=line.start;liveLine=line.live;
            lyricChanged=roll?now:0;
            liveSince=now;pausedAt=view.media.playing?0:now;
            lyricAnimatedInk=false;
        }
        const auto size=CaptionSize();
        const auto pixelDpi=CompactCaption()?CanvasDpi():0u;
        const bool reflow=changed||measuredSize!=size||measuredWeight!=CaptionWeight()||pixelLyric.dpi!=pixelDpi;
        if(reflow)pixelLyric.Prepare(lyricText,size,pixelDpi);
        if(reflow||measuredCues.lock()!=view.media.lyrics)MeasureWords(line,size);
        if(std::wstring_view(lyricNext)!=line.next)lyricNext.assign(line.next);
        lyricEnd=line.end;
        if(!Rolling()&&lyricChanged){lyricChanged=0;lyricFrom.clear();}
        if(!line.live){
            const double length=std::max(.2,lyricEnd-lyricStart);
            const double hold=std::min(.38,length*.12);
            lyricProgress=Smooth(static_cast<float>((lyricNow-lyricStart-hold)/(length-2*hold)));
        }
        Pulse();
    }
    bool ShowLyric() {
        if(!dynamic_island::HasLyrics(view.media))return false;
        TrackLyric();return !lyricText.empty();
    }
    // All passes draw the same shaped line. The clipping edge moves, so
    // punctuation, ligatures and CJK text don't shift under the highlight.
    void CueLine(const std::wstring& text,WidgetRect area,float size,std::uint32_t rgb,float alpha,
                 float progress,bool current=false,bool following=false){
        if(text.empty()||alpha<=.01f||area.width<1)return;
        const auto weight=following?WidgetTextWeight::Medium:CaptionWeight();
        const bool compact=current&&CompactCaption();
        const bool pixel=compact&&pixelLyric.ink;
        const float textWidth=pixel?pixelLyric.width:canvas->MeasureText(text,size,weight);
        const bool timed=current&&!wordEdges.empty();
        // A line-only cue has no word timings. Show its elapsed fraction on
        // the compact strip without manufacturing timestamps for the player.
        const bool sweep=compact&&!timed&&!liveLine&&lyricMotion&&lyricEnd>lyricStart;
        const float edge=timed?SingingEdge():sweep?
            textWidth*static_cast<float>(std::clamp((lyricNow-lyricStart)/(lyricEnd-lyricStart),0.,1.)):0.f;
        const float travel=std::max(0.f,textWidth-area.width+1.f);
        if(current&&travel>0){
            if(liveLine){
                const auto elapsed=(pausedAt?pausedAt:GetTickCount64())-liveSince;
                const float seconds=compact?std::clamp(travel/90.f,1.1f,3.7f):std::clamp(travel/41.f,1.35f,10.f);
                progress=Smooth((static_cast<float>(elapsed)*.001f-(compact?.24f:.55f))/seconds);
            }else if(timed||sweep){
                // Keep the sung portion in the centre; make the start and
                // end rest against the visible margins instead of overshooting.
                progress=std::clamp((edge-area.width*.52f)/travel,0.f,1.f);
            }
            if(!lyricMotion){
                const float stride=area.width*.87f;
                progress=std::min(1.f,std::floor((timed?edge:progress*textWidth)/stride)*stride/travel);
            }
            lyricProgress=progress;
        }
        if(current){
            const bool moving=lyricMotion&&view.media.playing&&
                ((timed&&lyricNow>=wordEdges.front().start&&lyricNow<wordEdges.back().end)||
                 (sweep&&lyricNow<lyricEnd)||
                 (travel>0&&progress>0.f&&progress<1.f));
            if(moving!=lyricAnimatedInk){lyricAnimatedInk=moving;Pulse();}
        }
        const bool centered=!expanded||Workspace();
        const float origin=area.x+(travel>0?-progress*travel:centered?(area.width-textWidth)/2:0.f);
        const WidgetRect draw{origin,area.y,textWidth+2,area.height};
        alpha*=TrackInk();
        const auto sung=compact?IslandPixelLyric::Sung:rgb;
        const float dim=compact?.57f:.51f;
        const auto paint=[&](float opacity,std::uint32_t color){
            if(pixel&&pixelLyric.Draw(*canvas,draw,color,alpha*opacity))return;
            canvas->Text(text,draw,size,color,alpha*opacity,weight,WidgetTextAlign::Left);
        };
        if(!timed&&!sweep){paint(1,rgb);return;}
        if(edge>=textWidth-.1f){paint(1,sung);return;}
        if(edge<=0.f){paint(dim,rgb);return;}
        // Four narrow, non-overlapping bands soften the moving leading edge
        // on Direct2D without a blur texture, gradient surface or glyph loop.
        const float cursor=origin+edge;
        const float feather=lyricMotion?std::min(size*.24f,edge):0.f;
        const auto band=[&](float from,float to,float opacity,std::uint32_t color){
            from=std::max(area.x,from);to=std::min(area.x+area.width,to);
            if(to<=from)return;
            if(canvas->PushClip({from,area.y,to-from,area.height})){paint(opacity,color);canvas->PopClip();}
        };
        band(area.x,cursor-feather,1.f,sung);
        if(feather>0){
            band(cursor-feather,cursor,.91f,sung);
            band(cursor,cursor+feather,.70f,rgb);
        }
        band(cursor+feather,area.x+area.width,dim,rgb);
    }
    void Lyric(WidgetRect area,float size,std::uint32_t rgb,float alpha,const WidgetRect* next=nullptr){
        if(area.width<1.f)return;
        const float t=Rolling()?std::clamp(static_cast<float>(GetTickCount64()-lyricChanged)/RollDuration(),0.f,1.f):1.f;
        const float enter=LyricSpring(t/.88f),leave=EaseOut(t/.72f);
        const float follow=LyricSpring((t-.115f)/.885f);
        const float rise=area.height+3;
        const float bottom=next?next->y+next->height:area.y+area.height;
        // The caption-only card has a little extra headroom. Fade the old
        // line before its last few pixels could form a hard clipped edge.
        const float bleed=expanded&&dynamic_island::CaptionOnly(view.media)?7.f:1.f;
        if(canvas->PushClip({area.x,area.y-bleed,area.width,bottom-area.y+2*bleed})){
            // Keep the compact caption legible on the very first frame, without ghosting the old line.
            const bool compact=CompactCaption();
            if(!compact&&leave<1)CueLine(lyricFrom,{area.x,area.y-rise*.8f*leave,area.width,area.height},size,rgb,
                              alpha*(1-Smooth(t/.265f)),lyricFromProgress);
            // Keep the new cue fully inside its lane from the first frame.
            // Ease the outgoing line upward just before a contiguous change.
            const float from=compact?std::min(5.f,(area.height-size)*.42f):next?next->y-area.y:rise;
            const float lift=compact&&lyricMotion&&view.media.playing&&!liveLine&&!lyricNext.empty()&&
                lyricEnd>lyricNow&&lyricEnd-lyricNow<.12&&LineAt(Position()+.12).start>lyricStart?
                Smooth(static_cast<float>(1.-(lyricEnd-lyricNow)/.12)):0.f;
            const float y=compact?from*(1-Smooth(t))-.6f*from*lift:from*(1-enter);
            const float onset=compact?1.f:next?.48f:0.f;
            CueLine(lyricText,{area.x,area.y+y,area.width,area.height},size,rgb,
                alpha*(onset+(1-onset)*Smooth(t/.49f)),lyricProgress,true);
            if(next)CueLine(lyricNext,{next->x,next->y+(next->height+3)*(1-follow),next->width,next->height},
                size*.89f,rgb,alpha*.48f*Smooth((t-.115f)/.57f),0,false,true);
            canvas->PopClip();
        }
    }
    void PlayerBadge(WidgetRect r,float alpha){
        if(Art(cover,r,alpha,r.width*.22f))return;
        if(Art(playerIcon.Image(),r,alpha,0))return;
        const float mx=r.x+r.width*.5f,my=r.y+r.height*.5f;
        canvas->AnnularSector(mx,my,0,r.width*.48f,0,360,0xffffff,.12f*alpha);
        canvas->Line(mx+1,my-5,mx+1,my+3,0xffffff,.9f*alpha,1.4f);
        canvas->Line(mx+1,my-5,mx+5,my-4,0xffffff,.9f*alpha,1.6f);
        canvas->AnnularSector(mx-1,my+3,0,2.35f,0,360,0xffffff,.9f*alpha);
    }
    void CompactTitle(WidgetRect area,float alpha,bool includeArtist=true){
        const auto& media=view.media;
        if(area.width<8||media.title.empty())return;
        const auto value=!includeArtist||media.artist.empty()||media.artist==media.title?media.title:media.title+L" · "+media.artist;
        const auto fit=FitWeightedText(*canvas,value,area.width,12,WidgetTextWeight::Medium);
        canvas->Text(fit,area,12,0xffffff,.95f*alpha*TrackInk(),WidgetTextWeight::Medium,WidgetTextAlign::Center);
    }
    void CompactFace(float cx,float cy,float alpha) {
        const auto now=GetTickCount64();
        const bool dancing=faceMotion&&CompactPlaying()&&!window_layer::balancedIdle;
        const float phase=static_cast<float>(now%800)*(6.2831853f/800.f);
        const float wave=dancing?std::sin(phase):0.f;
        const float bob=dancing?std::sin(2.f*phase):0.f;
        const float elapsed=static_cast<float>(now-blinkStart);
        const float blink=faceMotion&&blinkStart?std::clamp(1.5f-std::abs(elapsed-120.f)/60.f,0.f,1.f):0.f;
        cx+=wave*2.f;
        cy+=bob*1.15f;
        const auto face=display.face;
        constexpr auto white=0xf2f4ffu, pink=0xffa3bdu;
        for(const float side:{-1.f,1.f}) {
            const float x=cx+side*15.f, y=cy-1.6f+side*wave*.9f;
            const float open=1.f-blink;
            if(face==IslandFace::Sleep){
                canvas->Rounded({x-5,y+1,10,2.f+blink},1,0xcfc6ff,alpha);
            }else if(face==IslandFace::Wink&&side>0){
                canvas->Line(x+4,y-3,x-4,y,white,alpha,2.2f);
                canvas->Line(x-4,y,x+4,y+3,white,alpha,2.2f);
            }else if(face==IslandFace::Star&&open>.15f){
                const float a=6.7f+.7f*bob,b=a*open;
                canvas->Polygon({x,y-b,x+2,y-2*open,x+a,y,x+2,y+2*open,x,y+b,x-2,y+2*open,
                                 x-a,y,x-2,y-2*open},0xffd887,alpha,.8f);
            }else if(face==IslandFace::Heart&&open>.15f){
                for(float sign:{-1.f,1.f})
                    canvas->Ellipse({x+sign*2.7f-3.7f,y-5.f*open,7.4f,7.4f*open},pink,alpha);
                canvas->Polygon({x-6.05f,y+.15f*open,x,y-2.f*open,x+6.05f,y+.15f*open,x,y+6.1f*open},pink,alpha,.5f);
            }else{
                const float eyeHeight=2.f+9.f*open;
                canvas->Rounded({x-3.f,y-eyeHeight*.5f,6.f,eyeHeight},3.f,white,alpha);
            }
            if(face==IslandFace::Cat){
                const float outer=cx+side*25.f;
                canvas->Polygon({outer-side*7,y-4,outer-side,y-10+blink*2,outer,y-2},0xffd0df,alpha,1.f);
                for(float k:{0.f,3.f})canvas->Line(outer-side*4,y+4+k,outer+side*2,y+3+1.6f*k,pink,alpha,1.3f);
                canvas->AnnularSector(cx+side*3.2f,cy+1,2.4f,4.1f,90,180,white,alpha);
            }else if(face!=IslandFace::Heart&&face!=IslandFace::Sleep){
                for(const float offset:{22.f,25.f})
                    canvas->Rounded({cx+side*offset-1.f,y+4.4f,2.f,3.4f},1.f,pink,.88f*alpha);
            }
        }
        if(face==IslandFace::Sleep){
            canvas->Ellipse({cx-2.f,cy+2.f,4.f,4.f+2.f*blink},0xe6e1ff,alpha);
            canvas->Text(L"z",{cx+19,cy-14+blink*2,11,13},10,0xcfc6ff,alpha,true,WidgetTextAlign::Center);
        }else if(face!=IslandFace::Cat){
            canvas->AnnularSector(cx,cy,4.1f,6.f,118.f-6.f*bob,124.f+12.f*bob,white,alpha);
        }
    }
    void CompactStatus(float right,float cy,float h,float alpha) {
        const auto& time=compactData.time;
        const auto font=display.timeFont;
        const float cx=right-(font==IslandTimeFont::Default?79.f:font==IslandTimeFont::Serif?80.f:83.f);
        constexpr float turn=6.2831853f;
        canvas->AnnularSector(cx,cy,6.3f,7.85f,0,360,0xd4d0ff,alpha);
        const auto hand=[&](float angle,float length){
            canvas->Line(cx,cy,cx+length*std::sin(angle),cy-length*std::cos(angle),0xf5f4ff,alpha,1.5f);
        };
        hand((time.wHour%12+time.wMinute/60.f)*turn/12.f,3.3f);
        hand(time.wMinute*turn/60.f,5.f);
        canvas->Ellipse({cx-1,cy-1,2,2},0xf5f4ff,alpha);

        // The two graphic clock faces use the same 200:144 design space as the expanded clock.
        if(font==IslandTimeFont::Digital||font==IslandTimeFont::Pixel){
            const WidgetRect card{right-72,cy-26,72,52};
            DrawIslandClockCard(*canvas,card,time,view.english,
                font==IslandTimeFont::Digital?IslandClockStyle::Digital:IslandClockStyle::Pixel,alpha);
            return;
        }
        wchar_t stamp[9]{};
        swprintf_s(stamp,L"%02u:%02u:%02u",time.wHour,time.wMinute,time.wSecond);
        const WidgetRect box{right-72,0,72,h};
        constexpr auto center=WidgetTextAlign::Center;
        if(font==IslandTimeFont::Serif)
            canvas->SerifText(stamp,box,17,0xffffff,alpha,WidgetTextWeight::Bold,center);
        else if(font==IslandTimeFont::Mono)
            canvas->TypefaceText(stamp,box,15.5f,0xffffff,alpha,WidgetTextWeight::Bold,center,WidgetTypeface::Mono);
        else if(font==IslandTimeFont::Rounded)
            canvas->TypefaceText(stamp,box,14.5f,0xffffff,alpha,WidgetTextWeight::Bold,center,WidgetTypeface::Rounded);
        else canvas->Text(stamp,box,15,0xffffff,alpha,WidgetTextWeight::Semibold,center);
    }
    void Compact(float w, float h, float alpha) {
        if(alpha<=.01f)return;
        if(HasCompactWidgets()&&CompactWidgetsFit(w)){
            alpha*=.35f+.65f*Feedback(styleAt);
            const float inset=12+dynamic_island::IslandShoulder(h)*std::clamp(shape.x,0.f,1.f);
            DrawCompact(*canvas,display.leftWidget,{inset,1,98,h-2},compactData,weather,performanceSample,view.english,alpha);
            DrawCompact(*canvas,display.rightWidget,{w-inset-98,1,98,h-2},compactData,weather,performanceSample,view.english,alpha,true);
            if(MediaLane()){
                const float left=inset+(display.leftWidget!=dynamic_island::CompactWidget::None?108.f:0.f);
                const float side=std::min(22.f,h-10);
                PlayerBadge({left,(h-side)/2,side,side},alpha);
                const WidgetRect lane{left+side+6,(h-24)/2,w-inset*2-WidgetReserve()-side-6,24};
                if(ShowLyric())Lyric(lane,CaptionSize(),0xffffff,.97f*alpha);
                else CompactTitle(lane,alpha);
            }
            return;
        }
        const float clockInk=ClockMix();
        const float media=MediaMix();
        const float single=media*(ShowingRow()?1-clockInk:Smooth(1-2*clockInk));
        if(clockInk<=0&&single<=0)return;
        const float inset=dynamic_island::IslandShoulder(h)*std::clamp(shape.x,0.f,1.f);
        const float header=std::min(h,CompactHeight+
            std::clamp(h-CompactHeight-(ShowingRow()?CompactLyricHeight:0.f),0.f,HoverGrowHeight));
        const float fade=ShowingRow()?Smooth((h-header-17.f)/(CompactLyricHeight-17.f)):0.f;
        const float left=inset+66.f, end=w-inset-18.f;
        const bool face=HasFace(), time=HasTime();
        const float style=Feedback(styleAt);
        // Position one shared lane first. Reveal the header only once the
        // moving lyric clears the face and clock, including on a reversal.
        const bool morph=single>0&&ShowingRow();
        const float mix=morph?std::clamp((h-36.f)/(CompactHeight+CompactLyricHeight-36.f),0.f,1.f):
            single>0?0.f:1.f;
        const auto blend=[mix](float a,float b){return a+(b-a)*mix;};
        const float y=blend((h-24.f)*.5f,face||time?header-2.f:(h-26.f)*.5f);
        const float center=w*.5f+(left+end-w)*.5f*(morph?mix:fade);
        const float topHeight=header+3.f*fade+4.f*(1-style)-(morph?6.f*(1-mix):0.f);
        const float room=morph?Smooth((y-topHeight*.5f-8.5f)/5.f):
            !ShowingRow()&&media>0?Smooth(2*clockInk-1):1.f;
        // When the idle pill shrinks, fade the pair before its ends would clip.
        const float fits=face&&time?Smooth((w-156.f)/40.f):time?Smooth((w-96.f)/32.f):face?Smooth((w-68.f)/32.f):1.f;
        const float headerAlpha=alpha*(.35f+.65f*style)*clockInk*room*fits;
        if(!face&&!time&&fade<1&&clockInk>0)
            canvas->Rounded({center-12.f,(h-3.f)*.5f,24.f,3.f},1.5f,0xf1f2ff,.48f*headerAlpha*(1-fade));
        if(headerAlpha>.01f&&face)CompactFace(center-(time?CompactStatusWidth*.5f:0.f),topHeight*.5f,headerAlpha);
        if(headerAlpha>.01f&&time){
            const float headerWidth=std::min(w,CompactWidth+
                std::clamp(w-(ShowingRow()?CompactLyricWidth:CompactWidth),0.f,HoverGrowWidth));
            CompactStatus(center+(face?headerWidth*.5f-inset-7.f:46.f),topHeight*.5f,topHeight,headerAlpha);
        }
        const float ink=alpha*(morph?media:clockInk*fade+single);
        if(ink>.01f&&HasMedia()){
            const float badge=std::clamp(h-12.f,16.f,26.f);
            const float side=blend(badge,44.f);
            PlayerBadge({inset+blend(8.f,12.f),(h-side)*.5f,side,side},ink);
            constexpr float bars=4*3.f+3*2.5f;
            if(single>.01f){
                const float x=w-inset-bars-10.f;
                const float attached=std::clamp(shape.x,0.f,1.f);
                if(attached<.99f)Bars(x,(h+badge)*.5f,badge*.82f,4,3,2.5f,alpha*single*(1-attached));
                if(attached>.01f)Bars(x,h*.5f+8.f,16,5,2.5f,1.75f,alpha*single*attached);
            }
            const float x=blend(inset+badge+16.f,left);
            const float right=blend(w-inset-bars-18.f,end);
            if(right<=x)return;
            const bool lyric=ShowLyric();
            if(lastCaption!=lyric){
                lastCaption=lyric;
                captionAt=single>0?StartFeedback(.13):-1;
            }
            const float appear=Smooth(Progress(captionAt,FeedbackSeconds(.13)));
            const WidgetRect lane{x,y+3.f*(1-appear),right-x,blend(24.f,26.f)};
            const float textAlpha=ink*(.15f+.85f*appear);
            if(lyric)Lyric(lane,CaptionSize(),IslandPixelLyric::Ink,.96f*textAlpha);
            else CompactTitle(lane,blend(1.f,.8f)*textAlpha,false);
        }
    }
    void Control(int id, float cx, float cy, float alpha) {
        // On glass a dark grey disc read as a black hole: lighten it like the
        // other hover highlights; on the black capsule it stays a soft grey.
        const float hot=highlight(id);
        if(hot>0){
            const bool pane=Glass()||Acrylic();
            canvas->Rounded({cx-20,cy-18,40,36},18,pane?0xffffff:0x2c2c2e,(pane?.14f:1.f)*alpha*hot);
        }
        if(id==2){
            const float t=Feedback(playAt),pause=view.media.playing?t:1-t;
            if(pause>0){
                canvas->Rounded({cx-7,cy-10,5,20},2,0xffffff,alpha*pause);
                canvas->Rounded({cx+2,cy-10,5,20},2,0xffffff,alpha*pause);
            }
            if(pause<1)Triangle(*canvas,cx+1,cy,18,22,false,alpha*(1-pause));
            return;
        }
        const bool left = id == 1;
        Triangle(*canvas,cx+(left?1.f:-1.f),cy,13,15,left,alpha);
        canvas->Rounded({cx+(left?-8.f:6.f),cy-7.5f,2,15},1,0xffffff,alpha);
    }
    void CaptionCard(WidgetRect card,float alpha) {
        const auto& media=view.media;
        const float left=card.x+12,inner=card.width-24;
        const auto title=media.title.empty()?(view.english?L"Now playing":L"正在播放"):media.title;
        const auto& image=cover?cover:playerIcon.Image();
        const float cy=card.y+card.height*.5f;
        if(ShowLyric()){
            const float prefix=image?23.f:0.f;
            const auto fit=FitWeightedText(*canvas,title,inner-prefix,12,WidgetTextWeight::Medium);
            const float titleWidth=canvas->MeasureText(fit,12,WidgetTextWeight::Medium);
            const float origin=left+(inner-prefix-titleWidth)/2;
            if(image)FadeImage(image,{origin,card.y+9,18,18},4,alpha);
            canvas->Text(fit,{origin+prefix,card.y+8,titleWidth+2,20},12,0xffffff,.72f*alpha,WidgetTextWeight::Medium);
            const float y=cy-(lyricNext.empty()?12.f:23.f);
            const WidgetRect below{left,y+27,inner,22};
            Lyric({left,y,inner,25},CaptionSize(),accent,alpha,lyricNext.empty()?nullptr:&below);
        }else{
            const float mid=left+inner*.5f;
            if(image)FadeImage(image,{mid-17,cy-51,34,34},7,alpha);
            else PlayerBadge({mid-14,cy-46,28,28},alpha);
            canvas->Text(FitWeightedText(*canvas,title,inner,16,WidgetTextWeight::Semibold),{left,cy-10,inner,23},
                        16,0xffffff,.98f*alpha,WidgetTextWeight::Semibold,WidgetTextAlign::Center);
            canvas->Text(FitWeightedText(*canvas,media.artist,inner,12,WidgetTextWeight::Medium),{left,cy+15,inner,18},
                        12,0xffffff,.68f*alpha,WidgetTextWeight::Medium,WidgetTextAlign::Center);
        }
        Bars(card.x+card.width*.5f-11,card.y+card.height-11,15,5,2.8f,2,alpha*.85f);
    }
#include "platform/windows/dynamic_island/music_page.inl"
    void Navigation(float w,float alpha) {
        if(alpha<=.01f)return;
        auto& c=*canvas;
        if(page==IslandPage::History){
            const float span=92.f+(tools->clipboardEnabled?28.f:0.f)+(tools->stashEnabled?28.f:0.f);
            c.Rounded({12,4,span,28},8,0xffffff,.065f*alpha);
        }
        const float offset=page==IslandPage::History?4.f:0.f;
        c.Offset(0,offset);
        const auto tint=[&](int id,float center){
            if(highlight(id)>0)c.Rounded({center-12,2,24,23},7,0xffffff,.1f*alpha*highlight(id));
        };
        tint(150,26);
        c.ImageResource(IslandMarkResource,{18,6,16,16});
        float next=46,active=26;
        if(tools->clipboardEnabled){
            tint(151,next+8);
            c.ImageResource(page==IslandPage::Clipboard?6210:6211,{next,6,16,16});
            if(page==IslandPage::Clipboard)active=next+8;
            next+=28;
        }
        if(tools->stashEnabled){
            tint(152,next+8);
            c.ImageResource(page==IslandPage::Files?6212:6213,{next,6,16,16});
            if(page==IslandPage::Files)active=next+8;
            next+=28;
        }
        if (history) {
            const float cx = next + 8;
            const float opacity = (page==IslandPage::History?1.f:.48f+.52f*highlight(HistoryTabHit)) * alpha;
            if(page==IslandPage::History)c.Rounded({cx-13,2,26,24},6,0xffffff,.14f*alpha);
            notice_columns::Bell(c,cx,opacity,inbox.HasUnread(*history));
            if (page == IslandPage::History) active = cx;
            next+=28;
        }
        const bool selected=page==IslandPage::Radar;
        radar::Icon(c,next+8,14,(selected?1.f:.55f+.45f*highlight(radar::Tab))*alpha,selected);
        if(selected)active=next+8;
        navigationX=active+(navigationFrom-active)*(1-std::clamp(pageFade.x,0.f,1.f));
        if(page!=IslandPage::History)c.Rounded({navigationX-3,26,6,1},.5f,0xffffff,.65f*alpha);
        c.Offset(0,0);
        if(page==IslandPage::Music&&!Workspace())MusicHeader(w,alpha);
        if(page==IslandPage::History&&history&&w>=454){
            inbox.Filters(c,w-32,4,alpha,highlight,view.english);
            c.Offset(-5,4);SettingsGear(w,alpha);c.Offset(0,0);
            if(w>=620&&!view.time.empty())
                c.Text(view.time,{w/2-53,8,106,20},11.5f,0xffffff,.58f*alpha,
                       WidgetTextWeight::Normal,WidgetTextAlign::Center);
        }
    }
    std::size_t FileColumns(float w) const {return static_cast<std::size_t>(std::max(1.f,std::floor((w-36)/68))); }
    std::vector<std::string> ToolIds(bool clipboard) const {
        std::vector<std::string> ids;
        if(clipboard)for(const auto& entry:tools->history)ids.push_back(std::to_string(entry->id));
        else for(const auto& path:tools->files)ids.push_back(text::Utf8(path));
        return ids;
    }
    organizer::Collection ToolCollection(bool clipboard) const {
        organizer::Collection collection;collection.id=clipboard?"island-clipboard":"island-files";
        collection.layout=clipboard?organizer::Layout::List:organizer::Layout::Icons;
        for(const auto& id:ToolIds(clipboard)){organizer::Item item;item.id=id;collection.items.push_back(std::move(item));}
        return collection;
    }
    OrganizerLayout ToolLayout(const organizer::Collection& collection,float w,float h,bool usePreview) const {
        OrganizerLayout layout;layout.viewport={14,35,w-28,h-65};
        const bool clipboard=collection.layout==organizer::Layout::List;
        const auto shown=clipboard?5:FileColumns(w),offset=clipboard?clipboardOffset:fileOffset;
        const auto& order=toolInteraction.Preview();
        const float cell=(w-36)/static_cast<float>(shown);
        for(std::size_t slot=0;slot<shown&&offset+slot<collection.items.size();++slot){
            auto index=offset+slot;
            if(usePreview&&order.size()==collection.items.size()){
                const auto found=std::find_if(collection.items.begin(),collection.items.end(),[&](const auto& item){return item.id==order[index];});
                if(found==collection.items.end())continue;
                index=static_cast<std::size_t>(found-collection.items.begin());
            }
            layout.cells.push_back({index,clipboard?WidgetRect{14,35+static_cast<float>(slot)*24,w-30,22}:
                WidgetRect{18+static_cast<float>(slot)*cell,35,cell-4,94}});
        }
        return layout;
    }
    OrganizerPoint ToolPoint(LPARAM l) const {
        const float scale=96.f/static_cast<float>(CanvasDpi());
        return {GET_X_LPARAM(l)*scale-viewSlide,GET_Y_LPARAM(l)*scale};
    }
    void CancelToolDrag() {
        if(!toolInteraction.Dragging())return;
        toolInteraction.EndDrag();toolInteraction.Clear();toolPointer.reset();toolPrimary.clear();toolDragOrigin.clear();
        pressed=-1;hoverHit=-1;
        if(hwnd&&GetCapture()==hwnd)ReleaseCapture();
    }
    bool BeginToolDrag(LPARAM l) {
        const bool clipboard=page==IslandPage::Clipboard;
        const int first=clipboard?ClipboardItemFirst:3100;
        if(!ToolPage()||pressed<first||pressed>=first+static_cast<int>(clipboard?tools->history.size():tools->files.size()))return false;
        const auto found=std::find_if(toolHits.begin(),toolHits.end(),[&](const auto& hit){return hit.action==pressed;});
        if(found==toolHits.end())return false;
        toolDragOrigin=ToolIds(clipboard);toolPrimary=toolDragOrigin[static_cast<std::size_t>(pressed-first)];
        toolInteraction.Clear();
        if(!toolInteraction.BeginDrag(toolDragOrigin,toolPrimary))return false;
        toolDragPage=page;toolPointer=ToolPoint(l);
        const auto start=ToolPoint(MAKELPARAM(pressPoint.x,pressPoint.y));
        toolDragOffset={start.x-found->rect.x+viewSlide,start.y-found->rect.y};
        copiedHit=-1;KillTimer(hwnd,CopyFeedbackTimer);KillTimer(hwnd,CollapseTimer);toolScrollAt=Seconds();
        return true;
    }
    void PreviewToolDrag() {
        if(!toolInteraction.Dragging()||!toolPointer)return;
        const bool clipboard=toolDragPage==IslandPage::Clipboard;
        if(page!=toolDragPage||ToolIds(clipboard)!=toolDragOrigin){CancelToolDrag();return;}
        const auto collection=ToolCollection(clipboard);
        const auto layout=ToolLayout(collection,width.x,height.x,false);
        const auto point=*toolPointer;
        if(!Inside(layout.viewport,point.x,point.y))return;
        std::vector<OrganizerCell> targets;
        for(const auto& cell:layout.cells){
            if(collection.items[cell.index].id==toolPrimary){
                if(Inside(cell.bounds,point.x,point.y))return;
            }else targets.push_back(cell);
        }
        std::size_t slot=targets.size();float closest=1e30f;
        for(std::size_t i=0;i<targets.size();++i){
            const auto r=targets[i].bounds;
            const float dx=point.x-r.x-r.width/2,dy=point.y-r.y-r.height/2;
            const float distance=dx*dx+dy*dy;
            if(distance<closest){closest=distance;slot=i;}
        }
        if(!targets.empty()){
            const auto last=targets.back().bounds;
            if(clipboard?point.y>=last.y+last.height:point.x>=last.x+last.width)slot=targets.size();
        }
        // With a scrolled viewport, its last visible item is followed by the
        // next hidden item, rather than by the end of the whole collection.
        std::optional<std::string> before;
        if(slot<targets.size())before=collection.items[targets[slot].index].id;
        else if(!layout.cells.empty()){
            const auto next=layout.cells.back().index+1;
            if(next<collection.items.size())before=collection.items[next].id;
        }
        toolInteraction.MoveBefore(before);
    }
    int ToolScrollDirection() const {
        if(!toolInteraction.Dragging()||!toolPointer||page!=toolDragPage)return 0;
        const bool clipboard=page==IslandPage::Clipboard;
        const auto count=clipboard?tools->history.size():tools->files.size(),shown=clipboard?5:FileColumns(width.x);
        const auto offset=clipboard?clipboardOffset:fileOffset;
        const auto p=*toolPointer;
        if(clipboard){
            if(p.x<14||p.x>width.x-14)return 0;
            if(p.y>=30&&p.y<47&&offset)return -1;
            if(p.y>143&&p.y<height.x-27&&offset+shown<count)return 1;
        }else if(p.y>=35&&p.y<129){
            if(p.x>=0&&p.x<32&&offset)return -1;
            if(p.x>width.x-32&&p.x<width.x&&offset+shown<count)return 1;
        }
        return 0;
    }
    void EndToolDrag(bool commit) {
        if(!toolInteraction.Dragging())return;
        const bool clipboard=toolDragPage==IslandPage::Clipboard;
        const auto ids=ToolIds(clipboard),order=toolInteraction.Preview();
        const bool changed=commit&&ids==toolDragOrigin&&ids!=order&&order.size()==ids.size();
        if(changed){
            if(clipboard){const auto original=tools->history;
                for(std::size_t i=0;i<order.size();++i)tools->history[i]=original[static_cast<std::size_t>(std::find(ids.begin(),ids.end(),order[i])-ids.begin())];
            }else{const auto original=tools->files;
                for(std::size_t i=0;i<order.size();++i)tools->files[i]=original[static_cast<std::size_t>(std::find(ids.begin(),ids.end(),order[i])-ids.begin())];
            }
        }
        CancelToolDrag();
        if(changed)NotifyTools();
        Activity();if(hwnd)Place();
    }
    void DragStagedOutside() {
        const auto ids=ToolIds(false);
        const auto found=std::find(ids.begin(),ids.end(),toolPrimary);
        if(found==ids.end()){EndToolDrag(false);return;}
        const auto path=tools->files[static_cast<std::size_t>(found-ids.begin())];
        EndToolDrag(false);
        draggingFile=true;KillTimer(hwnd,CollapseTimer);
        const auto effect=DragPathsOutWithEffect(hwnd,{path},DROPEFFECT_COPY|DROPEFFECT_MOVE|DROPEFFECT_LINK);
        draggingFile=false;
        if((effect&DROPEFFECT_MOVE)||GetFileAttributesW(path.c_str())==INVALID_FILE_ATTRIBUTES){
            const auto held=std::find(tools->files.begin(),tools->files.end(),path);
            if(held!=tools->files.end())RemoveStaged(static_cast<std::size_t>(held-tools->files.begin()));
        }
        if(hwnd){Hover(false);Activity();Animate();}
    }
    void DrawToolDelete(WidgetRect r,int hit,float alpha) {
        auto& c=*canvas;const float hot=highlight(hit);
        if(hot>0)c.Rounded(r,5,0xffffff,.085f*alpha*hot);
        const float cx=r.x+r.width/2,cy=r.y+r.height/2,ink=(.38f+.54f*hot)*alpha;
        c.Line(cx-5,cy-3,cx+5,cy-3,0xffffff,ink,1.1f);
        c.Line(cx-2,cy-5,cx+2,cy-5,0xffffff,ink,1.1f);
        c.Line(cx-4,cy-1,cx-3.2f,cy+5,0xffffff,ink,1.1f);
        c.Line(cx+4,cy-1,cx+3.2f,cy+5,0xffffff,ink,1.1f);
        c.Line(cx-3.2f,cy+5,cx+3.2f,cy+5,0xffffff,ink,1.1f);
        c.Line(cx-1.3f,cy-1,cx-1.3f,cy+3,0xffffff,ink,.8f);
        c.Line(cx+1.3f,cy-1,cx+1.3f,cy+3,0xffffff,ink,.8f);
    }
    void ToolsView(float w,float h,float alpha) {
        toolHits.clear();
        if(alpha<=.01f)return;
        auto& c=*canvas;
        const bool clipboard=page==IslandPage::Clipboard;
        clipboardOffset=std::min(clipboardOffset,tools->history.size()>5?tools->history.size()-5:0);
        const auto columns=FileColumns(w);
        fileOffset=std::min(fileOffset,tools->files.size()>columns?tools->files.size()-columns:0);
        if(toolInteraction.Dragging()&&(page!=toolDragPage||ToolIds(clipboard)!=toolDragOrigin))CancelToolDrag();
        const auto collection=ToolCollection(clipboard);
        const auto layout=ToolLayout(collection,w,h,toolInteraction.Dragging());
        const double now=Seconds();
        const auto& motion=toolMotion.Update(collection,layout,toolPointer,toolInteraction.Dragged(),toolPrimary,
            toolDragOffset,toolMotionAt?static_cast<float>(now-toolMotionAt):.016f,!Animations());
        toolMotionAt=now;
        if(hwnd){
            if(toolMotion.Active()||toolInteraction.Dragging())SetTimer(hwnd,ToolReorderTimer,16,nullptr);
            else KillTimer(hwnd,ToolReorderTimer);
        }
        const auto addHit=[&](WidgetRect r,int action){
            const float right=std::min(w-14,r.x+r.width),bottom=std::min(h-30,r.y+r.height);
            r.x=std::max(14.f,r.x);r.y=std::max(32.f,r.y);r.width=right-r.x;r.height=bottom-r.y;
            // Floating cells draw last and must also win overlapping hits.
            if(r.width>0&&r.height>0)toolHits.insert(toolHits.begin(),{r,action,{}});
        };
        c.PushClip({14,32,w-28,h-62});
        for(const auto& slot:motion.slots){
            c.Rounded(slot,clipboard?5.f:7.f,0xffffff,.035f*alpha);
            c.DashedRounded({slot.x+.5f,slot.y+.5f,slot.width-1,slot.height-1},clipboard?5.f:7.f,0xffffff,.22f*alpha);
        }
        c.PopClip();
        const auto empty=[&](const std::wstring& title,const std::wstring& hint){
            c.Text(title,{20,82,w-40,22},12,0xffffff,.76f*alpha,WidgetTextWeight::Medium,WidgetTextAlign::Center);
            c.Text(hint,{20,108,w-40,18},10.5f,0xffffff,.38f*alpha,WidgetTextWeight::Normal,WidgetTextAlign::Center);
        };
        const auto scrollBar=[&](std::size_t total,std::size_t shown,std::size_t offset,float top,float track){
            if(total<=shown)return;
            const float thumb=std::max(12.f,track*static_cast<float>(shown)/static_cast<float>(total));
            c.Rounded({w-11,top+static_cast<float>(offset)/(total-shown)*(track-thumb),2,thumb},1,0xffffff,.26f*alpha);
        };
        if(clipboard){
            constexpr std::size_t rows=5;
            constexpr float top=35,rowHeight=24;
            if(tools->history.empty())empty(view.english?L"No clipboard history":L"还没有剪贴板记录",
                view.english?L"Text, images and files appear here":L"复制的文字、图片和文件会显示在这里");
            c.PushClip({14,32,w-28,h-62});
            for(const auto& cell:motion.cells){
                const auto index=cell.index;
                const auto r=cell.bounds;const float x=r.x,y=r.y;
                const int action=ClipboardItemFirst+static_cast<int>(index);
                const bool held=toolInteraction.Dragging()&&collection.items[index].id==toolPrimary;
                if(held)c.Rounded(r,5,0x1c1c1e,.96f*alpha);
                else if(highlight(action)>0)c.Rounded(r,5,0xffffff,.055f*alpha*highlight(action));
                const auto& entry=*tools->history[index];
                const bool copied=copiedHit==action;
                if(copied){c.Line(x+7,y+11,x+10,y+14,Green,alpha,1.4f);c.Line(x+10,y+14,x+16,y+6,Green,alpha,1.4f);}
                else if(entry.kind==IslandClip::Kind::Image&&entry.thumbnail){
                    const auto& icon=entry.thumbnail;const float fit=std::min(19.f/icon->width,19.f/icon->height);
                    c.ImageBitmap(icon,{x+4+(19-icon->width*fit)/2,y+1+(19-icon->height*fit)/2,icon->width*fit,icon->height*fit},alpha);
                }else if(entry.kind==IslandClip::Kind::Files){
                    c.Rounded({x+5,y+5,16,13},2,0xffffff,.75f*alpha);
                    c.Line(x+7,y+3,x+12,y+3,0xffffff,.75f*alpha,2);
                }else{
                    c.ImageResource(6211,{x+7,y+3,13,16});
                }
                auto label=copied?(view.english?L"Copied":L"已拷贝"):IslandClipLabel(entry,view.english);
                for(auto& character:label)if(character==L'\r'||character==L'\n'||character==L'\t')character=L' ';
                c.Text(FitWeightedText(c,label,r.width-65,11.5f,WidgetTextWeight::Normal),{x+27,y,r.width-65,22},11.5f,
                    copied?Green:0xffffff,(copied?1.f:.88f)*alpha,WidgetTextWeight::Normal);
                addHit(r,action);
                if(!held){
                    const WidgetRect remove{x+r.width-24,y+1,22,20};
                    DrawToolDelete(remove,ClipboardDeleteFirst+static_cast<int>(index),alpha);
                    addHit(remove,ClipboardDeleteFirst+static_cast<int>(index));
                }
            }
            c.PopClip();
            scrollBar(tools->history.size(),rows,clipboardOffset,top,rows*rowHeight-3);
            c.Text(view.english?L"Clipboard history":L"剪贴板历史",{18,h-22,w-90,16},9,0xffffff,.36f*alpha);
        }else{
            c.PushClip({14,32,w-28,h-62});
            for(const auto& motionCell:motion.cells){
                const auto index=motionCell.index;const int action=3100+static_cast<int>(index);
                const auto r=motionCell.bounds;const float x=r.x,y=r.y,cell=r.width+4;
                const float tileHovered=std::max(highlight(action),highlight(3200+static_cast<int>(index)));
                float reveal=1;
                const auto arrival=std::find(arrivingFiles.begin(),arrivingFiles.end(),tools->files[index]);
                if(fileArrivalAt>=0&&arrival!=arrivingFiles.end()){
                    const float t=std::clamp(static_cast<float>((Seconds()-fileArrivalAt-static_cast<float>(arrival-arrivingFiles.begin())*.025)/.28),0.f,1.f);
                    reveal=1-std::pow(1-t,3.f);
                }
                const float dy=(1-reveal)*14,ink=alpha*reveal*(fileDragOver?.23f:1.f);
                if(tileHovered>0&&!motionCell.floating)c.Rounded(r,7,0xffffff,.055f*alpha*tileHovered);
                const auto icon=fileIcons.Find(tools->files[index]);
                const float side=40*(.8f+.2f*reveal)*motionCell.scale;
                if(icon)c.ImageBitmap(icon,{x+(cell-side-4)/2,y+11+dy+(40-side)/2-motionCell.lift,side,side},ink);
                else{c.Rounded({x+(cell-30)/2,y+13+dy-motionCell.lift,26,33},3,0xcbd3e2,.85f*ink);}
                const auto label=std::filesystem::path(tools->files[index]).filename().wstring();
                c.Text(FitWeightedText(c,label,cell-8,10.5f,WidgetTextWeight::Normal),{x+2,y+62+dy,cell-8,20},10.5f,0xffffff,.9f*ink,
                    WidgetTextWeight::Normal,WidgetTextAlign::Center);
                if(tileHovered>0&&!motionCell.floating){
                    const float cx=x+cell-14;
                    c.Line(cx-2,y+4,cx+2,y+8,0xffffff,.64f*alpha*tileHovered,1);c.Line(cx+2,y+4,cx-2,y+8,0xffffff,.64f*alpha*tileHovered,1);
                }
                addHit(r,action);
                if(!toolInteraction.Dragging())addHit({x+r.width-20,y-2,20,18},3200+static_cast<int>(index));
            }
            c.PopClip();
            scrollBar(tools->files.size(),columns,fileOffset,43,80);
            if(fileDragOver||tools->files.empty()){
                c.DashedRounded({14.5f,35.5f,w-29,h-68},12,0xffffff,(fileDragOver?.66f:.28f)*alpha,1.2f);
                c.ImageResource(6212,{w/2-13,59,26,26});
                c.Text(view.english?L"Release to stage files":L"松开即可暂存",{24,96,w-48,21},12,0xffffff,.94f*alpha,WidgetTextWeight::Medium,WidgetTextAlign::Center);
            }else if(stagedCount){
                c.Text(view.english?L"Files ready":L"已暂存 "+std::to_wstring(stagedCount)+L" 个文件",{18,137,w-36,17},10,Green,.85f*alpha,WidgetTextWeight::Normal,WidgetTextAlign::Center);
            }
            if(!tools->files.empty()){
                c.Text(copiedHit==204?(view.english?L"Copied":L"已拷贝"):(view.english?L"Copy all":L"复制全部"),
                    {18,h-22,w-90,16},9,copiedHit==204?Green:0xffffff,(copiedHit==204?1.f:.48f+.42f*highlight(204))*alpha);
                toolHits.push_back({{14,h-26,84,24},204,{}});
            }
        }
        const int clear=clipboard?202:203;
        c.Text(view.english?L"Clear":L"清除",{w-61,h-23,39,18},10,0xffffff,(.48f+.42f*highlight(clear))*alpha,WidgetTextWeight::Normal,WidgetTextAlign::Right);
        toolHits.push_back({{w-66,h-27,50,24},clear,{}});
        for(auto& hit:toolHits)hit.rect.x+=viewSlide;
    }
    // --- Calendar module ---------------------------------------------------------
    static constexpr std::uint32_t CalendarRed=0xff453a;
    static constexpr double MonthSeconds=.34,DaySeconds=.32,HoverSeconds=.14,PillSeconds=.2;
    void EnsureCalendar() {
        if(calendarYear)return;
        calendarYear=today.year;calendarMonth=today.month;calendarSelected=today;
    }
    void ResetCalendar() {
        calendarYear=0;EnsureCalendar();
        monthMotion.start=dayMotion.start=calendarPillAt=-1;
        calendarPill=false;
    }
    static float Progress(double start,double seconds) {
        return start<0?1.f:static_cast<float>(std::clamp((Seconds()-start)/seconds,0.,1.));
    }
    double FeedbackSeconds(double seconds)const{
        return seconds*(display.animationSpeed==IslandAnimationSpeed::Fast?.75:
            display.animationSpeed==IslandAnimationSpeed::Slow?1.25:1.);
    }
    double StartFeedback(double seconds=.17){
        if(!hwnd||!visible||suppressed||sampleRendering||!faceMotion||window_layer::balancedIdle)return -1;
        const double now=Seconds();
        if(now>=feedbackUntil&&!SetTimer(hwnd,ContentTimer,15,nullptr))return -1;
        feedbackUntil=std::max(feedbackUntil,now+FeedbackSeconds(seconds));
        return now;
    }
    float Feedback(double at,double seconds=.17)const{
        return at<0?1.f:EaseOut(Progress(at,FeedbackSeconds(seconds)));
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
        const auto live=[&](double start,double seconds){return start>=0&&now-start<seconds;};
        return live(monthMotion.start,MonthSeconds)||live(dayMotion.start,DaySeconds)||
            now<feedbackUntil||live(calendarPillAt,PillSeconds);
    }
    void ContentTick() {
        if(!hwnd)return;
        if(!ContentAnimating()){KillTimer(hwnd,ContentTimer);if(!animating)Place();return;}
        if(!animating)Place();
    }
    double StartCalendarMotion() {
        if(!hwnd||!Animations())return -1;
        SetTimer(hwnd,ContentTimer,15,nullptr);
        return Seconds();
    }
    void ShiftCalendarMonth(int step) {
        EnsureCalendar();
        const calendar::Date from{calendarYear,calendarMonth,1};
        int month=calendarMonth+step,year=calendarYear;
        while(month<1){month+=12;--year;}
        while(month>12){month-=12;++year;}
        if(year<1901||year>2099)return;
        calendarYear=year;calendarMonth=month;
        monthMotion={StartCalendarMotion(),step>0?1:-1,from};
        Place();
    }
    void SelectCalendarDay(calendar::Date day) {
        EnsureCalendar();
        if(day==calendarSelected)return;
        dayMotion={StartCalendarMotion(),day>calendarSelected?1:-1,calendarSelected};
        calendarSelected=day;
        Place();
    }
    void CalendarToday() {
        EnsureCalendar();
        if(calendarYear!=today.year||calendarMonth!=today.month){
            const calendar::Date from{calendarYear,calendarMonth,1};
            const int direction=calendar::Date{today.year,today.month,1}>from?1:-1;
            calendarYear=today.year;calendarMonth=today.month;
            monthMotion={StartCalendarMotion(),direction,from};
        }
        SelectCalendarDay(today);
        Place();
    }
    // Soft round pill with optional dimmed suffix; returns its width.
    float CalendarTag(float x,float y,const std::wstring& label,const std::wstring& suffix,bool hot,float alpha) {
        auto& c=*canvas;
        const float labelWidth=c.MeasureText(label,10.5f,WidgetTextWeight::Medium);
        const float suffixWidth=suffix.empty()?0:c.MeasureText(suffix,10.5f,WidgetTextWeight::Medium)+5;
        const float tagWidth=labelWidth+suffixWidth+16;
        c.Rounded({x,y,tagWidth,20},10,hot?CalendarRed:0xffffff,(hot?.16f:.08f)*alpha);
        c.Text(label,{x+8,y,labelWidth+2,20},10.5f,hot?0xff6961:0xffffff,alpha,WidgetTextWeight::Medium);
        if(!suffix.empty())c.Text(suffix,{x+8+labelWidth+5,y,suffixWidth,20},10.5f,0xffffff,.58f*alpha,WidgetTextWeight::Medium);
        return tagWidth;
    }
    void WeatherGlyph(float x,float y,float alpha) {
        auto& c=*canvas;
        const int code=weather.code;
        const bool clear=code<=1,rain=(code>=51&&code<=67)||(code>=80&&code<=82)||(code>=95&&code<=99),snow=(code>=71&&code<=77)||code==85||code==86;
        if(code<=2){
            if(weather.isDay)c.Ellipse({x+(clear?3.f:10.f),y+(clear?0.f:-1.f),clear?14.f:10.f,clear?14.f:10.f},0xffd60a,alpha);
            else c.AnnularSector(x+(clear?10.f:16.f),y+6,0,clear?6.f:5.f,200,220,0xf2f2f7,alpha);
            if(clear)return;
        }
        const std::uint32_t cloud=rain||snow||code>=45?0xc7c7cc:0xe5e5ea;
        c.Ellipse({x+2,y+4,10,10},cloud,alpha);
        c.Ellipse({x+7,y+1,12,12},cloud,alpha);
        c.Rounded({x,y+8,21,7},3.5f,cloud,alpha);
        if(rain)for(int i=0;i<3;++i)c.Line(x+5+static_cast<float>(i)*5,y+17,x+3+static_cast<float>(i)*5,y+21,0x64d2ff,alpha,1.5f);
        if(snow)for(int i=0;i<3;++i)c.Ellipse({x+4+static_cast<float>(i)*5,y+17,3,3},0xffffff,alpha);
    }
    std::wstring CalendarWeekday(calendar::Date d) const {
        static constexpr const wchar_t* zh[7]{L"星期日",L"星期一",L"星期二",L"星期三",L"星期四",L"星期五",L"星期六"};
        static constexpr const wchar_t* en[7]{L"Sunday",L"Monday",L"Tuesday",L"Wednesday",L"Thursday",L"Friday",L"Saturday"};
        const int index=std::clamp(calendar::Weekday(d),0,6);
        return view.english?en[index]:zh[index];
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
    std::pair<std::wstring, bool> CalendarMark(calendar::Date d) {
        const auto& info = CachedCalendarInfo(d);
        return {info.mark, info.festival};
    }
    void CalendarDayPane(calendar::Date d,float x,float y,float paneWidth,float alpha) {
        if(alpha<=.01f)return;
        auto& c=*canvas;
        const bool isToday=d==today;
        const auto weekday=CalendarWeekday(d);
        c.Text(isToday?(view.english?L"Today · "+weekday:L"今天 · "+weekday):weekday,{x,y,paneWidth,15},11,
            isToday?CalendarRed:0xffffff,(isToday?1.f:.58f)*alpha,WidgetTextWeight::Semibold);
        c.Text(std::to_wstring(d.day),{x-1,y+14,paneWidth,48},40,0xffffff,alpha,WidgetTextWeight::Bold);
        const auto& lunar=CachedCalendarInfo(d);
        const std::wstring week=view.english?L"Week "+std::to_wstring(IsoWeek(d)):L"第"+std::to_wstring(IsoWeek(d))+L"周";
        const std::wstring line=view.english||lunar.lunarDate.empty()?week:lunar.lunarDate+L" · "+week;
        c.Text(FitWeightedText(c,line,paneWidth,10.5f,WidgetTextWeight::Normal),{x,y+62,paneWidth,15},10.5f,0xffffff,.58f*alpha);
        if(isToday&&weather.available){
            WeatherGlyph(x,y+86,alpha);
            const auto temperature=std::to_wstring(weather.temperature)+L"°";
            const float tw=c.MeasureText(temperature,15,WidgetTextWeight::Semibold);
            c.Text(temperature,{x+28,y+82,tw+2,22},15,0xffffff,alpha,WidgetTextWeight::Semibold);
            const float rx=x+28+tw+7,rw=std::max(1.f,x+paneWidth-rx);
            c.Text(FitWeightedText(c,weather.condition,rw,10,WidgetTextWeight::Normal),{rx,weather.hasRange?y+80:y+86,rw,13},10,0xffffff,.58f*alpha);
            if(weather.hasRange)
                c.Text(std::to_wstring(weather.low)+L"° / "+std::to_wstring(weather.high)+L"°",{rx,y+92,rw,13},10,0xffffff,.58f*alpha);
        }
        const float tagY=y+ModuleHeight-20;
        c.PushClip({x,tagY,paneWidth+14,20});
        const auto mark=CalendarMark(d);
        if(isToday){
            if(!mark.first.empty())CalendarTag(x,tagY,(view.english?L"Today · ":L"今日 · ")+mark.first,{},mark.second,alpha);
            else for(int offset=1;offset<=60;++offset){
                const auto next=calendar::AddDays(d,offset);if(!next)break;
                const auto upcoming=CalendarMark(*next);if(upcoming.first.empty())continue;
                const std::wstring when=offset==1?(view.english?L"tomorrow":L"明天"):
                    view.english?L"in "+std::to_wstring(offset)+L" days":std::to_wstring(offset)+L" 天后";
                CalendarTag(x,tagY,upcoming.first,when,false,alpha);
                break;
            }
        }else{
            const auto days=CivilDays(d)-CivilDays(today);
            const auto count=std::to_wstring(days<0?-days:days);
            const std::wstring relative=days==1?(view.english?L"Tomorrow":L"明天"):days==-1?(view.english?L"Yesterday":L"昨天"):
                view.english?(days>0?L"In "+count+L" days":count+L" days ago"):count+(days>0?L" 天后":L" 天前");
            float at=x;
            if(!mark.first.empty())at+=CalendarTag(at,tagY,mark.first,{},mark.second,alpha)+5;
            CalendarTag(at,tagY,relative,{},false,alpha);
        }
        c.PopClip();
    }
    void CalendarHeader(int year,int month,float x,float y,float alpha) {
        if(alpha<=.01f)return;
        static constexpr const wchar_t* zh[12]{L"一月",L"二月",L"三月",L"四月",L"五月",L"六月",L"七月",L"八月",L"九月",L"十月",L"十一月",L"十二月"};
        static constexpr const wchar_t* en[12]{L"January",L"February",L"March",L"April",L"May",L"June",L"July",L"August",L"September",L"October",L"November",L"December"};
        auto& c=*canvas;
        const std::wstring name=view.english?en[month-1]:zh[month-1];
        const float nameWidth=c.MeasureText(name,13,WidgetTextWeight::Semibold);
        c.Text(name,{x,y,nameWidth+2,20},13,0xffffff,alpha,WidgetTextWeight::Semibold);
        c.Text(std::to_wstring(year),{x+nameWidth+4,y,44,20},13,0xffffff,.34f*alpha,WidgetTextWeight::Medium);
    }
    void CalendarGrid(int year,int month,WidgetRect area,float alpha,bool interactive) {
        if(alpha<=.01f)return;
        auto& c=*canvas;
        const int first=(calendar::Weekday({year,month,1})+6)%7,days=calendar::DaysInMonth(year,month);
        const int rows=(first+days+6)/7;
        const float cellWidth=area.width/7,cellHeight=area.height/static_cast<float>(rows);
        for(int day=1;day<=days;++day){
            const int index=first+day-1,column=index%7,row=index/7;
            const calendar::Date date{year,month,day};
            const float cx=area.x+cellWidth*(static_cast<float>(column)+.5f),cy=area.y+cellHeight*(static_cast<float>(row)+.5f)-1;
            const bool isToday=date==today,selected=date==calendarSelected&&!isToday;
            const int id=CalendarDayHit+day;
            if(isToday)c.Ellipse({cx-9.5f,cy-9.5f,19,19},CalendarRed,alpha);
            else{
                const float hover=interactive?highlight(id):0;
                const float pop=selected?SpringSettle(Progress(dayMotion.start,DaySeconds)):1;
                const float radius=9.5f*(.6f+.4f*std::max(selected?pop:0.f,hover));
                const float fill=std::max(selected?.2f*std::min(1.f,EaseOut(Progress(dayMotion.start,DaySeconds))*1.2f):0.f,.1f*hover);
                if(fill>0)c.Ellipse({cx-radius,cy-radius,radius*2,radius*2},0xffffff,fill*alpha);
            }
            const bool weekend=column>=5;
            const bool past=date<today;
            const float shade=isToday?1.f:past?.34f:weekend?.58f:.96f;
            c.Text(std::to_wstring(day),{cx-cellWidth/2,cy-8,cellWidth,16},10.5f,0xffffff,shade*alpha,
                isToday?WidgetTextWeight::Bold:WidgetTextWeight::Medium,WidgetTextAlign::Center);
            if(const auto mark=CalendarMark(date);!mark.first.empty())
                c.Ellipse({cx-1.5f,cy+7,3,3},isToday?0xffffff:mark.second?CalendarRed:0xffffff,(isToday||mark.second?1.f:.58f)*alpha);
            if(interactive)workspaceHits.push_back({{cx-cellWidth/2,area.y+cellHeight*static_cast<float>(row),cellWidth,cellHeight},id,{}});
        }
    }
    void CalendarCard(WidgetRect card,float alpha) {
        if(alpha<=.01f)return;
        EnsureCalendar();
        if(display.calendarStyle==IslandCalendarStyle::ChineseAlmanac){
            if(!almanacReading||almanacReading->date!=calendarSelected)almanacReading=ReadIslandAlmanac(calendarSelected);
            const bool sun=calendarSelected==today&&weather.available&&!weather.failed;
            DrawIslandAlmanacCard(*canvas,card,*almanacReading,sun?weather.sunrise:L"",sun?weather.sunset:L"",view.english,alpha);
            if(calendarSelected!=today)workspaceHits.push_back({{card.x+51,card.y+54,106,96},CalendarTodayHit,{}});
            workspaceHits.push_back({card,CalendarAreaHit,{}});
            return;
        }
        auto& c=*canvas;
        const float paneWidth=std::min(104.f,card.width*.35f),gridX=card.x+paneWidth+14,gridWidth=card.x+card.width-gridX;
        // Hover transitions follow the shared hit id; record changes here so
        // the fade starts from the frame on which the pointer moved.
        // Left: the selected day, sliding sideways when the selection changes.
        c.PushClip({card.x,card.y,paneWidth+14,card.height});
        {
            const float t=Progress(dayMotion.start,DaySeconds),slide=SpringSettle(t),fade=EaseOut(t);
            const float shift=static_cast<float>(dayMotion.direction)*10;
            if(t<1)CalendarDayPane(dayMotion.from,card.x-shift*fade,card.y,paneWidth,(1-fade)*alpha);
            CalendarDayPane(calendarSelected,card.x+shift*(1-slide),card.y,paneWidth,fade*alpha);
        }
        c.PopClip();
        // Right: month header, navigation and the month grid.
        const float monthT=Progress(monthMotion.start,MonthSeconds),monthSlide=SpringSettle(monthT),monthFade=EaseOut(monthT);
        const float monthShift=static_cast<float>(monthMotion.direction)*22;
        c.PushClip({gridX,card.y,gridWidth-46,20});
        if(monthT<1)CalendarHeader(monthMotion.from.year,monthMotion.from.month,gridX,card.y,(1-monthFade)*alpha);
        CalendarHeader(calendarYear,calendarMonth,gridX,card.y,monthFade*alpha);
        c.PopClip();
        const bool away=calendarSelected!=today||calendarYear!=today.year||calendarMonth!=today.month;
        if(away!=calendarPill){calendarPill=away;calendarPillAt=StartCalendarMotion();}
        const float pillT=EaseOut(Progress(calendarPillAt,PillSeconds)),pillShown=calendarPill?pillT:1-pillT;
        const std::wstring todayLabel=view.english?L"Today":L"今天";
        const float pillWidth=c.MeasureText(todayLabel,9.5f,WidgetTextWeight::Semibold)+14;
        const float right=gridX+gridWidth;
        if(pillShown>.01f){
            const float scale=.8f+.2f*(calendarPill?SpringSettle(Progress(calendarPillAt,PillSeconds)):1.f);
            const float pw=pillWidth*scale,ph=18*scale,px=right-46-pillWidth+(pillWidth-pw)/2,py=card.y+1+(18-ph)/2;
            const float hover=highlight(CalendarTodayHit);
            c.Rounded({px,py,pw,ph},ph/2,CalendarRed,(.14f+.1f*hover)*pillShown*alpha);
            c.Text(todayLabel,{px,py,pw,ph},9.5f*scale,CalendarRed,pillShown*alpha,WidgetTextWeight::Semibold,WidgetTextAlign::Center);
            if(calendarPill)workspaceHits.push_back({{right-46-pillWidth,card.y,pillWidth,20},CalendarTodayHit,{}});
        }
        for(int step=0;step<2;++step){
            const int id=step?CalendarNextHit:CalendarPrevHit;
            const float cx=right-32+static_cast<float>(step)*22,cy=card.y+10;
            const float hover=highlight(id);
            if(hover>0)c.Ellipse({cx-10,cy-10,20,20},0xffffff,.1f*hover*alpha);
            const float dir=step?1.f:-1.f;
            c.Line(cx-2*dir,cy-4,cx+2*dir,cy,0xffffff,(.58f+.42f*hover)*alpha,1.6f);
            c.Line(cx+2*dir,cy,cx-2*dir,cy+4,0xffffff,(.58f+.42f*hover)*alpha,1.6f);
            workspaceHits.push_back({{cx-11,cy-11,22,22},id,{}});
        }
        static constexpr const wchar_t* zhWeek=L"一二三四五六日";
        static constexpr const wchar_t* enWeek=L"MTWTFSS";
        const float cellWidth=gridWidth/7;
        for(int day=0;day<7;++day)
            c.Text(std::wstring(1,(view.english?enWeek:zhWeek)[day]),{gridX+cellWidth*static_cast<float>(day),card.y+25,cellWidth,13},8.5f,
                0xffffff,.34f*alpha,WidgetTextWeight::Medium,WidgetTextAlign::Center);
        const WidgetRect area{gridX,card.y+40,gridWidth,card.height-40};
        c.PushClip(area);
        if(monthT<1){
            c.Offset(viewSlide-monthShift*monthFade,0);
            CalendarGrid(monthMotion.from.year,monthMotion.from.month,area,(1-monthFade)*alpha,false);
        }
        c.Offset(viewSlide+monthShift*(1-monthSlide),0);
        CalendarGrid(calendarYear,calendarMonth,area,monthFade*alpha,true);
        c.Offset(viewSlide,0);
        c.PopClip();
        workspaceHits.push_back({card,CalendarAreaHit,{}});
    }
    void EnsureTodoRows() {
        if(todoCacheValid)return;
        todoRows=todos.forDay?todos.forDay(today):std::vector<IslandTodo>{};
        std::stable_partition(todoRows.begin(),todoRows.end(),[](const auto& task){return !task.completed;});
        todoWritable=!todos.writable||todos.writable();
        todoCacheValid=true;
        const float limit=std::max(0.f,static_cast<float>(todoRows.size())*TodoRowHeight-(TodoListBottom-TodoListTop));
        todoScroll=std::clamp(todoScroll,0.f,limit);
    }
    // Today's to-dos, in the spirit of a Reminders widget: a header with a
    // completion ring, a clipped, scrollable list and a quiet "new" pill.
    // Completed rows sink below open ones and are struck out.
    void TodoCard(WidgetRect card,float alpha) {
        if(alpha<=.01f)return;
        auto& c=*canvas;
        const float x=card.x,y=card.y,w=card.width;
        EnsureTodoRows();
        const auto& rows = todoRows;
        const auto done=static_cast<std::size_t>(std::count_if(rows.begin(),rows.end(),[](const auto& task){return task.completed;}));
        const bool writable=todoWritable;
        const std::wstring title=view.english?L"Today":L"今天";
        const float titleWidth=c.MeasureText(title,13,WidgetTextWeight::Semibold);
        c.Text(title,{x,y,titleWidth+2,20},13,0xffffff,alpha,WidgetTextWeight::Semibold);
        const std::wstring summary=rows.empty()?std::wstring{}:std::to_wstring(rows.size()-done)+(view.english?L" open":L" 项待办");
        c.Text(summary,{x+titleWidth+8,y+1,100,20},10.5f,0xffffff,.42f*alpha,WidgetTextWeight::Medium);
        // Completion ring: grey track, green arc for the completed share.
        const float rx=x+w-9,ry=y+10;
        if(!rows.empty())c.AnnularSector(rx,ry,6.5f,8.5f,0,360,0xffffff,.12f*alpha);
        if(!rows.empty()&&done)c.AnnularSector(rx,ry,6.5f,8.5f,0,360.f*static_cast<float>(done)/static_cast<float>(rows.size()),Green,alpha);
        if(rows.empty()){
            c.AnnularSector(x+w/2,y+58,13,14.5f,0,360,0xffffff,.22f*alpha);
            c.Line(x+w/2-5,y+58,x+w/2-1.5f,y+61.5f,0xffffff,.45f*alpha,1.8f);
            c.Line(x+w/2-1.5f,y+61.5f,x+w/2+5.5f,y+54.5f,0xffffff,.45f*alpha,1.8f);
            c.Text(view.english?L"Nothing due today":L"今天没有待办",{x,y+80,w,18},12,0xffffff,.82f*alpha,WidgetTextWeight::Medium,WidgetTextAlign::Center);
        }
        const float footY=y+TodoListBottom;
        const WidgetRect viewport{x-6,y+TodoListTop,w+12,TodoListBottom-TodoListTop};
        c.PushClip(viewport);
        const auto first=static_cast<std::size_t>(todoScroll/TodoRowHeight);
        int slot=0;
        for(std::size_t row=first;row<rows.size();++row){
            const auto& task=rows[row];
            const float top=y+TodoListTop+static_cast<float>(row)*TodoRowHeight-todoScroll;
            if(top>=viewport.y+viewport.height)break;
            if(top+22<=viewport.y)continue;
            const int toggle=800+slot,edit=810+slot;
            const float hot=std::max(highlight(toggle),highlight(edit));
            if(hot>0)c.Rounded({x-6,top-1,w+12,23},8,0xffffff,.07f*alpha*hot);
            const std::uint32_t ring=task.color?task.color:0xffffff;
            const float cx=x+7,cy=top+10.5f;
            if(task.completed){
                c.AnnularSector(cx,cy,0,7,0,360,Green,alpha);
                c.Line(cx-3,cy,cx-.8f,cy+2.4f,0x0d2a1d,alpha,1.6f);
                c.Line(cx-.8f,cy+2.4f,cx+3.4f,cy-2.6f,0x0d2a1d,alpha,1.6f);
            }else{
                c.AnnularSector(cx,cy,5.6f,7,0,360,ring,(task.color?.95f:.5f)*alpha);
                if(highlight(toggle)>0)c.AnnularSector(cx,cy,0,3,0,360,ring,.6f*alpha*highlight(toggle));
            }
            const float timeWidth=task.time.empty()?0:c.MeasureText(task.time,10,WidgetTextWeight::Medium)+8;
            const float textX=x+21,textWidth=std::max(1.f,w-21-timeWidth);
            const auto fitted=FitWeightedText(c,task.title,textWidth,11.5f,WidgetTextWeight::Medium);
            c.Text(fitted,{textX,top,textWidth,21},11.5f,0xffffff,(task.completed?.36f:.95f)*alpha,WidgetTextWeight::Medium);
            if(task.completed){
                const float strike=std::min(textWidth,c.MeasureText(fitted,11.5f,WidgetTextWeight::Medium));
                c.Line(textX,top+11,textX+strike,top+11,0xffffff,.36f*alpha,1);
            }
            if(timeWidth>0)c.Text(task.time,{x+w-timeWidth,top,timeWidth,21},10,0xffffff,(task.completed?.24f:.42f)*alpha,
                WidgetTextWeight::Medium,WidgetTextAlign::Right);
            if(writable&&slot<TodoVisibleHitSlots){
                const float hitTop=std::max(viewport.y,top-1),hitBottom=std::min(viewport.y+viewport.height,top+22);
                if(hitBottom>hitTop){
                    workspaceHits.push_back({{x-6,hitTop,22,hitBottom-hitTop},toggle,task});
                    workspaceHits.push_back({{x+16,hitTop,w-10,hitBottom-hitTop},edit,task});
                }
            }
            ++slot;
        }
        c.PopClip();
        if(writable){
            const std::wstring add=view.english?L"New":L"新待办";
            const float addWidth=c.MeasureText(add,10.5f,WidgetTextWeight::Semibold)+28;
            const float addX=rows.empty()?x+(w-addWidth)/2:x;
            c.Rounded({addX,footY,addWidth,20},10,0x5b7bea,(.22f+.12f*highlight(720))*alpha);
            c.Line(addX+10,footY+10,addX+16,footY+10,0xaebfff,alpha,1.5f);
            c.Line(addX+13,footY+7,addX+13,footY+13,0xaebfff,alpha,1.5f);
            c.Text(add,{addX+20,footY,addWidth-22,20},10.5f,0xaebfff,alpha,WidgetTextWeight::Semibold);
            workspaceHits.push_back({{addX,footY,addWidth,20},720,{}});
        }
    }
    bool ClockFlipShown()const{
        return !linkSheet.Active()&&visible&&!suppressed&&expanded&&!notice&&!notificationDetail&&!sampleRendering&&tuck.target<1&&
            page==IslandPage::Music&&display.clockStyle==IslandClockStyle::Flip&&
            dynamic_island::HasExpandedWidget(display.expandedWidgets,dynamic_island::ExpandedWidget::Clock);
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
    static bool Inside(WidgetRect rect,float x,float y){
        return x>=rect.x&&y>=rect.y&&x<rect.x+rect.width&&y<rect.y+rect.height;
    }
    void WorkspaceView(float w,float,float alpha) {
        workspaceHits.clear();
        workspaceWidgets.clear();
        if(alpha<=.01f)return;
        using W=dynamic_island::ExpandedWidget;
        auto& c=*canvas;
        const auto text=[&](const std::wstring& value,WidgetRect r,float size=12,std::uint32_t color=0xffffff,float opacity=1.f){
            c.Text(FitWeightedText(c,value,r.width,size,WidgetTextWeight::Medium),r,size,color,alpha*opacity,WidgetTextWeight::Medium);
        };
        if(display.expandedWidgets.empty()){
            text(view.english?L"No enabled widgets":L"暂无启用的组件",{24,90,w-48,26},16);
            text(view.english?L"Enable music in island settings":L"可在灵动岛设置中启用音乐",{24,122,w-48,22},12,0xa1a1a6);
            return;
        }
        const float naturalWidth=WorkspaceNaturalWidth();
        // Lay out the cards once at their settled fit. Scaling every glyph by
        // the width spring made icons and text repeatedly shrink/grow during
        // the shell's bounce, with a fresh raster on every animation frame.
        const float layoutWidth=WorkspaceSize().width;
        const float rowScale=std::max(.01f,std::min(1.f,layoutWidth/naturalWidth));
        const float savedSlide=viewSlide;
        // Place() centers integer-pixel HWND widths. Mirror that arithmetic so
        // a one-pixel change in the shell cannot shift the stationary content
        // by half a pixel and alternate its antialiasing from frame to frame.
        const float px=static_cast<float>(CanvasDpi())/96;
        const float centered=static_cast<float>(Px(w)/2-Px(layoutWidth)/2)/px;
        viewSlide=(savedSlide+centered)/rowScale;
        c.Scale(rowScale);c.Offset(viewSlide,0);
        float nextX=WorkspacePad;
        for(std::size_t index=0;index<display.expandedWidgets.size();++index){
            const auto kind=display.expandedWidgets[index];
            const float cardWidth=WidgetWidth(kind),cardHeight=WidgetHeight(kind),x=nextX,
                y=WorkspaceTop/rowScale+(WorkspaceHeight()-cardHeight)/2;
            nextX+=cardWidth+WorkspaceGap;
            const WidgetRect card{x,y,cardWidth,cardHeight};
            workspaceWidgets.push_back({card,kind});
            if(kind==W::Countdown){CountdownCard(card,alpha);continue;}
            if(kind==W::CalendarWeather){CalendarCard(card,alpha);continue;}
            if(kind==W::Clock){ClockCard(card,alpha);continue;}
            if(kind==W::System){DrawIslandPerformanceCard(c,card,performanceSample,ReadIslandBatteries(),view.english,alpha);continue;}
            c.PushClip(card);
            const float inner=cardWidth-24,cx=x+cardWidth/2;
            if(kind==W::Music){
                // A mixed row keeps its controls. The cover/title drills into
                // the full music surface without editing the user's widget list.
                workspaceHits.push_back({{x,y,cardWidth,dynamic_island::CaptionOnly(view.media)?cardHeight:100.f},FocusMusicHit,{}});
                if(dynamic_island::CaptionOnly(view.media)){
                    CaptionCard(card,alpha);
                }else if(HasMedia()){
                    if(highlight(FocusMusicHit)>0)c.Rounded({x,y,cardWidth,78},10,0xffffff,.06f*alpha*highlight(FocusMusicHit));
                    FadeImage(cover?cover:playerIcon.Image(),{x,y+4,52,52},11,alpha);
                    c.Text(FitWeightedText(c,view.media.title,cardWidth-64,13,WidgetTextWeight::Semibold),{x+64,y+11,cardWidth-64,20},13,
                        0xffffff,alpha*TrackInk(),WidgetTextWeight::Semibold);
                    if(ShowLyric()){
                        const WidgetRect below{x+64,y+54,cardWidth-64,20};
                        Lyric({x+64,y+31,cardWidth-64,22},CaptionSize(),accent,alpha,&below);
                    }
                    else text(view.media.artist,{x+64,y+33,cardWidth-64,18},11,0xffffff,.58f);
                    const float progress=view.media.duration>0?static_cast<float>(std::clamp(Position()/view.media.duration,0.,1.)):0;
                    const float barX=x+38,barWidth=cardWidth-76;
                    c.Rounded({barX,y+85,barWidth,3},1.5f,0xffffff,.16f*alpha);
                    if(progress>0)c.Rounded({barX,y+85,barWidth*progress,3},1.5f,accent,.97f*alpha);
                    c.Text(Duration(static_cast<unsigned>(std::max(0.,Position()))),{x,y+79,34,14},9.5f,0xffffff,.34f*alpha);
                    c.Text(L"-"+Duration(static_cast<unsigned>(std::max(0.,view.media.duration-Position()))),{x+cardWidth-34,y+79,34,14},9.5f,
                        0xffffff,.34f*alpha,WidgetTextWeight::Normal,WidgetTextAlign::Right);
                    for(int id=1;id<=3;++id){
                        const float at=cx+static_cast<float>(id-2)*56;
                        Control(id,at,y+124,MusicEnabled(id)?alpha:.34f*alpha);
                        workspaceHits.push_back({{at-20,y+106,40,36},MusicEnabled(id)?id:299,{}});
                    }
                }else{
                    c.AnnularSector(cx,y+46,0,23,0,360,0xffffff,.07f*alpha);
                    c.Line(cx+4,y+32,cx+4,y+54,0xffffff,.7f*alpha,2);
                    c.Line(cx+4,y+32,cx+12,y+36,0xffffff,.7f*alpha,2);
                    c.AnnularSector(cx,y+55,0,5,0,360,0xffffff,.7f*alpha);
                    c.Text(view.english?L"Nothing playing":L"暂无播放内容",{x,y+86,cardWidth,20},13,0xffffff,alpha,
                        WidgetTextWeight::Semibold,WidgetTextAlign::Center);
                    c.Text(view.english?L"Play a song to begin":L"播放音乐后显示控制",{x,y+109,cardWidth,18},11,0xffffff,.45f*alpha,
                        WidgetTextWeight::Normal,WidgetTextAlign::Center);
                }
            }else if(kind==W::Focus){
                c.Text(Duration(view.focusing?view.remaining:view.finished?0:1500),{x+10,y+23,cardWidth-20,30},24,0xffffff,alpha,WidgetTextWeight::Bold,WidgetTextAlign::Center);
                text(view.focusing?(view.english?L"in focus":L"专注中"):view.finished?(view.english?L"well done":L"专注完成"):(view.english?L"a little focus":L"一段专注"),
                    {x+13,y+53,inner,17},9,0xe9a16b,.9f);
                const float progress=view.focusing?static_cast<float>(view.remaining)/1500.f:view.finished?0.f:1.f;
                const float arm=cardWidth-36,angle=(-18-24*(1-progress))*3.14159265f/180;
                const float pivotX=x+17,pivotY=y+112;
                c.Line(pivotX,pivotY,x+cardWidth-15,pivotY+2,0xb57e4d,.5f*alpha,2);
                c.Line(pivotX,pivotY,pivotX+std::cos(angle)*arm,pivotY+std::sin(angle)*arm,0xe8b885,.85f*alpha,2);
                c.AnnularSector(pivotX,pivotY,0,4,0,360,0xe2b36f,alpha);
                c.AnnularSector(pivotX+std::cos(angle)*arm,pivotY+std::sin(angle)*arm,0,2.5f,0,360,0xffd6ad,alpha);
                const int action=view.focusing?701:700;
                const WidgetRect control{x+12,y+128,inner,26};
                if(highlight(action)>0)c.Rounded(control,13,0xffffff,.07f*alpha*highlight(action));
                if(view.focusing)c.Rounded({cx-5,y+136,10,10},2,0xffffff,.85f*alpha);
                else Triangle(c,cx,y+141,10,12,false,.9f*alpha);
                workspaceHits.push_back({control,action,{}});
            }else if(kind==W::Todos){c.PopClip();TodoCard(card,alpha);continue;
            }
            c.PopClip();
        }
        for(auto& hit:workspaceHits){
            hit.rect.x=hit.rect.x*rowScale+savedSlide+centered;hit.rect.y*=rowScale;
            hit.rect.width*=rowScale;hit.rect.height*=rowScale;
        }
        for(auto& hit:workspaceWidgets){
            hit.rect.x=hit.rect.x*rowScale+savedSlide+centered;hit.rect.y*=rowScale;
            hit.rect.width*=rowScale;hit.rect.height*=rowScale;
        }
        viewSlide=savedSlide;c.Scale(1);c.Offset(savedSlide,0);
    }
    void VoiceBars(float x, float cy, float alpha, bool wide = false) {
        if (!notice || !notice->audioLevel) return;
        const float reading = notice->audioLevel();
        const float level = std::isfinite(reading) ? std::clamp(reading, 0.f, 1.f) : 0.f;
        constexpr float gains[]{.55f, 1.f, .78f, .42f, .82f, .61f, .95f, .5f, .88f, .58f};
        constexpr std::uint32_t colors[]{0x9bdfbd,0xbbe9cf,0xccebdc,0xe2eee5,0xdaf0e4,
            0xf4f0dc,0xf0dfce,0xf2d4b9,0xf4c9aa,0xe7bb9a};
        for (unsigned bar = 0; bar < (wide ? 10u : 4u); ++bar) {
            const float barHeight = 3.f + 25.f * level * gains[bar];
            canvas->Rounded({x + static_cast<float>(bar) * (wide ? 4.f : 5.f), cy - barHeight / 2, wide ? 2.5f : 3.f, barHeight},
                1.25f, wide ? colors[bar] : 0x83e6c5, .92f * alpha);
        }
    }
    static void AgentMark(WidgetCanvas& c,const std::shared_ptr<const WidgetBitmap>& image,
                          WidgetRect box,float alpha){
        if(image&&c.ImageBitmap(image,box,alpha))return;
        // Unknown or hidden app. Avoid attributing private or unrecognized
        // content to any particular vendor.
        const auto x=box.x+box.width*.5f,y=box.y+box.height*.5f;
        const float r=box.width*.36f,d=r*.28f;
        c.Rounded(box,box.width*.28f,0xbba8ff,.16f*alpha);
        c.Polygon({x,y-r,x+d,y-d,x+r,y,x+d,y+d,x,y+r,x-d,y+d,x-r,y,x-d,y-d},0xbba8ff,alpha);
    }
    void MessageView(float w,float h,float alpha){
        if(!notice||w<200||h<35||alpha<.01f)return;
        auto& c=*canvas;
        const auto now=GetTickCount64();
        const float t=messageStart?std::min(1.f,static_cast<float>(now-messageStart)/MessageEnterMs):1.f;
        const float out=messageExit?std::min(1.f,static_cast<float>(now-messageExit)/MessageExitMs):0.f;
        const float rise=1.f-t;
        const float offset=-17.f*rise*rise*rise+2.2f*std::sin(3.14159f*t)-14.f*out*out;
        const float ink=alpha*std::min(1.f,t*2.4f)*(1-out*out);
        const auto tint=notice->coalesceKey=="ai"?0xbba8ffu:notice->coalesceKey=="qq"?0x69beffu:0x49df98u;
        const float top=(h-MessageHeight)/2+offset;
        const float left=63,right=w-18;
        if(!c.PushClip({4,4,w-8,h-8}))return;
        if(notice->coalesceKey=="ai")AgentMark(c,notice->icon,{18,top+17,32,32},ink);
        else{
            c.Rounded({16,top+15,36,36},12,tint,.13f*ink);
            if(!notice->icon||!c.ImageBitmap(notice->icon,{20,top+19,28,28},ink))
                c.AnnularSector(34,top+33,0,10,0,360,tint,ink);
        }
        c.Text(MessageName(),{left,top+10,90,18},11,tint,.98f*ink,WidgetTextWeight::Semibold);
        c.Text(view.english?L"Just now":L"刚刚",{right-98,top+10,72,18},10,0xffffff,.53f*ink,WidgetTextWeight::Normal,WidgetTextAlign::Right);
        const float x=w-25;
        c.Rounded({x-9,top+10,18,18},9,0xffffff,(.095f+.125f*highlight(410))*ink);
        c.Line(x-3,top+16,x+3,top+22,0xffffff,.78f*ink,1.25f);
        c.Line(x+3,top+16,x-3,top+22,0xffffff,.78f*ink,1.25f);
        const float bodyAlpha=std::clamp((t-.12f)*1.65f,0.f,1.f)*ink;
        c.Text(FitWeightedText(c,notice->time,right-left,15,WidgetTextWeight::Semibold),
            {left,top+29,right-left,21},15,0xffffff,ink,WidgetTextWeight::Semibold);
        const float span=right-left;
        const auto messageExcerpt=LimitMessage(notice->title,190);
        const bool longer=notice->title.size()>messageExcerpt.size()||c.MeasureWrappedText(messageExcerpt,span,12.5f)>45.f;
        const float lineY=top+53+6.f*(1-t);
        const float clipH=longer?32.f:45.f;
        if(c.PushClip({left,lineY,span,clipH})){
            c.WrappedText(messageExcerpt,{left,lineY,span,140},12.5f,0xffffff,.84f*bodyAlpha);
            c.PopClip();
        }
        if(longer)c.Text(view.english?L"Show full message  ›":L"展开全文  ›",
            {left,top+86,span,17},10.5f,tint,bodyAlpha,WidgetTextWeight::Medium);
        c.Rounded({w*.5f-15,h-7,30,2.5f},1.25f,0xffffff,.28f*ink);
        c.PopClip();
    }
    void NoticeView(float w, float h, float alpha) {
        if(MessagePopup()){MessageView(w,h,alpha);return;}
        if (!notice || alpha <= .01f) return;
        auto& c = *canvas;
        const float cy = h / 2;
        if (notice->transient && notice->voiceCaption) {
            if (!notice->icon || !c.ImageBitmap(notice->icon, {18, cy - 22, 44, 44}, alpha))
                c.AnnularSector(40, cy, 0, 22, 0, 360, 0x83e6c5, alpha);
            constexpr float left = 76;
            const float textWidth = std::max(0.f, w - left - 74);
            c.Text(FitWeightedText(c, notice->time, textWidth, 11.5f, WidgetTextWeight::Normal),
                {left, cy - 21, textWidth, 16}, 11.5f, 0xffffff, .55f * alpha);
            const auto caption = notice->voiceCaption();
            const float size = caption.size() == 1 ? 20.f : 15.f;
            c.Text(FitWeightedText(c, caption, textWidth, size, WidgetTextWeight::Normal),
                {left, cy - 4, textWidth, 25}, size, 0xffffff, alpha, WidgetTextWeight::Normal);
            VoiceBars(w - 57, cy, alpha, true);
            return;
        }
        const bool update = notice->update;
        if (update) {
            c.Rounded({17, cy - 17, 34, 34}, 10, 0x546ff9, .75f * alpha);
            c.ImageResource(IslandMarkResource, {25, cy - 9, 18, 18});
            c.Line(w - 23, cy - 4, w - 19, cy, 0xffffff, .75f * alpha, 1.5f);
            c.Line(w - 19, cy, w - 23, cy + 4, 0xffffff, .75f * alpha, 1.5f);
        // Bundled icons retain their own transparent silhouette. Todo notices
        // and unavailable assets keep the existing bell fallback.
        } else if (!notice->transient || !notice->icon || !c.ImageBitmap(notice->icon, {17, cy - 17, 34, 34}, alpha)) {
            c.AnnularSector(34, cy, 0, 17, 0, 360, 0xff9f0a, alpha);
            c.AnnularSector(34, cy - 1.5f, 4.2f, 6.2f, -90, 180, 0xffffff, alpha);
            c.Rounded({27.8f, cy - 1.5f, 12.4f, 6}, 1.5f, 0xffffff, alpha);
            c.Rounded({26, cy + 3.5f, 16, 2}, 1, 0xffffff, alpha);
            c.AnnularSector(34, cy + 7.2f, 0, 1.8f, 0, 360, 0xffffff, alpha);
        }
        const bool voice = notice->transient && static_cast<bool>(notice->audioLevel);
        if (voice) {
            // Use the voice's current PCM envelope, not the music player's
            // transport state or a clock-driven imitation of an audio signal.
            VoiceBars(61, cy, alpha);
        }
        const float left = voice ? 90.f : 62.f, right = w - (update ? 42.f : 20.f);
        const auto heading = notice->transient ? notice->time :
            (view.english ? L"To-do reminder" : L"待办提醒") + (notice->time.empty() ? std::wstring{} : L" · " + notice->time);
        c.Text(FitWeightedText(c, heading, right - left, 11.5f, WidgetTextWeight::Normal), {left, cy - 21, right - left, 16}, 11.5f,
               0xffffff, .55f * alpha);
        c.Text(FitWeightedText(c, notice->title, right - left, 14.5f, WidgetTextWeight::Semibold), {left, cy - 4, right - left, 22}, 14.5f,
               0xffffff, alpha, WidgetTextWeight::Semibold);
    }
    float NotificationViewportHeight() const {
        return PageHeight - 80;
    }
    void NotificationDetailView(float w, float h, float alpha) {
        if (!notice || alpha <= .01f) return;
        auto& c = *canvas;
        if(notice->coalesceKey=="ai")AgentMark(c,notice->icon,{20,18,28,28},alpha);
        else if (!notice->icon || !c.ImageBitmap(notice->icon, {20, 18, 28, 28}, alpha))
            c.AnnularSector(34, 32, 0, 13, 0, 360, 0xff9f0a, alpha);
        const bool voice = static_cast<bool>(notice->audioLevel);
        if (voice) VoiceBars(58, 32, alpha);
        const float headingX = voice ? 86.f : 58.f;
        const auto heading=MessagePopup()?std::wstring(MessageName())+(notice->activate?(view.english?L"  ·  Open app  ›":L"  ·  打开应用  ›"):L""):std::wstring(view.english?L"Notification":L"通知详情");
        c.Text(heading, {headingX, 21, w - headingX - 58, 22}, 12,
               0xffffff, .55f * alpha);
        const float closeX = w - 42;
        c.Rounded({closeX, 18, 26, 26}, 13, 0xffffff, (.08f+.08f*highlight(410))*alpha);
        c.Line(closeX + 9, 27, closeX + 17, 35, 0xffffff, .7f * alpha, 1.5f);
        c.Line(closeX + 17, 27, closeX + 9, 35, 0xffffff, .7f * alpha, 1.5f);
        // Keep one final-width layout throughout the spring animation, so
        // glyphs do not reflow or create new text layouts on every frame.
        constexpr float textWidth = PageWidth - 40;
        const float titleHeight = c.MeasureWrappedText(notice->time, textWidth, 17, WidgetTextWeight::Semibold);
        const float bodyHeight = c.MeasureWrappedText(notice->title, textWidth, 14);
        notificationContentHeight = titleHeight + (notice->title.empty() ? 0.f : 8.f + bodyHeight);
        const float viewportHeight = NotificationViewportHeight();
        const float limit = std::max(0.f, notificationContentHeight - viewportHeight);
        notificationScroll = std::clamp(notificationScroll, 0.f, limit);
        c.PushClip({20, 60, std::max(0.f, w - 40), std::min(viewportHeight, std::max(0.f, h - 80))});
        c.WrappedText(notice->time, {20, 60 - notificationScroll, textWidth, titleHeight}, 17,
                      0xffffff, alpha, WidgetTextWeight::Semibold);
        c.WrappedText(notice->title, {20, 68 + titleHeight - notificationScroll, textWidth, bodyHeight}, 14,
                      0xffffff, .82f * alpha);
        c.PopClip();
        if (limit > 0) {
            const float thumb = std::max(16.f, viewportHeight * viewportHeight / notificationContentHeight);
            c.Rounded({w - 10, 60, 3, viewportHeight}, 1.5f, 0xffffff, .08f * alpha);
            c.Rounded({w - 10, 60 + (viewportHeight - thumb) * notificationScroll / limit, 3, thumb},
                      1.5f, 0xffffff, .4f * alpha);
        }
    }
    void OpenNotificationDetail() {
        if (!notice || !notice->transient || (notice->activate&&!MessagePopup()) || notice->voiceCaption || notificationDetail) return;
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
        if (!hwnd || suppressed || window_layer::Suppressed(hwnd)) return false;
        if(window_layer::enabled && window_layer::ReadContext().foreignForeground)return false;
        const bool waiting = notice && (notice->transient || notice->id != id);
        if (waiting && queued.size() >= static_cast<std::size_t>(MaxReminders)) return false;
        copyFeedback=false;copiedHit=-1;KillTimer(hwnd,CopyFeedbackTimer);
        homeSelectedExplicitly=false;
        const Notice next{id, title, time, false, {}, 0, {}};
        reminders.erase(std::remove_if(reminders.begin(), reminders.end(), [&](const Notice& n) { return n.id == id; }), reminders.end());
        reminders.insert(reminders.begin(), next);
        if (reminders.size() > static_cast<std::size_t>(MaxReminders)) reminders.resize(static_cast<std::size_t>(MaxReminders));
        // Several reminders due together are shown one after another.
        if (waiting) {
            queued.push_back(next);
            queued.back().shown = std::move(shown);
            return true;
        }
        notice = next;
        notice->shown = std::move(shown);
        if (expanded) Expand(false);
        ArmNotice();
        return true;
    }
    const char* NotificationBlockReason() const {
        if (!hwnd || !prefs.enabled) return "stopped";
        if (suppressed || window_layer::Suppressed(hwnd)) return "suppressed";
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
        window_layer::ConfigureIsland(hwnd, AboveApplications(), HideInFullscreen());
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
        copyFeedback=false;copiedHit=-1;KillTimer(hwnd,CopyFeedbackTimer);
        SyncNoticeLayer();
        if (!notice || !hwnd) return;
        StopMessageMotion();
        if(MessagePopup()&&Animations()&&SetTimer(hwnd,MessageFrameTimer,16,nullptr))messageStart=GetTickCount64();
        const UINT duration = notice->transient ? notice->durationMs : NoticeMilliseconds;
        SetTimer(hwnd, NoticeTimer, duration, nullptr);
        PresentNotice(true);
        Activity(duration);
        Animate();
        if(notice&&notice->transient)diag::Log("island-notifications","capsule-start type="+
            (notice->coalesceKey.empty()?std::string("reminder"):notice->coalesceKey)+" durationMs="+std::to_string(duration));
        if (notice) {
            auto shown = std::exchange(notice->shown, {});
            if (shown) shown();
        }
    }
    void PresentNotice(bool present) {
        if (!notice || !notice->transient || notice->presentationActive == present) return;
        notice->presentationActive = present;
        if (notice->presented) notice->presented(present);
        Pulse();
    }
    bool ShowNotification(const IslandNotification& value) {
        if(linkSheet.Active())return false;
        if (!NotificationsAllowed() || value.id.empty() || value.id.size() > 256 || value.title.empty()) return false;
        if (value.requireImmediate && notice) return false;
        if(value.coalesceKey.size()>32)return false;
        const bool message=value.icon=="wechat"||value.icon=="qq"||value.icon=="ai";
        Notice next{value.id, LimitMessage(value.body,message?8192:512), LimitMessage(value.title,message?256:128), true, value.activate,
            GetTickCount64() + 60000, notificationIcons.Load(value.icon,value.app),message?value.icon:value.coalesceKey,
            message?MessageMilliseconds:std::clamp(value.durationMs, 1000u, 60000u), value.presented, false, value.audioLevel, value.audioPlaying,
            value.voiceCaption, value.shown, value.icon == "update"};
        if (value.immediate && (!notice || notice->id != next.id)) {
            // Timed voice reminders show at their scheduled instant. Preserve
            // ordinary content to resume afterwards, without replaying a voice.
            if (notice) {
                PresentNotice(false);
                if (!notice->presented && queued.size() < static_cast<std::size_t>(MaxReminders))
                    queued.push_front(*notice);
                notice.reset();
            }
            notificationDetail = false;
            notificationScroll = notificationContentHeight = 0;
            notice = std::move(next);
            if (expanded) Expand(false);
            ArmNotice();
            return true;
        }
        const auto sameGroup=[&](const Notice& item){return item.transient&&!next.coalesceKey.empty()&&item.coalesceKey==next.coalesceKey;};
        if(!message&&notice&&sameGroup(*notice)&&!notificationDetail){
            queued.erase(std::remove_if(queued.begin(),queued.end(),sameGroup),queued.end());
            PresentNotice(false);
            notice=std::move(next);ArmNotice();return true;
        }
        const auto group=std::find_if(queued.begin(),queued.end(),sameGroup);
        if(!message&&group!=queued.end()){*group=std::move(next);return true;}
        if (notice && notice->transient && notice->id == next.id) {
            next.expiresAt = notice->expiresAt;
            // Refreshing text for the same visible notice retains its lease.
            next.presented = notice->presented;
            next.presentationActive = notice->presentationActive;
            next.audioLevel = notice->audioLevel;
            next.audioPlaying = notice->audioPlaying;
            next.voiceCaption = notice->voiceCaption;
            const bool revised=message&&(notice->title!=next.title||notice->time!=next.time);
            notice=std::move(next);
            // A producer may replace this toast's text without creating a
            // new notification. Keep the original timer and presentation.
            auto shown=std::exchange(notice->shown,{});
            if(revised)notificationScroll=0;
            Place();
            if(revised&&shown)shown();
            return true;
        }
        const auto duplicate = std::find_if(queued.begin(), queued.end(), [&](const Notice& item) {
            return item.transient && item.id == next.id;
        });
        if (duplicate != queued.end()) {
            next.expiresAt = duplicate->expiresAt; *duplicate = std::move(next); return true;
        }
        if (notice) {
            if (queued.size() >= static_cast<std::size_t>(MaxReminders)) return false;
            queued.push_back(std::move(next)); return true;
        }
        notice = std::move(next);
        if (expanded) Expand(false);
        ArmNotice();
        return notice && notice->transient;
    }
    void ClearNotifications() {
        queued.erase(std::remove_if(queued.begin(), queued.end(), [](const Notice& item) { return item.transient; }), queued.end());
        if (notice && notice->transient) DismissNotice();
    }
    void DismissNotice(bool all = false) {
        StopMessageMotion();
        if (!notice) return;
        PresentNotice(false);
        if (notificationDetail) {
            notificationDetail = false;
            notificationScroll = notificationContentHeight = 0;
            Expand(false);
        }
        if(notice->transient)diag::Log("island-notifications","capsule-end type="+
            (notice->coalesceKey.empty()?std::string("reminder"):notice->coalesceKey));
        notice.reset();
        if (hwnd) KillTimer(hwnd, NoticeTimer);
        if (all) queued.clear();
        while (!queued.empty() && queued.front().transient &&
               (queued.front().expiresAt <= GetTickCount64() || !NotificationsAllowed())) queued.pop_front();
        if (!queued.empty() && hwnd && !suppressed) {
            notice = queued.front();
            queued.pop_front();
            ArmNotice();
            return;
        }
        SyncNoticeLayer();
        Activity(LeaveDelay);
        Animate();
    }
    std::vector<IslandPage> Pages() const {
        std::vector<IslandPage> pages;
        pages.push_back(IslandPage::Music);
        if(tools->clipboardEnabled)pages.push_back(IslandPage::Clipboard);
        if(tools->stashEnabled)pages.push_back(IslandPage::Files);
        if (history) pages.push_back(IslandPage::History);
        pages.push_back(IslandPage::Radar);
        if (!reminders.empty()) pages.push_back(IslandPage::Reminder);
        return pages;
    }
    void Dots(float w, float h, float alpha) {
        const auto pages = Pages();
        if (reminders.empty() || pages.size() < 2 || alpha <= .01f) return;
        // Pages run left to right, so the dots do too.
        float x = w / 2 - (static_cast<float>(pages.size()) * 10 + 6) / 2;
        for (std::size_t i = 0; i < pages.size(); ++i) {
            const bool current = pages[i] == page;
            const float dot = current ? 14.f : 5.f;
            canvas->Rounded({x, h - 9, dot, 5}, 2.5f, 0xffffff, alpha * (current ? .85f : .3f));
            x += dot + 5;
        }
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

        constexpr std::uint32_t ink = 0xffffff;
        const auto line = [&](float x1, float y1, float x2, float y2) {
            c.Line(x + x1, y + y1, x + x2, y + y2, ink, .92f * alpha, 1.4f);
        };
        const auto key = std::string_view(entry.icon);
        const bool update = entry.update || key == "update";
        const auto background = update ? 0x5472ed : key == "todo" ? 0x2f8c6a :
            key == "pomodoro" ? 0xc04d53 : key == "countdown" ? 0x8264a5 : 0x6e778d;
        c.Rounded({x, y, 26, 26}, 7, background, .75f * alpha);
        if (update) {
            line(13, 18, 13, 7); line(9, 11, 13, 7); line(13, 7, 17, 11);
        } else if (key == "todo") {
            line(7, 13, 11, 17); line(11, 17, 19, 9);
        } else if (key == "pomodoro") {
            c.AnnularSector(x + 13, y + 13, 5.5f, 7, 0, 360, ink, .92f * alpha);
            line(13, 10, 13, 13); line(13, 13, 16, 13);
        } else if (key == "countdown") {
            c.Rounded({x + 7, y + 8, 12, 11}, 2, ink, .23f * alpha);
            line(8, 11, 18, 11); line(10, 7, 10, 10); line(16, 7, 16, 10);
            line(11, 15, 15, 15);
        } else {
            c.Rounded({x + 9, y + 7, 8, 10}, 4, ink, .92f * alpha);
            line(8, 16, 18, 16); line(12, 19, 14, 19);
        }
    }
    void HistoryView(float w,float h,float alpha) {
        if(!history){inbox.actions.clear();return;}
        inbox.Draw(*canvas,*history,w,h,alpha,viewSlide,view.english,highlight,copiedHit,
                   static_cast<bool>(openHistoryEntry),static_cast<bool>(deleteHistoryEntry),
                   [this](const IslandHistoryEntry& entry,float x,float y,float size,float opacity){
            const auto art=notificationIcons.Load(entry.icon,entry.app);
            if(entry.icon=="ai"){AgentMark(*canvas,art,{x,y,size,size},opacity);return;}
            if(!art||!canvas->ImageBitmap(art,{x,y,size,size},opacity))
                DrawHistoryIcon(entry,x+(size-26)*.5f,y+(size-26)*.5f,opacity);
        });
    }
    // Reminders shown this session, with their live todo state: complete one
    // with its circle, open it in the calendar by clicking the row.
    void ReminderPage(float w, float, float alpha) {
        if (alpha <= .01f) return;
        auto& c = *canvas;
        c.AnnularSector(31, 66, 0, 9, 0, 360, 0xff9f0a, alpha);
        c.Rounded({27.5f, 62, 7, 6}, 2, 0xffffff, alpha);
        c.Rounded({26, 67, 10, 1.6f}, .8f, 0xffffff, alpha);
        c.Text(L"提醒", {48, 55, 120, 22}, 15, 0xffffff, alpha, WidgetTextWeight::Semibold);
        c.Text(L"清空", {w - 66, 58, 44, 18}, 12, 0xffffff, (.5f+.4f*highlight(540))*alpha, WidgetTextWeight::Normal,
               WidgetTextAlign::Right);
        reminderRows.clear();
        const std::size_t rows = std::min<std::size_t>(reminders.size(), 3);
        for (std::size_t i = 0; i < rows; ++i) {
            const auto& entry = reminders[i];
            const auto live = todos.find ? todos.find(entry.id) : std::optional<IslandTodo>{};
            const float y = 83 + static_cast<float>(i) * 44;
            const WidgetRect row{14, y, w - 28, 41};
            reminderRows.push_back(row);
            const std::uint32_t tint = live && live->color ? live->color : 0xffffff;
            c.Rounded(row, 10, tint, (live && live->color ? (live->completed ? .16f : .28f) : .07f) * alpha);
            const auto hot=std::max(highlight(520+static_cast<int>(i)),highlight(500+static_cast<int>(i)));
            if(hot>0)c.Rounded(row,10,0xffffff,.08f*alpha*hot);
            const WidgetRect check{24, y + 11.5f, 18, 18};
            const bool done = live && live->completed;
            if (!live) c.AnnularSector(check.x + 9, check.y + 9, 7.6f, 9, 0, 360, 0xffffff, .25f * alpha);
            else if (done) {
                c.AnnularSector(check.x + 9, check.y + 9, 0, 9, 0, 360, Green, alpha);
                c.Line(check.x + 5, check.y + 9.5f, check.x + 8, check.y + 12.5f, 0xffffff, alpha, 1.8f);
                c.Line(check.x + 8, check.y + 12.5f, check.x + 13.5f, check.y + 6, 0xffffff, alpha, 1.8f);
            } else c.AnnularSector(check.x + 9, check.y + 9, 7.6f, 9, 0, 360, 0xffffff, .75f * alpha);
            const auto title = live ? live->title : entry.title;
            const float textWidth = w - 58 - 28;
            const auto fitted = FitWeightedText(c, title, textWidth, 13.5f, WidgetTextWeight::Semibold);
            c.Text(fitted, {52, y + 3, textWidth, 19}, 13.5f, 0xffffff, (done ? .5f : .95f) * alpha, WidgetTextWeight::Semibold);
            if (done) c.Line(52, y + 13, 52 + std::min(textWidth, c.MeasureText(fitted, 13.5f, WidgetTextWeight::Semibold)), y + 15,
                             0xffffff, .45f * alpha, 1);
            std::wstring detail = live ? (live->time.empty() ? entry.time : live->time) : L"已删除";
            if (live && !live->notes.empty()) detail += (detail.empty() ? L"" : L" · ") + live->notes;
            c.Text(FitWeightedText(c, detail, textWidth, 11.5f, WidgetTextWeight::Normal), {52, y + 22, textWidth, 16}, 11.5f, 0xffffff,
                   .55f * alpha);
        }
        if (reminders.size() > rows)
            c.Text(L"还有 " + std::to_wstring(reminders.size() - rows) + L" 条提醒", {22, 216, w - 44, 14}, 10.5f, 0xffffff,
                   .45f * alpha);
    }
    void SetPage(IslandPage next, int direction = 0) {
        if((next==IslandPage::Clipboard&&!tools->clipboardEnabled)||(next==IslandPage::Files&&!tools->stashEnabled))next=IslandPage::Music;
        if (next == page) return;
        musicFocused=false;
        CancelToolDrag();
        copiedHit=-1;
        homeSelectedExplicitly=next==IslandPage::Music;
        if (!direction) {
            const auto pages = Pages();
            const auto from = std::find(pages.begin(), pages.end(), page), to = std::find(pages.begin(), pages.end(), next);
            direction = to >= from ? 1 : -1;
        }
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
        if(linkSheet.Active())return;
        if(!delta)return;
        if (notificationDetail) {
            const float limit = std::max(0.f, notificationContentHeight - NotificationViewportHeight());
            notificationScroll = std::clamp(notificationScroll - static_cast<float>(delta) * 42.f / WHEEL_DELTA, 0.f, limit);
            if (!animating) Place();
            return;
        }
        if (notice && notice->transient && (!notice->activate||MessagePopup())) { OpenNotificationDetail(); return; }
        POINT local{GET_X_LPARAM(position),GET_Y_LPARAM(position)};
        ScreenToClient(hwnd,&local);
        const float scale=96.f/static_cast<float>(CanvasDpi());
        if (expanded && page == IslandPage::History && !horizontal && local.y*scale>=WorkspaceTop) {
            inbox.Scroll(local.x*scale-viewSlide,-static_cast<float>(delta)*notice_columns::RowStep/WHEEL_DELTA);
            hoverHit=pressed=-1;
            if(!animating)Place();
            return;
        }
        const bool overToolContents=Inside({14,35,width.x-28,height.x-65},local.x*scale,local.y*scale);
        if(expanded&&ToolPage()&&!horizontal&&(overToolContents||toolInteraction.Dragging())){
            const bool files=page==IslandPage::Files;
            auto& offset=files?fileOffset:clipboardOffset;
            const auto size=files?tools->files.size():tools->history.size();
            const auto shown=files?FileColumns(width.target):5;
            const auto limit=size>shown?size-shown:0;
            if(limit||toolInteraction.Dragging()){
                if(delta<0)offset=std::min(limit,offset+1);
                else if(delta>0&&offset)--offset;
                hoverHit=-1;
                if(!toolInteraction.Dragging())toolMotion.Reset();
                PreviewToolDrag();
                if(!animating)Place();
                return;
            }
        }
        if(expanded&&page==IslandPage::Music&&Workspace()&&!horizontal){
            using W=dynamic_island::ExpandedWidget;
            const float pointerX=local.x*scale,pointerY=local.y*scale;
            const auto todo=std::find_if(workspaceWidgets.begin(),workspaceWidgets.end(),[&](const auto& item){
                return item.widget==W::Todos&&Inside(item.rect,pointerX,pointerY);
            });
            if(todo!=workspaceWidgets.end()){
                EnsureTodoRows();
                if(todoRows.size()>4){
                    const float limit=std::max(0.f,static_cast<float>(todoRows.size())*TodoRowHeight-(TodoListBottom-TodoListTop));
                    const float next=std::clamp(todoScroll-static_cast<float>(delta)*36.f/WHEEL_DELTA,0.f,limit);
                    if(next!=todoScroll){todoScroll=next;hoverHit=-1;pressed=-1;if(!animating)Place();}
                    // Consume gestures over an overflowing task card even at
                    // either edge, so they cannot turn into page navigation.
                    return;
                }
            }
        }
        // Over the calendar the wheel turns months; one step per gesture burst.
        if(!horizontal&&expanded&&Workspace()&&local.y*scale>=WorkspaceTop&&
           hoverHit>CalendarDayHit&&hoverHit<=CalendarAreaHit){
            const double now=Seconds();
            if(now-calendarWheelAt>=.28){
                calendarWheelAt=now;
                if(display.calendarStyle==IslandCalendarStyle::ChineseAlmanac){
                    EnsureCalendar();
                    if(const auto next=calendar::AddDays(calendarSelected,delta<0?1:-1);next&&next->year>=1900&&next->year<=2100)
                        SelectCalendarDay(*next);
                }else ShiftCalendarMonth(delta<0?1:-1);
            }
            return;
        }
        const auto pages = Pages();
        if (pages.empty()) return;
        if (!expanded) {
            // The compact capsule always opens its default components view.
            page = pages.front();
            Expand(true);
            return;
        }
        auto it = std::find(pages.begin(), pages.end(), page);
        const auto index = it == pages.end() ? 0 : static_cast<std::ptrdiff_t>(it - pages.begin());
        const auto count = static_cast<std::ptrdiff_t>(pages.size());
        SetPage(pages[static_cast<std::size_t>(((index + (delta < 0 ? 1 : -1)) % count + count) % count)], delta < 0 ? 1 : -1);
    }
    bool Draw(const POINT* screenOrigin=nullptr) {
        const float w = std::clamp(width.x, 1.f, CanvasWidth), h = std::clamp(height.x, 1.f, CanvasHeight);
        drawnWidth = w;
        drawnHeight = h;
        if(!expanded&&width.Settled()&&height.Settled()){
            canvasWidth=480;canvasHeight=260;
        }
        if(expanded&&!notificationDetail){
            const float contentWidth=linkSheet.Active()?ToolPanelWidth(linkSheet.Width()):ToolPage()?ToolPanelWidth():
                page==IslandPage::Radar?ToolPanelWidth(radar::Width):
                page==IslandPage::History?ToolPanelWidth(HistoryWidth):
                page==IslandPage::Reminder?PageWidth:Workspace()?WorkspaceSize().width:ExpandedWidth;
            const float contentHeight=linkSheet.Active()?linkSheet.Height():ToolPage()?ToolHeight:
                page==IslandPage::Radar?radar::Height:
                page==IslandPage::History?HistoryHeight:
                page==IslandPage::Reminder?ReminderHeight:Workspace()?WorkspaceSize().height:ExpandedHeight;
            canvasWidth=std::max(canvasWidth,std::min(CanvasWidth,std::ceil(contentWidth*1.18f)));
            canvasHeight=std::max(canvasHeight,std::min(CanvasHeight,std::ceil(contentHeight*1.18f)));
        }
        if (!canvas->Begin(canvasWidth,canvasHeight,CanvasDpi())) return false;
        if(height.x<=CompactHeight+HoverGrowHeight+1.f)closingLyricRow=false;
        const int hoveredControl=hoverHit>0&&hoverHit!=299?hoverHit:-1;
        if(highlight.current!=hoveredControl){
            highlight.Move(hoveredControl);
            hoverAt=StartFeedback(HoverSeconds);
        }
        highlight.progress=Feedback(hoverAt,HoverSeconds);
        if (view.media.artwork != coverKey) {
            coverKey = view.media.artwork;
            cover = DecodeArtwork(coverKey);
            accent = AlbumAccent(cover);
        }
        const float e = Expansion();
        const float radius = Radius();
        if (Acrylic()) {
            const float paneRadius=shape.x>0?0:radius; // FinishShape applies the attached outline.
            canvas->Rounded({0,0,w,h},paneRadius,0x000000,1.f/255);
            if(hwnd&&screenOrigin)PaintAcrylic(*canvas,hwnd,glass_scope::DynamicIsland,{0,0,w,h},paneRadius,screenOrigin,0,CanvasDpi());
        } else if (shape.x>0) {
            canvas->Rounded({0,0,w,h},0,0x000000,Glass()?1.f/255:1.f);
        } else if (Glass()) {
            // Same as the calendar widget: the material alone, plus a near-invisible
            // fill that keeps blank glass hit-testable.
            canvas->Rounded({0, 0, w, h}, radius, 0x000000, 1.f / 255);
        } else {
            canvas->Rounded({0, 0, w, h}, radius, 0x2a2a2e, 1);
            canvas->Rounded({.75f, .75f, w - 1.5f, h - 1.5f}, radius - .75f, 0x000000, 1);
        }
        if(linkSheet.Active()){
            const float fade=std::clamp((e-.53f)/.47f,0.f,1.f)*std::clamp(pageFade.x,0.f,1.f);
            if(canvas->PushClip({0,0,w,h})){
                linkSheet.Draw(*canvas,w,h,fade,view.english,highlight,pressed,Glass()||Acrylic());
                canvas->PopClip();
            }
            return FinishShape();
        }
        if(copyFeedback){
            const float opacity=std::clamp(1-std::abs(h-34)/30,0.f,1.f)*Feedback(copyAt);
            const float cy=h/2;
            canvas->Line(21,cy,25,cy+4,Green,opacity,1.8f);
            canvas->Line(25,cy+4,32,cy-5,Green,opacity,1.8f);
            canvas->Text(view.english?L"Copied":L"已拷贝",{w-98,cy-10,77,20},12,0xffffff,opacity,
                WidgetTextWeight::Medium,WidgetTextAlign::Right);
            return FinishShape();
        }
        if (notificationDetail && notice) {
            const float collapsed=MessagePopup()?MessageHeight:NoticeHeight;
            const float detailAlpha = std::clamp((h - collapsed) / (PageHeight - collapsed), 0.f, 1.f);
            NoticeView(w, h, 1 - detailAlpha);
            NotificationDetailView(w, h, detailAlpha);
            return FinishShape();
        }
        if (notice && !expanded) { NoticeView(w, h, std::clamp((h - CompactHeight) / ((MessagePopup()?MessageHeight:NoticeHeight) - CompactHeight), 0.f, 1.f)); return FinishShape(); }
        // A tucked island exposes only its empty edge, never artwork or lyrics.
        const float revealed=1-std::clamp(tuck.x*1.4f,0.f,1.f);
        Compact(w, h, std::clamp(1 - e * 3, 0.f, 1.f)*revealed);
        const float openingReveal=std::clamp((e-.55f)/.45f,0.f,1.f);
        // The shell may overshoot and contract again. Content reveals once;
        // reusing that oscillation as opacity made dark print pulse on paper.
        if(Workspace())workspaceReveal=expanded?std::max(workspaceReveal,openingReveal):std::min(workspaceReveal,openingReveal);
        else workspaceReveal=openingReveal;
        const float content = workspaceReveal * std::clamp(pageFade.x, 0.f, 1.f)*revealed;
        // The new page slides in sideways while it fades in.
        const float slide = (1 - std::clamp(pageFade.x, 0.f, 1.f)) * 56 * static_cast<float>(pageDirection);
        canvas->PushClip({0, 0, w, h});
        canvas->PushClip({0,WorkspaceTop,w,std::max(0.f,h-WorkspaceTop)});
        viewSlide = slide;
        canvas->Offset(slide, 0);
        switch (page) {
        case IslandPage::Music: if(Workspace())WorkspaceView(w,h,content);
            else DrawMusicPage(w,content);
            break;
        case IslandPage::Reminder: ReminderPage(w, h, content); break;
        case IslandPage::History: HistoryView(w,h,content*(.64f+.36f*Feedback(historyAt))); break;
        case IslandPage::Radar: radar::Draw(*canvas,w,content,highlight,view.english,previousInterval,Feedback(intervalAt)); break;
        case IslandPage::Clipboard: case IslandPage::Files: ToolsView(w,h,content); break;
        }
        canvas->Offset(0, 0);
        canvas->PopClip();
        canvas->PopClip();
        if(expanded&&!notificationDetail)Navigation(w,workspaceReveal*revealed);
        if (e > .9f&&page!=IslandPage::History) Dots(w, h, content);
        return FinishShape();
    }

    bool FinishShape() {
        if(!canvas->Finish(bitmap))return false;
        const auto scale=static_cast<float>(CanvasDpi())/96.f;
        if(shape.x<=0)return true;
        const float w=drawnWidth*scale,h=drawnHeight*scale;
        const float radius=Radius()*scale,mix=std::clamp(shape.x,0.f,1.f);
        return shapeMask.Apply(bitmap,w,h,radius,mix,scale);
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
        const bool hasNotifications = (notice && notice->transient) ||
            std::any_of(queued.begin(), queued.end(), [](const Notice& item) { return item.transient; });
        if (hasNotifications && !NotificationsAllowed()) ClearNotifications();
        const bool next = FullscreenInFront();
        if (next == suppressed) return;
        suppressed = next;
        if(suppressed)ResetLink();
        if (suppressed) { EndHistorySearch(true);copyFeedback=false;copiedHit=-1;PresentNotice(false); expanded = hoverExpanded = notificationDetail = false; notice.reset(); queued.clear(); SyncNoticeLayer(); WatchOutside(false); SyncPerformance(); Settle(); }  // Leave at once, no animation over a game.
        else Animate();
        Pulse();
    }
    static void CALLBACK ForegroundEvent(HWINEVENTHOOK hook, DWORD, HWND, LONG, LONG, DWORD, DWORD) {
        for(const auto current:instances)
            if(current->foregroundHook==hook&&current->hwnd)PostMessageW(current->hwnd,ForegroundMessage,0,0);
    }

    // --- Lifecycle -----------------------------------------------------------

    bool Start(const widget::Preferences& next, const IslandDisplay& options) {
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
        WNDCLASSEXW wc{sizeof(wc)};
        wc.hInstance = instance;
        wc.lpfnWndProc = Procedure;
        wc.hCursor = LoadCursorW(nullptr, IDC_HAND);
        wc.lpszClassName = ClassName;
        if (!RegisterClassExW(&wc) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) return false;
        expanded = hoverExpanded = hovered = visible = false;
        InvalidateDisplayTiming();
        const DWORD style = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | (display.topmost ? WS_EX_TOPMOST : 0);
        MONITORINFO target{sizeof(target)};
        ReadMonitor(target);
        hwnd = CreateWindowExW(style, ClassName, L"Lens", WS_POPUP,
            target.rcWork.left+(target.rcWork.right-target.rcWork.left)/2,target.rcWork.top,1,1,nullptr,nullptr,instance,this);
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
        if (!display.topmost) SetPropW(hwnd, lume::window_ids::DesktopWidgetProp, reinterpret_cast<HANDLE>(1));
        faceMotion=Animations();
        if (!SetTimer(hwnd, TickTimer, 1000, nullptr)) { Stop(); return false; }
        SyncPerformance();
        instances.push_back(this);
        foregroundHook = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, nullptr, ForegroundEvent, 0, 0,
                                         WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        if(CaptionSurface())SyncNoticeLayer(true);
        suppressed = FullscreenInFront();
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
    // Only visible meters consume samples. The sampler reacquires a fresh
    // baseline after suspension; hidden expanded cards do not keep it warm.
    void SyncPerformance() {
        const bool want = preview != nullptr || (hwnd && (CompactPerformance()||ExpandedPerformance()));
        if (want) {
            performance.SetActive(preview!=nullptr||(window_layer::ContentVisible(hwnd)&&
                (expanded?(!notificationDetail&&page==IslandPage::Music&&ExpandedPerformance()):(!notice&&CompactPerformance()))));
            // A preview may have started sampling before the HWND existed.
            performanceTarget = hwnd;
            if (!performance.Running()) {
                performanceSample.reset();
                performance.Start();
            } else performanceSample = performance.Latest();
        } else {
            performanceTarget = nullptr;
            if (performance.Running()) performance.Stop();
            performanceSample.reset();
        }
    }
    void Stop() {
        ResetLink();
        CancelToolDrag();toolMotion.Reset();toolMotionAt=0;
        if(hwnd)RemovePropW(hwnd,lume::window_ids::FileDropProp);
        fileDrop.Detach();
        fileDropAttached=false;
        draggingFile=false;
        fileDragOver=false;fileArrivalAt=-1;arrivingFiles.clear();stagedCount=0;clipboardRetries=0;
        copyFeedback=false;copiedHit=-1;
        automaticActiveUntil=0;quietClipboardSequence=0;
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
        InvalidateDisplayTiming();
        WatchOutside(false);
        DetachGlass();
        if (foregroundHook) { UnhookWinEvent(foregroundHook); foregroundHook = nullptr; }
        instances.erase(std::remove(instances.begin(),instances.end(),this),instances.end());
        if (hwnd) {
            const auto old = hwnd;
            if(clipboardListening)RemoveClipboardFormatListener(old);
            clipboardListening=false;
            hwnd = nullptr;
            if (GetCapture() == old) ReleaseCapture();
            DestroyWindow(old);
        }
        surface.Release();
        shapeMask.Reset();
        canvas.reset();
        preview.reset();
        notificationIcons.Clear();
        notificationDisplayStatus.clear();
        bitmap = {};
        canvasWidth=480;canvasHeight=260;
        captionLayer=captionFullscreen=transientLayer=false;
        blinkStart=0;pulseInterval=0;ClearLyric();
        expanded = hoverExpanded = hovered = visible = false;
        pressed = hoverHit = -1;
        SettleFeedback();
    }
    static LRESULT CALLBACK OutsideProc(int code, WPARAM w, LPARAM l) {
        if (code == HC_ACTION &&
            (w == WM_LBUTTONDOWN || w == WM_RBUTTONDOWN || w == WM_MBUTTONDOWN)) {
            const POINT point = reinterpret_cast<const MSLLHOOKSTRUCT*>(l)->pt;
            for(const auto current:instances){
                RECT rect{};
                if(current->watchingOutside&&current->hwnd&&!current->menuOpen&&GetWindowRect(current->hwnd,&rect)&&!PtInRect(&rect,point))
                    PostMessageW(current->hwnd,OutsideMessage,0,0);
            }
        }
        return CallNextHookEx(nullptr, code, w, l);
    }
    // The hook exists only while the panel is open and is removed as soon as it
    // collapses, so normal use (and games, which force a collapse) never pay for it.
    void WatchOutside(bool watch) {
        watchingOutside=watch;
        if (watch && !outsideHook) outsideHook = SetWindowsHookExW(WH_MOUSE_LL, OutsideProc, instance, 0);
        if (!watch && outsideHook&&std::none_of(instances.begin(),instances.end(),[](const auto current){return current->watchingOutside;})) {
            UnhookWindowsHookEx(outsideHook);outsideHook=nullptr;
        }
    }
    void Expand(bool next, bool byHover = false) {
        if(!next)ResetLink();
        if(!next)CancelToolDrag();
        if (!next && notificationDetail) { DismissNotice(); return; }
        if (next && notice && notice->transient && (!notice->activate||MessagePopup()) && !notificationDetail) { OpenNotificationDetail(); return; }
        if (!hwnd || expanded == next) return;
        musicFocused=false;
        if(next&&copyFeedback&&tools->clipboardEnabled){page=IslandPage::Clipboard;homeSelectedExplicitly=false;}
        copyFeedback=false;copiedHit=-1;KillTimer(hwnd,CopyFeedbackTimer);SyncNoticeLayer();
        if(!next)SetHistoryDetail(0);
        StopClockFlip();GetLocalTime(&compactData.time);clockFlip.Observe(compactData.time,GetTickCount64(),false);
        if (next && notice && notice->transient && !notificationDetail) ClearNotifications();
        expanded = next;
        if (next) {
            ResetCalendar();
            const auto pages = Pages();
            if (pages.empty()) { expanded = false; return; }
            if (std::find(pages.begin(),pages.end(),page)==pages.end()) page=pages.front();
            pageFade.Snap(1);
        } else {page = IslandPage::Music;homeSelectedExplicitly=false;}
        SyncNoticeLayer();
        hoverExpanded = next && byHover;
        SyncPerformance();
        WatchOutside(next);
        if (!next) Activity(LeaveDelay, false);
        KillTimer(hwnd, CollapseTimer);
        Animate();
        if (act) act(dynamic_island::Action::ExpansionChanged);
    }

    // --- Input -----------------------------------------------------------------

    int Hit(LPARAM l) const {
        const float scale = 96.f / static_cast<float>(CanvasDpi());
        const float x = static_cast<float>(GET_X_LPARAM(l)) * scale, y = static_cast<float>(GET_Y_LPARAM(l)) * scale;
        if (x < 0 || x >= width.x || y < 0 || y >= height.x) return -1;
        if(dynamic_island::MorphShapeDistance(x,y,width.x,height.x,Radius(),shape.x)>0)return -1;
        if(linkSheet.Active()){
            if(Expansion()<.94f||pageFade.x<.92f)return island_link::Sheet::Blank;
            return linkSheet.Hit(x,y,width.x,height.x);
        }
        if(copyFeedback)return 299;
        if(notice&&!expanded){
            if(MessagePopup()){
                if(x>=width.x-43&&y<=38)return 410;
                if(x<59&&notice->activate)return 413;
            }
            return 400;
        }
        if(!expanded&&CompactWidgetsFit(width.x)){
            if(display.leftWidget!=dynamic_island::CompactWidget::None&&x<120)return 600;
            if(display.rightWidget!=dynamic_island::CompactWidget::None&&x>width.x-120)return 601;
        }
        if (notificationDetail) {
            if (Expansion() < .9f) return 412;
            if(MessagePopup()&&notice->activate&&y<53&&x>=14&&x<width.x-60)return 413;
            if (y >= 18 && y < 44 && x >= width.x - 42 && x < width.x - 16) return 410;
            return 412;
        }
        if (!expanded) return 0;
        // A taller destination (e.g. forecast) lowers Expansion() mid-page-change.
        // The stationary tabs must still accept a rapid return without collapsing.
        const bool resizing=Expansion()<.9f;
        if(resizing&&pageFade.x>=.99f)return 0;
        if(y>=2&&y<(page==IslandPage::History?32:29)){
            if(x>=12&&x<40)return 150;
            float next=40;
            if(tools->clipboardEnabled){if(x>=next&&x<next+28)return 151;next+=28;}
            if(tools->stashEnabled){if(x>=next&&x<next+28)return 152;next+=28;}
            if(history){if(x>=next&&x<next+28)return HistoryTabHit;next+=28;}
            if(x>=next&&x<next+28)return radar::Tab;
        }
        if(resizing)return 299;
        if(page==IslandPage::Radar)return radar::Hit(x-viewSlide,y,width.x);
        if(page==IslandPage::History){
            if(width.x>=454&&x>=width.x-42&&y<32)return MusicSettings;
            for(std::size_t i=0;i<inbox.actions.size();++i)
                if(Inside(inbox.actions[i].box,x,y))return HistoryRowHit+static_cast<int>(i);
            return 299;
        }
        if (page == IslandPage::Reminder) {
            if (y >= 54 && y < 78 && x >= width.x - 76) return 540;
            for (std::size_t i = 0; i < reminderRows.size(); ++i) {
                const auto& r = reminderRows[i];
                if (y >= r.y && y < r.y + r.height && x >= r.x && x < r.x + r.width)
                    return (x < 48 ? 500 : 520) + static_cast<int>(i);
            }
            return 299;
        }
        if(ToolPage()){
            for(const auto& hit:toolHits)if(Inside(hit.rect,x,y))return hit.action;
            return 299;
        }
        if(Workspace()){
            for(const auto& hit:workspaceHits){const auto& r=hit.rect;
                if(x>=r.x&&x<r.x+r.width&&y>=r.y&&y<r.y+r.height)return hit.action;
            }
            for(const auto& hit:workspaceWidgets){const auto& r=hit.rect;
                if(editWidget&&hit.widget==dynamic_island::ExpandedWidget::Countdown&&Inside(r,x,y))return WorkspaceEditAction(hit.widget);
            }
            return 0;
        }
        return MusicHit(x-viewSlide,y,width.x);
    }
    void RefreshTools(bool repaint=true) {
        CancelToolDrag();toolMotion.Reset();pressed=hoverHit=-1;
        compactData.files=tools->stashEnabled?static_cast<unsigned>(tools->files.size()):0;
        clipboardOffset=std::min(clipboardOffset,tools->history.size()>5?tools->history.size()-5:0);
        if((page==IslandPage::Clipboard&&!tools->clipboardEnabled)||(page==IslandPage::Files&&!tools->stashEnabled)){
            page=IslandPage::Music;homeSelectedExplicitly=false;pageFade.Snap(1);SyncPerformance();
        }
        if(!hwnd)return;
        if(clipboardListening!=tools->clipboardEnabled){
            if(clipboardListening){RemoveClipboardFormatListener(hwnd);clipboardListening=false;}
            else clipboardListening=AddClipboardFormatListener(hwnd)!=FALSE;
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
                    fileDragOver=false;fileDragCount=0;Hover(false);if(hwnd&&!animating)Place();return;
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
            if(path.empty()||path.size()>32760||GetFileAttributesW(path.c_str())==INVALID_FILE_ATTRIBUTES)continue;
            const auto found=std::find_if(tools->files.begin(),tools->files.end(),[&](const auto& held){
                return CompareStringOrdinal(held.c_str(),-1,path.c_str(),-1,TRUE)==CSTR_EQUAL;
            });
            if(found==tools->files.end()){
                if(tools->files.size()>=32)continue;
                tools->files.push_back(path);
                arrivingFiles.push_back(path);
            }
            accepted=true;
        }
        if(!accepted)return false;
        compactData.files=static_cast<unsigned>(tools->files.size());fileOffset=0;
        if(!arrivingFiles.empty()){
            const auto columns=FileColumns(ToolPanelWidth());
            fileOffset=tools->files.size()>columns?tools->files.size()-columns:0;
        }
        fileDragOver=false;fileDragCount=0;stagedCount=static_cast<unsigned>(paths.size());
        fileArrivalAt=Animations()?Seconds():-1;
        if(fileArrivalAt>=0)SetTimer(hwnd,ToolMotionTimer,16,nullptr);
        SetTimer(hwnd,StageFeedbackTimer,1800,nullptr);
        copiedHit=-1;SyncFileIcons();NotifyTools();OpenFileTray();Activity();Animate();return true;
    }
    void ShowCopyFeedback(int hit=-1) {
        if(linkSheet.Active())return;
        if(!hwnd||suppressed||window_layer::Suppressed(hwnd))return;
        if(expanded)copiedHit=hit;
        else {
            if(!display.autoPopupEnabled||notice)return;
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
        for(const auto other:instances)if(other!=this&&other->tools==tools&&other->hwnd)
            PostMessageW(other->hwnd,ToolsChangedMessage,!save,static_cast<LPARAM>(clipboardSequence));
    }
    void RemoveStaged(std::size_t index){
        if(index>=tools->files.size())return;
        tools->files.erase(tools->files.begin()+static_cast<std::ptrdiff_t>(index));
        compactData.files=static_cast<unsigned>(tools->files.size());copiedHit=-1;stagedCount=0;
        SyncFileIcons();NotifyTools();Activity();Animate();
    }
    void OpenStaged(std::size_t index){
        if(index>=tools->files.size())return;
        const auto path=tools->files[index];
        if(GetFileAttributesW(path.c_str())==INVALID_FILE_ATTRIBUTES){RemoveStaged(index);return;}
        if(tools->openFile)tools->openFile(path);else OpenOrganizerTarget(path);
    }
    void CaptureClipboardText() {
        if(!tools->clipboardEnabled||!clipboardListening||!hwnd)return;
        const auto sequence=GetClipboardSequenceNumber();
        if(sequence&&sequence==lastClipboardSequence)return;
        if(sequence&&(sequence==selfCopySequence||sequence==tools->selfCopySequence)){lastClipboardSequence=sequence;return;}
        IslandClip clip;const auto read=ReadIslandClipboard(hwnd,clip);
        if(read==IslandClipboardRead::Busy){
            if(++clipboardRetries<=25)SetTimer(hwnd,ClipboardRetryTimer,80,nullptr);
            return;
        }
        KillTimer(hwnd,ClipboardRetryTimer);clipboardRetries=0;lastClipboardSequence=sequence;
        if(read==IslandClipboardRead::Excluded)return;
        const bool supported=read==IslandClipboardRead::Ready;
        if(supported&&tools->Remember(std::move(clip))){
            clipboardOffset=0;NotifyTools(false,sequence);
            // A fresh copy is immediately actionable at the first row. Keep
            // reorder animation for user drags, without overlapping new rows.
            if(page==IslandPage::Clipboard)toolMotion.Reset();
        }
        copiedHit=-1;
        const bool previousSequence = quietClipboardSequence && sequence == quietClipboardSequence;
        if(display.autoPopupEnabled&&!previousSequence&&!expanded&&supported&&!notice&&NotificationsAllowed())ShowCopyFeedback();
        if(visible&&expanded&&page==IslandPage::Clipboard&&!animating)Place();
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
        const std::vector<LumeWidgetMenu::Action> actions{
            {view.english?L"Open":L"打开",1,true},
            {view.english?L"Copy":L"复制",2,true},
            {view.english?L"Cut":L"剪切",3,true},
            {view.english?L"Remove from tray":L"移出暂存",4,true}};
        menuOpen=true;KillTimer(hwnd,CollapseTimer);
        const auto chosen=LumeWidgetMenu::ShowItems(hwnd,point,actions,true);
        menuOpen=false;
        if(index>=tools->files.size())return;
        if(chosen==1)OpenStaged(index);
        else if(chosen==2||chosen==3)CopyFiles({tools->files[index]},3100+static_cast<int>(index),chosen==3?DROPEFFECT_MOVE:DROPEFFECT_COPY);
        else if(chosen==4)RemoveStaged(index);
    }
    void FileMenu() {
        if(!tools->stashEnabled)return;
        POINT at{};GetCursorPos(&at);
        std::vector<LumeWidgetMenu::Action> actions;
        actions.push_back({view.english?L"Copy all files":L"复制全部暂存文件",1,!tools->files.empty()});
        actions.push_back({view.english?L"Clear file tray":L"清空暂存（不删除文件）",2,!tools->files.empty()});
        for(std::size_t i=0;i<tools->files.size();++i)actions.push_back({std::filesystem::path(tools->files[i]).filename().wstring(),static_cast<UINT>(100+i),true});
        if(tools->files.empty())actions.push_back({view.english?L"Drop files onto the island":L"将文件拖到灵动岛即可暂存",0,false});
        menuOpen=true;const auto command=LumeWidgetMenu::ShowItems(hwnd,at,actions);menuOpen=false;
        if(command==2){tools->files.clear();compactData.files=0;stagedCount=0;SyncFileIcons();NotifyTools();Activity();if(page==IslandPage::Files)Place();else Animate();return;}
        std::vector<std::wstring> chosen;
        if(command==1)chosen=tools->files;
        else if(command>=100&&command<100+tools->files.size())chosen.push_back(tools->files[command-100]);
        CopyFiles(chosen);
    }
    void SyncReadMarkers(){
        for(const auto mirror:instances)if(mirror!=this&&mirror->inbox.read==inbox.read&&
           mirror->hwnd&&mirror->visible&&mirror->expanded&&!mirror->animating){
            mirror->pressed=mirror->hoverHit=-1;mirror->Place();
        }
    }
    void Click(int hit) {
        if(linkSheet.Active()){ClickLink(hit);return;}
        if(hit==299){
            if(copyFeedback&&tools->clipboardEnabled){page=IslandPage::Clipboard;homeSelectedExplicitly=false;pageFade.Snap(1);Expand(true);}
            return;
        }
        if(hit==radar::Tab){SetPage(IslandPage::Radar);return;}
        if(page==IslandPage::Radar&&hit==radar::RefreshHit){
            if(radar::Refresh()){Activity();Place();}
            return;
        }
        if(page==IslandPage::Radar&&hit>=radar::FirstChoice&&hit<radar::RefreshHit){
            previousInterval=radar::Read().interval;
            if(radar::ChangeInterval(radar::Intervals[static_cast<std::size_t>(hit-radar::FirstChoice)]))
                intervalAt=StartFeedback();
            Activity();Place();return;
        }
        if(page==IslandPage::Radar&&(hit==radar::FirstRow||hit==radar::FirstRow+1)){
            const auto target=hit==radar::FirstRow?L"https://aihot.news/codex-reset":L"https://aihot.news/antigravity-reset";
            ShellExecuteW(hwnd,L"open",target,nullptr,nullptr,SW_SHOWNORMAL);
            return;
        }
        if(hit==FocusMusicHit||(hit==150&&musicFocused)){
            musicFocused=hit==FocusMusicHit;
            hoverHit=-1;pageFade.Snap(0);pageFade.target=1;
            SyncPerformance();Animate();return;
        }
        if(hit==150){SetPage(IslandPage::Music);return;}
        if(hit==151){SetPage(IslandPage::Clipboard);return;}
        if(hit==152){SetPage(IslandPage::Files);return;}
        if(hit==HistoryTabHit&&history){
            if(page==IslandPage::History){SetHistoryDetail(0);inbox.listScroll=0;Place();}
            else SetPage(IslandPage::History);
            return;
        }
        if(page==IslandPage::History&&history&&hit>=HistoryRowHit){
            using Kind=notice_columns::Kind;
            const auto index=static_cast<std::size_t>(hit-HistoryRowHit);
            if(index>=inbox.actions.size())return;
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
        if(hit==202){tools->history.clear();clipboardOffset=0;copiedHit=-1;NotifyTools();Place();return;}
        if(hit==203){tools->files.clear();fileOffset=0;compactData.files=0;stagedCount=0;SyncFileIcons();NotifyTools();Place();return;}
        if(hit==204){CopyFiles(tools->files,hit);return;}
        if(hit>=3200&&hit<3232){RemoveStaged(static_cast<std::size_t>(hit-3200));return;}
        if(hit>=ClipboardDeleteFirst&&hit<ClipboardDeleteFirst+static_cast<int>(IslandClipboardMaxLimit)){
            const auto index=static_cast<std::size_t>(hit-ClipboardDeleteFirst);
            if(index<tools->history.size()){
                tools->history.erase(tools->history.begin()+static_cast<std::ptrdiff_t>(index));
                copiedHit=-1;NotifyTools();Activity();Place();
            }
            return;
        }
        if(hit>=ClipboardItemFirst&&hit<ClipboardItemFirst+static_cast<int>(IslandClipboardMaxLimit)){
            const auto index=static_cast<std::size_t>(hit-ClipboardItemFirst);
            if(index<tools->history.size())CopyEntry(*tools->history[index],hit);
            return;
        }
        if(hit>=3100&&hit<3100+32){
            const auto index=static_cast<std::size_t>(hit-3100);
            OpenStaged(index);
            return;
        }
        if(hit>=WorkspaceEditFirst&&hit<WorkspaceEditFirst+7){
            if(editWidget)editWidget(static_cast<dynamic_island::ExpandedWidget>(hit-WorkspaceEditFirst),hwnd);
            return;
        }
        if(hit>CalendarDayHit&&hit<=CalendarDayHit+31){EnsureCalendar();SelectCalendarDay({calendarYear,calendarMonth,hit-CalendarDayHit});return;}
        if(hit==CalendarPrevHit||hit==CalendarNextHit){ShiftCalendarMonth(hit==CalendarNextHit?1:-1);return;}
        if(hit==CalendarTodayHit){CalendarToday();return;}
        if(hit==CalendarAreaHit)return;
        if(hit==720){if(todos.edit&&(!todos.writable||todos.writable()))todos.edit({},today);return;}
        if(hit==700||hit==701){if(act)act(hit==700?dynamic_island::Action::Focus:dynamic_island::Action::CancelFocus);return;}
        if(hit>=810&&hit<810+TodoVisibleHitSlots){
            const auto found=std::find_if(workspaceHits.begin(),workspaceHits.end(),[&](const auto& value){return value.action==hit;});
            if(found!=workspaceHits.end()&&found->todo&&todos.edit&&(!todos.writable||todos.writable()))todos.edit(found->todo->id,today);
            return;
        }
        if(hit>=800&&hit<800+TodoVisibleHitSlots){
            const auto found=std::find_if(workspaceHits.begin(),workspaceHits.end(),[&](const auto& value){return value.action==hit;});
            if(found==workspaceHits.end()||!found->todo||!todos.toggle||(todos.writable&&!todos.writable()))return;
            const auto id=found->todo->id;
            // Resolve the current task again; store notifications can replace a row.
            const auto rows=todos.forDay?todos.forDay(today):std::vector<IslandTodo>{};
            const auto task=std::find_if(rows.begin(),rows.end(),[&](const auto& value){return value.id==id;});
            if(task!=rows.end()){const auto current=*task;todos.toggle(current);Place();}
            return;
        }
        if(hit==600||hit==601){
            using W=dynamic_island::CompactWidget;
            const auto choice=hit==600?display.leftWidget:display.rightWidget;
            if(choice==W::Files){FileMenu();return;}
            // Readouts share the capsule's normal expand action. Opening a
            // settings manager requires the explicit context-menu command.
            Expand(!expanded);
            return;
        }
        if(hit==413&&MessagePopup()&&notice->activate){
            auto activate=notice->activate;DismissNotice();activate();return;
        }
        if (hit == 400) {
            if(MessagePopup()){OpenNotificationDetail();return;}
            if (notice && notice->transient) {
                if (notice->activate) {
                    const auto activate = notice->activate;
                    DismissNotice();
                    activate();
                } else OpenNotificationDetail();
                return;
            }
            // The reminder page lists every reminder, including any still queued.
            DismissNotice(true);
            if (!reminders.empty()) {
                page = IslandPage::Reminder;
                pageFade.Snap(1);
                Expand(true);
            }
            return;
        }
        if (hit == 410) { BeginMessageExit(); return; }
        if (hit == 412) return;
        if (hit == 540) { reminders.clear(); Expand(false); Animate(); return; }
        if (hit >= 500 && hit < 520 + MaxReminders) {
            const auto index = static_cast<std::size_t>(hit >= 520 ? hit - 520 : hit - 500);
            if (index >= reminders.size()) return;
            const auto id = reminders[index].id;
            if (hit >= 520) { if (todos.openTask) todos.openTask(id); return; }
            if (const auto live = todos.find ? todos.find(id) : std::optional<IslandTodo>{}; live && todos.toggle) {
                todos.toggle(*live);
                Place();
            }
            return;
        }
        if (hit == 0) { Expand(!expanded); return; }
        if (!act) return;
        using dynamic_island::Action;
        switch (hit) {
        case 1: act(Action::Previous); break;
        case 2: act(Action::Toggle); break;
        case 3: act(Action::Next); break;
        case MusicLike: if(MusicEnabled(hit))act(Action::ToggleFavorite); break;
        case MusicRepeat: if(MusicEnabled(hit))act(Action::CycleRepeat); break;
        case MusicSettings: act(page==IslandPage::History?Action::NotificationSettings:Action::Settings); break;
        default: break;
        }
    }
    void Menu(POINT at,bool editCountdown) {
        Gdiplus::GdiplusStartupInput input;
        ULONG_PTR token = 0;
        if (Gdiplus::GdiplusStartup(&token, &input, nullptr) != Gdiplus::Ok) return;
        menuOpen = true;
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
        menuOpen = false;
        Gdiplus::GdiplusShutdown(token);
        if(setCompactStyle&&command>=faceFirst&&command<faceFirst+static_cast<UINT>(IslandFace::Count)){
            setCompactStyle(static_cast<IslandFace>(command-faceFirst),display.timeFont);
            return;
        }
        if(setCompactStyle&&command>=fontFirst&&command<fontFirst+static_cast<UINT>(IslandTimeFont::Count)){
            setCompactStyle(display.face,static_cast<IslandTimeFont>(command-fontFirst));
            return;
        }
        using dynamic_island::Action;
        switch (command) {
        case 7: if (act) act(Action::MaterialNone); break;
        case 8: if (act) act(Action::MaterialLiquid); break;
        case 9: if (act) act(Action::MaterialFrosted); break;
        case LumeWidgetMenu::AcrylicCommand: if (act) act(Action::MaterialAcrylic); break;
        case 11: if (act) act(Action::Settings); break;
        case 12: if(editWidget)editWidget(dynamic_island::ExpandedWidget::Countdown,hwnd);break;
        case 1: if (act) act(Action::Close); break;  // May stop this window.
        default:
            if (hwnd && expanded && !hovered) SetTimer(hwnd, CollapseTimer, 3500, nullptr);
            break;
        }
    }
    void SyncHoverExpansion() {
        if(!hwnd)return;
        KillTimer(hwnd,HoverTimer);
        if(display.hoverExpand&&hovered&&!expanded&&!suppressed&&!menuOpen&&(!notice||!notice->transient))
            SetTimer(hwnd,HoverTimer,SnapIslandHoverDelay(display.hoverDelayMs),nullptr);
    }
    void Hover(bool inside) {
        if(!inside&&(draggingFile||toolInteraction.Dragging()))return;
        if (inside == hovered) return;
        hovered = inside;
        if (inside) {
            KillTimer(hwnd, CollapseTimer);
            SyncHoverExpansion();
        } else {
            KillTimer(hwnd, HoverTimer);
            hoverHit = -1;
            // Collapse after leaving: quickly when opened by hover, otherwise after a pause.
            if (expanded) SetTimer(hwnd, CollapseTimer, hoverExpanded ? 450 : 3500, nullptr);
            Activity(LeaveDelay, false);
        }
        Animate();
    }

    static LRESULT CALLBACK Procedure(HWND hwnd, UINT message, WPARAM w, LPARAM l) {
        auto* self = reinterpret_cast<Impl*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
        if (message == WM_NCCREATE) {
            self = static_cast<Impl*>(reinterpret_cast<CREATESTRUCTW*>(l)->lpCreateParams);
            self->hwnd = hwnd;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
        }
        if (!self) return DefWindowProcW(hwnd, message, w, l);
        if(message==desktop_level::Message()) {
            self->CheckForeground();
            if(!self->suppressed&&!window_layer::Suppressed(hwnd)) {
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
        case WM_CANCELMODE:
            self->CancelToolDrag();
            if(window_layer::Suppressed(hwnd)) {
                self->ResetLink();
                self->suppressed=true;
                self->PresentNotice(false);
                self->copyFeedback=false;self->copiedHit=-1;self->notice.reset();self->queued.clear();self->SyncNoticeLayer();
                self->expanded=self->hoverExpanded=self->notificationDetail=false;self->WatchOutside(false);
                self->DetachGlass();self->StopClock();self->Pulse();
                self->performance.SetActive(false);
                ForgetAcrylicWindow(hwnd);
            }
            return 0;
        case ForegroundMessage: self->CheckForeground(); return 0;
        case LinkChangedMessage:self->UpdateLinkTargets();return 0;
        case PerformanceMessage:
            if (!self->performanceTarget.load()) return 0;  // a late sample after shutdown
            self->performanceSample = self->performance.Latest();
            // Warming a collapsed expanded-widget is data-only. Compact
            // meters and the visible performance page still repaint normally.
            if (self->visible && !self->animating &&
                (self->expanded ? (!self->notificationDetail&&self->page==IslandPage::Music&&self->ExpandedPerformance()) :
                                  (!self->notice&&self->CompactPerformance()))) self->Place();
            return 0;
        case PlayerIconMessage:
            if(self->playerIcon.Complete()&&self->visible&&!self->animating)self->Place();
            return 0;
        case FileIconMessage:
            if(self->fileIconTarget.load()&&self->visible&&self->expanded&&self->page==IslandPage::Files&&!self->animating)self->Place();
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
            self->clock.Consumed();
            if (self->animating) self->Frame();
            return 0;
        case WM_MOUSEWHEEL: self->Wheel(GET_WHEEL_DELTA_WPARAM(w),false,l); return 0;
        // Tilting the wheel or swiping sideways on a touchpad: right moves to the next page.
        case WM_MOUSEHWHEEL: self->Wheel(-GET_WHEEL_DELTA_WPARAM(w),true,l); return 0;
        case OutsideMessage: if (!self->menuOpen) self->Expand(false); return 0;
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
            return 0;
        }
        case WM_TIMER:
            switch (w) {
            case LinkExpiryTimer:
                KillTimer(hwnd,LinkExpiryTimer);
                if(self->linkSheet.Active())self->CloseLink();
                return 0;
            case CopyFeedbackTimer:
                if(self->pressed==299&&GetCapture()==hwnd)return 0;
                KillTimer(hwnd,CopyFeedbackTimer);self->copyFeedback=false;self->copiedHit=-1;self->SyncNoticeLayer();self->Animate();return 0;
            case ClipboardRetryTimer:
                KillTimer(hwnd,ClipboardRetryTimer);self->CaptureClipboardText();return 0;
            case ToolMotionTimer:
                if(self->fileArrivalAt<0||Seconds()-self->fileArrivalAt>.42){
                    KillTimer(hwnd,ToolMotionTimer);self->fileArrivalAt=-1;self->arrivingFiles.clear();
                }
                if(self->expanded&&self->page==IslandPage::Files&&!self->animating)self->Place();return 0;
            case StageFeedbackTimer:
                KillTimer(hwnd,StageFeedbackTimer);self->stagedCount=0;
                if(self->expanded&&self->page==IslandPage::Files&&!self->animating)self->Place();return 0;
            case ToolReorderTimer:
                if(self->toolInteraction.Dragging()&&(GetAsyncKeyState(VK_ESCAPE)&0x8000)){self->EndToolDrag(false);return 0;}
                if(const int direction=self->ToolScrollDirection();direction&&Seconds()-self->toolScrollAt>=.16){
                    auto& offset=self->page==IslandPage::Clipboard?self->clipboardOffset:self->fileOffset;
                    if(direction<0)--offset;else ++offset;
                    self->toolScrollAt=Seconds();self->PreviewToolDrag();
                }
                if(self->expanded&&self->ToolPage()&&!self->animating)self->Place();
                else if(!self->expanded||!self->ToolPage())KillTimer(hwnd,ToolReorderTimer);
                return 0;
            case TickTimer:
                // The playback pulse already draws compact captions. Hidden
                // surfaces have stopped sampling in WM_CANCELMODE. Keep only
                // the reminder tick and recover even if the foreground hook missed a change.
                if (window_layer::balancedIdle && (window_layer::Suppressed(hwnd) ||
                    (self->captionFullscreen&&!self->expanded&&!self->suppressed))) {
                    // Fullscreen lyrics repaint on their own pulse, without the usual data refresh.
                    if(self->visible && !self->suppressed) GetLocalTime(&self->compactData.time);
                    if (self->act) self->act(dynamic_island::Action::Tick);
                    return 0;
                }
                self->SyncPerformance();
                self->compactData.Refresh();
                // Align the next update to the local second, even after sleep or a busy UI frame.
                if(!SetTimer(hwnd,TickTimer,1005u-self->compactData.time.wMilliseconds,nullptr))
                    SetTimer(hwnd,TickTimer,1000,nullptr);
                self->compactData.files=static_cast<unsigned>(self->tools->files.size());
                self->TickClockFlip();
                self->TickFace();
                if(self->visible&&!self->animating)self->Place();
                self->CheckForeground();
                if (const auto now = Today(); now != self->today) {
                    self->today = now;
                    self->todoCacheValid = false;
                    self->todoScroll = 0;
                    self->calendarInfo.clear();
                    if (self->visible && !self->animating) self->Place();
                }
                // Other topmost windows may have covered the island.
                if (self->act) self->act(dynamic_island::Action::Tick);
                return 0;
            case AnimationTimer: self->Frame(); return 0;
            case ContentTimer: self->ContentTick(); return 0;
            case ClockFlipTimer:
                if(!self->ClockFlipShown()){self->StopClockFlip();return 0;}
                if(!self->clockFlip.Active(GetTickCount64()))self->StopClockFlip();
                if(!self->animating)self->Place();
                return 0;
            case BarsTimer:
                if(self->blinkStart&&self->FaceShown()&&GetTickCount64()-self->blinkStart>=240){
                    self->blinkStart=0;
                    self->Pulse();
                    if(!self->animating)self->Place();
                    return 0;
                }
                if (!self->BarsShown()) {
                    // Commit the final caption even when audio could not start.
                    if (self->notice && self->notice->voiceCaption && !self->animating) self->Place();
                    self->pulseInterval=0;KillTimer(hwnd, BarsTimer);
                }
                else if(self->LyricLayoutChanged())self->Animate();  // Cue boundaries can pass between media updates.
                else if (!self->animating) self->Place();  // A running animation already redraws.
                return 0;
            case HoverTimer:
                KillTimer(hwnd, HoverTimer);
                if (self->display.hoverExpand&&self->hovered&&!self->suppressed&&!self->menuOpen&&
                    (!self->notice||!self->notice->transient)) self->Expand(true, true);
                return 0;
            case CollapseTimer:
                KillTimer(hwnd, CollapseTimer);
                if (!self->hovered&&!self->linkSheet.Active()&&!self->noticeSearch) self->Expand(false);
                return 0;
            case MessageFrameTimer:self->StepMessage();return 0;
            case NoticeTimer:
                KillTimer(hwnd, NoticeTimer);
                if(self->notificationDetail&&self->MessagePopup())return 0;
                if (self->hovered && self->notice && !self->MessagePopup()) SetTimer(hwnd, NoticeTimer, 2500, nullptr);
                else self->BeginMessageExit();
                return 0;
            case IdleTimer:
                KillTimer(hwnd, IdleTimer);
                self->SyncIdleTimer();
                self->Animate();
                return 0;
            default: break;
            }
            break;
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
            if (self->pressed >= 0) SetCapture(hwnd);
            if(self->linkSheet.Active()&&!self->animating)self->Place();
            return 0;
        case WM_MOUSEMOVE: {
            if(self->sizingColumns&&GetCapture()==hwnd){
                self->inbox.Resize(self->width.x,self->ToolPoint(l).x);
                SetCursor(LoadCursorW(nullptr,IDC_SIZEWE));self->Place();return 0;
            }
            if(self->pressed==MusicSeek&&GetCapture()==hwnd){self->Scrub(l);return 0;}
            if((w&MK_LBUTTON)&&GetCapture()==hwnd&&
               ((self->pressed>=ClipboardItemFirst&&self->pressed<ClipboardItemFirst+static_cast<int>(IslandClipboardMaxLimit))||
                (self->pressed>=3100&&self->pressed<3132))&&
               (std::abs(GET_X_LPARAM(l)-self->pressPoint.x)>=GetSystemMetrics(SM_CXDRAG)||
                std::abs(GET_Y_LPARAM(l)-self->pressPoint.y)>=GetSystemMetrics(SM_CYDRAG))){
                if(!self->toolInteraction.Dragging())self->BeginToolDrag(l);
            }
            if(self->toolInteraction.Dragging()){
                if(!(w&MK_LBUTTON)){self->EndToolDrag(false);return 0;}
                self->toolPointer=self->ToolPoint(l);
                RECT client{};GetClientRect(hwnd,&client);
                const POINT point{GET_X_LPARAM(l),GET_Y_LPARAM(l)};
                if(self->toolDragPage==IslandPage::Files&&!PtInRect(&client,point)){
                    self->DragStagedOutside();return 0;
                }
                self->PreviewToolDrag();SetCursor(LoadCursorW(nullptr,IDC_SIZEALL));
                if(!self->animating)self->Place();
                return 0;
            }
            self->Hover(true);
            const auto hit = self->Hit(l);
            SetCursor(LoadCursorW(nullptr,self->DividerHit(hit)?IDC_SIZEWE:(island_link::Sheet::Action(hit)||radar::Interactive(hit)||hit==150||hit==151||hit==152||hit==HistoryTabHit||
                (hit>=1&&hit<=MusicSettings)||hit==FocusMusicHit||
                (self->page==IslandPage::History&&hit>=HistoryRowHit&&hit<HistoryRowHit+static_cast<int>(self->inbox.actions.size()))||
                (hit==400&&self->notice&&(self->notice->update||self->MessagePopup()))||hit==410||hit==413||hit==414||
                hit==202||hit==203||hit==204||
                (hit>=3100&&hit<3232)||(hit>=ClipboardItemFirst&&hit<ClipboardItemFirst+static_cast<int>(IslandClipboardMaxLimit))||
                (hit>=ClipboardDeleteFirst&&hit<ClipboardDeleteFirst+static_cast<int>(IslandClipboardMaxLimit))||
                (hit>=WorkspaceEditFirst&&hit<WorkspaceEditFirst+7))?IDC_HAND:IDC_ARROW));
            if (self->hoverHit != hit) {
                self->hoverHit = hit;
                if (!self->animating) self->Place();
            }
            TRACKMOUSEEVENT tracking{sizeof(tracking), TME_LEAVE, hwnd, 0};
            TrackMouseEvent(&tracking);
            return 0;
        }
        case WM_MOUSELEAVE: self->Hover(false); return 0;
        case WM_LBUTTONUP: {
            if(self->sizingColumns){self->sizingColumns=false;self->pressed=-1;if(GetCapture()==hwnd)ReleaseCapture();return 0;}
            if(self->toolInteraction.Dragging()){
                self->toolPointer=self->ToolPoint(l);self->PreviewToolDrag();
                const auto point=self->ToolPoint(l);
                self->EndToolDrag(Inside({14,35,self->width.x-28,self->height.x-65},point.x,point.y));
                return 0;
            }
            const auto hit = self->pressed;
            if(hit==MusicSeek&&GetCapture()==hwnd){
                self->Scrub(l);
                self->ClearLyric();
                self->pressed=-1;ReleaseCapture();
                if(self->expanded&&!self->notificationDetail&&self->page==IslandPage::Music&&
                   !self->Workspace()&&self->MusicEnabled(hit)){
                    // Hold the requested point while the player publishes its new clock.
                    self->scrubUntil=GetTickCount64()+1800;
                    self->seekHandler(self->view.media,self->view.media.duration*self->scrubFraction);
                }
                if(!self->animating)self->Place();
                return 0;
            }
            const bool clicked = GetCapture() == hwnd && hit >= 0 && self->Hit(l) == hit &&
                self->pressedPhone==self->linkSheet.DeviceAt(hit);
            self->pressed = -1;
            if (GetCapture() == hwnd) ReleaseCapture();
            if (clicked) self->Click(hit);
            return 0;
        }
        case WM_CAPTURECHANGED: {
            self->sizingColumns=false;
            const bool dragging=self->toolInteraction.Dragging();self->CancelToolDrag();self->pressed=-1;
            if(dragging&&self->visible&&!self->animating)self->Place();return 0;
        }
        case WM_KEYDOWN:
            if(w==VK_ESCAPE&&self->linkSheet.Active()){self->CloseLink();return 0;}
            if(w==VK_ESCAPE&&self->toolInteraction.Dragging()){self->EndToolDrag(false);return 0;}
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
            self->InvalidateDisplayTiming();
            self->dpi = HIWORD(w);
            self->SyncFileIcons();
            if(self->canvas)self->Animate();
            return 0;
        case WM_DISPLAYCHANGE:
            self->InvalidateDisplayTiming();
            self->Place();
            return 0;
        case WM_SETTINGCHANGE:
            self->faceMotion=Animations();
            if(!self->faceMotion)self->SettleFeedback();
            self->Pulse();
            self->InvalidateDisplayTiming();
            if(w==SPI_SETDESKWALLPAPER && self->Acrylic())InvalidateAcrylicWallpaper();
            break;
        case LumeAcrylicChangedMessage:
            if(self->Acrylic()&&!self->suppressed&&!self->animating)self->Place();
            return 0;
        case WM_CLOSE: if (self->act) self->act(dynamic_island::Action::Close); return 0;
        case WM_NCDESTROY:
            ForgetAcrylicWindow(hwnd);
            if (!self->display.topmost) desktop_level::Forget(hwnd);
            RemovePropW(hwnd, lume::window_ids::DesktopWidgetProp);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            if (self->hwnd == hwnd) self->hwnd = nullptr;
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
    for(const auto island:IslandWindow::Impl::instances)
        if(island->hwnd&&(island->linkEnabled!=available||island->linkSheet.TracksDevices()))
            PostMessageW(island->hwnd,LinkChangedMessage,0,0);
}
IslandWindow::IslandWindow(HINSTANCE i, Act act, std::function<bool()> allow, EditWidget edit)
    : impl_(std::make_unique<Impl>(i, std::move(act), std::move(allow), std::move(edit))) {}
IslandWindow::~IslandWindow() = default;
void IslandWindow::SetSeekHandler(SeekHandler value){impl_->seekHandler=std::move(value);}
void IslandWindow::SetCompactStyleHandler(CompactStyleHandler value){impl_->setCompactStyle=std::move(value);}
void IslandWindow::SetToolsData(std::shared_ptr<IslandToolsData> value){
    if(!value)return;
    impl_->tools=std::move(value);impl_->clipboardOffset=impl_->fileOffset=0;
    impl_->RefreshTools();
    if(impl_->hwnd&&!impl_->animating)impl_->Place();
}
void IslandWindow::RefreshTools(){impl_->RefreshTools();}
std::optional<performance::Snapshot> IslandWindow::PerformanceReading() const { return impl_->performanceSample; }
bool IslandWindow::Start(const widget::Preferences& p, const IslandDisplay& d) { return impl_->Start(p, d); }
void IslandWindow::SetMonitor(const IslandMonitor& monitor) {
    if(impl_->targetMonitor&&*impl_->targetMonitor==monitor)return;
    impl_->targetMonitor=monitor;
    impl_->InvalidateDisplayTiming();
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
    if(previous.material==IslandMaterial::Acrylic&&d.material!=IslandMaterial::Acrylic)ForgetAcrylicWindow(impl_->hwnd);
    impl_->StopClockFlip();
    const bool startAutoHide = d.autoHide && !previous.autoHide;
    if (!impl_->Start(impl_->prefs, d)) {
        // A layering change destroys the window before creating the new one:
        // bring the previous window back so the island does not vanish.
        if (!impl_->hwnd) impl_->Start(impl_->prefs, previous);
        else impl_->display = previous;
        return false;
    }
    if (startAutoHide || d.shape!=previous.shape || d.size!=previous.size || d.material!=previous.material ||
        d.compactTimeEnabled!=previous.compactTimeEnabled || d.face!=previous.face || d.timeFont!=previous.timeFont)
        impl_->Activity();  // Show changed appearance briefly before tucking again.
    if(d.hoverExpand!=previous.hoverExpand||d.hoverDelayMs!=previous.hoverDelayMs){
        impl_->SyncHoverExpansion();
        if(!d.hoverExpand&&impl_->hoverExpanded){
            impl_->hoverExpanded=false;
            if(impl_->expanded&&!impl_->hovered)SetTimer(impl_->hwnd,CollapseTimer,3500,nullptr);
        }
    }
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
    const bool changed=old.session!=next.session||old.id!=next.id||old.app!=next.app||
        old.title!=next.title||old.artist!=next.artist||
        (!old.neteaseSongId.empty()&&!next.neteaseSongId.empty()&&old.neteaseSongId!=next.neteaseSongId);
    if(changed||!next.canSeek||std::abs(next.position-next.duration*impl_->scrubFraction)<1.5)
        impl_->scrubUntil=0;
    if(changed&&impl_->pressed>=1&&impl_->pressed<=Impl::MusicSeek){
        impl_->pressed=-1;
        if(impl_->hwnd&&GetCapture()==impl_->hwnd)ReleaseCapture();
    }
    const bool toggled=old.playing!=next.playing;
    if(!impl_->expanded&&impl_->SingleLine()&&impl_->CompactPlaying()!=(next.available&&next.playing)){
        impl_->mediaFrom=impl_->MediaMix();
        impl_->mediaFadeAt=impl_->StartFeedback(.16);
    }
    if(!impl_->notice&&!impl_->copyFeedback&&!impl_->linkSheet.Active()&&next.available){
        if(changed&&had)impl_->trackAt=impl_->StartFeedback();
        if(toggled&&impl_->expanded)impl_->playAt=impl_->StartFeedback();
        if(old.artwork!=next.artwork)impl_->artAt=impl_->StartFeedback();
    }
    const bool resized=dynamic_island::HasLyrics(old)!=dynamic_island::HasLyrics(next)||
        (impl_->HasCompactWidgets()&&old.title.empty()!=next.title.empty());
    const bool layerChanged=impl_->CaptionPlayback()!=(next.playing&&dynamic_island::HasLyrics(next))||
        old.lyricsFullscreen!=next.lyricsFullscreen;
    const auto now=GetTickCount64();
    const bool seek=old.positionKnown&&next.positionKnown&&
        (std::abs(impl_->Position()-next.position)>=dynamic_island::LyricStepBack||
         (!next.playing&&next.position+.12<old.position));
    if(changed||seek||old.lyricOffsetMs!=next.lyricOffsetMs||!dynamic_island::HasLyrics(next))impl_->ClearLyric();
    else if(toggled){
        if(!next.playing){impl_->pausedAt=now;impl_->lyricChanged=0;impl_->lyricFrom.clear();impl_->lyricAnimatedInk=false;}
        else if(impl_->pausedAt){impl_->liveSince+=now-impl_->pausedAt;impl_->pausedAt=0;}
    }
    impl_->view = std::move(view);
    impl_->mediaAt = now;
    if (!impl_->hwnd) return;
    impl_->playerIcon.Select(impl_->hwnd,PlayerIconMessage,impl_->view.media.available?impl_->view.media.app:std::string{});
    if(layerChanged){
        impl_->SyncNoticeLayer();
        impl_->CheckForeground();
    }
    impl_->Pulse();
    // A new track or a play/pause change briefly brings a tucked island out.
    if (changed || toggled) {
        const bool titleOnly=impl_->playerIcon.NetEase()&&!impl_->view.media.positionKnown&&!impl_->view.media.playing;
        impl_->AutomaticActivity(titleOnly?12000:IdleDelay,false);
    }
    if (had != impl_->HasMedia()||resized||layerChanged||impl_->LyricLayoutChanged()||
        (toggled&&impl_->SingleLine())||((changed||toggled)&&impl_->display.autoHide)) impl_->Animate();
    else if (impl_->visible && !impl_->animating && !IsIconic(impl_->hwnd) &&
             !(window_layer::balancedIdle&&impl_->pulseInterval&&!impl_->expanded)) impl_->Place();
}
void IslandWindow::Expand(bool expanded) { impl_->Expand(expanded); }
void IslandWindow::SetTodoSource(IslandTodoSource source) {
    impl_->todos=std::move(source);impl_->todoCacheValid=false;impl_->todoScroll=0;
}
void IslandWindow::SetHistorySource(std::shared_ptr<const std::vector<IslandHistoryEntry>> history,
                                    std::function<bool(std::uint64_t)> openEntry,
                                    std::function<void(std::uint64_t)> deleteEntry,ReadMarkers read,std::array<int,3> limits) {
    if(read)impl_->inbox.read=std::move(read);
    const bool similar = impl_->history == history && impl_->inbox.limits==limits &&
        static_cast<bool>(impl_->deleteHistoryEntry) == static_cast<bool>(deleteEntry);
    impl_->openHistoryEntry = std::move(openEntry);
    impl_->deleteHistoryEntry = std::move(deleteEntry);
    if (similar) return;
    if(!history)impl_->EndHistorySearch(true);
    impl_->inbox.limits=limits;
    impl_->inbox.Update(history.get(),impl_->history.get());
    impl_->history = std::move(history);
    if (impl_->page == IslandPage::History) {
        impl_->pressed = -1;
        impl_->hoverHit = -1;
        if (!impl_->history) { impl_->SetPage(IslandPage::Music); return; }
    }
    if (impl_->hwnd && impl_->visible && impl_->expanded && !impl_->animating) impl_->Place();
}
void IslandWindow::SetWeather(dynamic_island::Weather value) {
    impl_->weather = std::move(value);
    // A running animation consumes the latest data on its next display frame.
    if (impl_->hwnd && impl_->visible && !impl_->animating) impl_->Place();
}
void IslandWindow::RefreshTodos() {
    impl_->todoCacheValid = false;
    if (impl_->hwnd && impl_->visible && !impl_->animating && impl_->expanded && (impl_->page == IslandPage::Reminder || impl_->Workspace())) impl_->Place();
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
    const auto selected=[=](const auto& n){
        return n.transient&&((qq&&n.coalesceKey=="qq")||(wechat&&n.coalesceKey=="wechat")||(ai&&n.coalesceKey=="ai"));
    };
    auto& q=impl_->queued;
    q.erase(std::remove_if(q.begin(),q.end(),selected),q.end());
    if(impl_->notice&&selected(*impl_->notice))impl_->DismissNotice();
}
HWND IslandWindow::Handle() const { return impl_->hwnd; }
bool IslandWindow::Expanded() const { return impl_->expanded; }
bool IslandWindow::Shown() const { return impl_->hwnd && impl_->visible; }
WidgetBitmap IslandWindow::Frame() const { return impl_->bitmap; }
IslandPreviewFrame IslandWindow::Preview(const IslandDisplay& display,bool expanded,float advanceSeconds) {
    if(!impl_->preview) {
        impl_->preview=std::make_unique<Impl>(impl_->instance,Act{});
        auto& sample=impl_->preview->view.media;
        sample.available=true;sample.playing=true;sample.title=L"Forest";sample.artist=L"Lens";
        sample.position=35;sample.duration=180;sample.energy=.35f;
        sample.spectrum={.3f,.45f,.7f,.5f,.8f,.6f,.4f,.55f,.7f,.45f,.6f,.35f,.5f,.8f,.65f,.4f};
        wchar_t executable[32768]{};
        if(GetModuleFileNameW(nullptr,executable,32768)) {
            const auto file=std::filesystem::path(executable).parent_path()/L"ui/assets/island-preview/cover.png";
            std::ifstream input(file,std::ios::binary|std::ios::ate);
            if(input&&input.tellg()>0&&input.tellg()<100000) {
                const auto size=static_cast<DWORD>(input.tellg());std::vector<BYTE> bytes(size);input.seekg(0);
                if(input.read(reinterpret_cast<char*>(bytes.data()),size)) {
                    DWORD count=0;
                    if(CryptBinaryToStringA(bytes.data(),size,CRYPT_STRING_BASE64|CRYPT_STRING_NOCRLF,nullptr,&count)) {
                        std::string encoded(count,'\0');
                        if(CryptBinaryToStringA(bytes.data(),size,CRYPT_STRING_BASE64|CRYPT_STRING_NOCRLF,encoded.data(),&count)) {
                            if(!encoded.empty()&&encoded.back()=='\0')encoded.pop_back();
                            sample.artwork="data:image/png;base64,"+encoded;
                        }
                    }
                }
            }
        }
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
    if(first||advanceSeconds<=0||!Impl::Animations()) {
        p.width.Snap(p.width.target);p.height.Snap(p.height.target);p.shape.Snap(p.shape.target);p.previewScale.Snap(p.previewScale.target);
    } else {
        const float advance=std::clamp(advanceSeconds,.001f,.05f);
        const int steps=static_cast<int>(std::ceil(advance/(Impl::TrajectoryStepMs/1000)));
        const float dt=advance/static_cast<float>(steps);
        const auto width=MotionParameters(0,display),height=MotionParameters(1,display),shape=MotionParameters(5,display);
        for(int i=0;i<steps;++i) {
            p.width.Step(dt,width.stiffness,width.damping);p.height.Step(dt,height.stiffness,height.damping);
            p.shape.Step(dt,shape.stiffness,shape.damping);p.previewScale.Step(dt,shape.stiffness,shape.damping);
        }
    }
    const bool moving=!p.width.Settled()||!p.height.Settled()||
        std::abs(p.shape.x-p.shape.target)>.001f||std::abs(p.shape.v)>.005f||
        std::abs(p.previewScale.x-p.previewScale.target)>.001f||std::abs(p.previewScale.v)>.005f;
    if(!moving){p.width.Snap(p.width.target);p.height.Snap(p.height.target);p.shape.Snap(p.shape.target);p.previewScale.Snap(p.previewScale.target);}
    if(!p.Draw())return {};
    IslandPreviewFrame result;result.width=static_cast<unsigned>(p.Px(p.drawnWidth));result.height=static_cast<unsigned>(p.Px(p.drawnHeight));
    result.cornerRadius=p.Radius()*p.ScaleFactor();result.accent=p.accent;
    result.shapeMix=std::clamp(p.shape.x,0.f,1.f);result.topOffset=8*p.ScaleFactor()*(1-result.shapeMix);
    result.contentScale=static_cast<float>(p.CanvasDpi())/96.f;
    result.animating=moving;
    if(result.width>p.bitmap.width||result.height>p.bitmap.height)return {};
    result.pixels.width=result.width;result.pixels.height=result.height;
    result.pixels.pixels.resize(static_cast<std::size_t>(result.width)*result.height);
    for(unsigned y=0;y<result.height;++y)
        std::copy_n(p.bitmap.pixels.data()+static_cast<std::size_t>(y)*p.bitmap.width,result.width,
                    result.pixels.pixels.data()+static_cast<std::size_t>(y)*result.width);
    return result;
}
void IslandWindow::ReleasePreview(){impl_->preview.reset();impl_->SyncPerformance();}
std::wstring IslandWindow::CompactReadings(){
    impl_->compactData.Refresh();impl_->compactData.files=static_cast<unsigned>(impl_->tools->files.size());
    impl_->performanceSample=impl_->performance.Latest();
    auto rows=nlohmann::json::array();
    for(int i=1;i<static_cast<int>(dynamic_island::CompactWidget::Count);++i){
        const auto value=ReadCompact(static_cast<dynamic_island::CompactWidget>(i),impl_->compactData,impl_->weather,impl_->performanceSample,impl_->view.english);
        rows.push_back({{"id",i},{"text",text::Utf8(value.text)},{"secondary",text::Utf8(value.secondary)},
            {"available",value.available},{"progress",value.progress?nlohmann::json(*value.progress):nlohmann::json(nullptr)}});
    }
    const auto result=rows.dump(-1,' ',true);return {result.begin(),result.end()};
}
void IslandWindow::Settle() { impl_->Settle(); }
}
namespace lume::platform::windows {
std::shared_ptr<const WidgetBitmap> DecodeMediaArtwork(const std::string& value) { return DecodeArtwork(value); }
}
