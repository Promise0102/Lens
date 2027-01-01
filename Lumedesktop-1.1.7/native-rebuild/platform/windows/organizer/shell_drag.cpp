#include "platform/windows/organizer/shell_drag.h"
#include "platform/windows/lume_window_ids.h"
#include <ole2.h>

namespace lume::platform::windows {
namespace {
struct Wide { const wchar_t* data; std::size_t length; };
struct Keys { const wchar_t* shelf; const wchar_t* receiver; };
struct Destination { bool desktop,organizer,program; };
constexpr Keys properties{lume::window_ids::DesktopShelfProp,lume::window_ids::FileDropProp};
static_assert(sizeof(Wide)==16 && sizeof(Keys)==16 && sizeof(Destination)==3 && sizeof(DragOutResult)==8);
extern "C" Destination lens_organizer_destination(POINT,Keys) noexcept;
extern "C" DragOutResult lens_organizer_drag_out(HWND,const Wide*,std::size_t,Keys,bool,DWORD) noexcept;

DragOutResult Drag(HWND source,const std::vector<std::wstring>& paths,bool desktop,DWORD allowed) {
    std::vector<Wide> names;
    names.reserve(paths.size());
    for (const auto& path : paths) names.push_back({path.data(),path.size()});
    return lens_organizer_drag_out(source,names.data(),names.size(),properties,desktop,allowed);
}
}
bool OverDesktop(POINT screen) { return lens_organizer_destination(screen,properties).desktop; }
bool OverOrganizer(POINT screen) { return lens_organizer_destination(screen,properties).organizer; }
bool OverProgram(POINT screen) { return lens_organizer_destination(screen,properties).program; }
DWORD DragPathsOut(HWND source,const std::vector<std::wstring>& paths) {
    return Drag(source,paths,false,DROPEFFECT_COPY|DROPEFFECT_LINK).effect;
}
DWORD DragPathsOutWithEffect(HWND source,const std::vector<std::wstring>& paths,DWORD allowed) {
    return Drag(source,paths,false,allowed).effect;
}
DragOutResult DragPathsOutToDesktop(HWND source,const std::vector<std::wstring>& paths) {
    return Drag(source,paths,true,DROPEFFECT_COPY|DROPEFFECT_LINK);
}
}
