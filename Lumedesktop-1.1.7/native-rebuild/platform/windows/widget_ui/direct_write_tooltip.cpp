#include "platform/windows/widget_ui/direct_write_tooltip.h"
namespace lume::platform::windows::direct_write_tooltip {
extern "C" bool lens_dwrite_tooltip(HWND);
bool Attach(HWND tooltip){return lens_dwrite_tooltip(tooltip);}
}
