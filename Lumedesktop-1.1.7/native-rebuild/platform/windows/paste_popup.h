#pragma once
#include <windows.h>
#include <cstddef>
#include <memory>
#include <string>
#include <vector>

namespace lume::platform::windows {
struct PasteAppearance {
    int position=0; // Caret, pointer, monitor centre, bottom centre, bottom right.
    int material=0; // Solid, liquid glass, frosted glass, acrylic.
    int offsetX=0;
    int offsetY=0;
    int radius=15;        // DIP, 0..28
    int fontSize=13;      // DIP, 11..18
    int width=316;        // DIP, 260..480
    int opacity=85;       // Backdrop only, 20..100 percent
    int accent=0x6769ee;  // Selected row, RGB
};
// UI-thread presentation only. Input, history and the paste action are owned
// by the caller. selected is global, equal to the list size if unselected.
class PastePopup final {
public:
    PastePopup() noexcept;
    ~PastePopup();
    PastePopup(const PastePopup&)=delete;
    PastePopup& operator=(const PastePopup&)=delete;
    bool Show(HWND foreground,HWND focus,const std::vector<std::wstring>& newestFirst,std::size_t selected,
              const PasteAppearance& look={});
    void Hide();
private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};
}
