#pragma once
#include <windows.h>
#include <shellapi.h>
#include <shlobj.h>

namespace lume::platform::windows {
// QUNS_BUSY/APP describe global application activity. The caller separately
// determines fullscreen protection on the island's target display and checks
// the input desktop before showing content.
extern "C" bool lens_notice_display(int,bool);
inline bool AllowIslandNotificationState(QUERY_USER_NOTIFICATION_STATE state, bool protectedOnTarget) {
    static_assert(QUNS_BUSY==2 && QUNS_ACCEPTS_NOTIFICATIONS==5 && QUNS_APP==7);
    return lens_notice_display(static_cast<int>(state),protectedOnTarget);
}
} // namespace lume::platform::windows
