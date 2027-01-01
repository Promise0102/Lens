#pragma once
#include <windows.h>
#include <objidl.h>
#include <gdiplus.h>
#include <memory>
#include <string>
#include <string_view>

namespace lume::platform::windows::ui_font {
// One policy for native component labels and their measuring/editing paths.
// A mixed Chinese label uses YaHei UI as a whole to preserve shaping/spacing.
extern "C" {
bool lens_font_chinese(const wchar_t*,size_t);
const wchar_t* lens_font_family(const wchar_t*,size_t);
void lens_font_resolve(const wchar_t*,wchar_t*);
}
inline bool IsChinese(std::wstring_view text) {
    return lens_font_chinese(text.data(),text.size());
}
inline bool Available(const wchar_t* family) {
    LOGFONTW request{};
    request.lfCharSet = DEFAULT_CHARSET;
    if (wcsncpy_s(request.lfFaceName, family, _TRUNCATE) != 0) return false;
    HDC dc = CreateCompatibleDC(nullptr);
    if (!dc) return false;
    bool found = false;
    EnumFontFamiliesExW(dc, &request,
        [](const LOGFONTW*, const TEXTMETRICW*, DWORD, LPARAM data) -> int {
            *reinterpret_cast<bool*>(data) = true;
            return 0;
        }, reinterpret_cast<LPARAM>(&found), 0);
    DeleteDC(dc);
    return found;
}
inline std::wstring Resolve(const wchar_t* preferred) {
    wchar_t name[LF_FACESIZE]{};
    lens_font_resolve(preferred,name);
    return name;
}
inline const wchar_t* Family(std::wstring_view text = {}) {
    return lens_font_family(text.data(),text.size());
}
inline std::unique_ptr<Gdiplus::Font> GdiPlus(const wchar_t* preferred, float size,
                                            int style = Gdiplus::FontStyleRegular) {
    for (const auto name : {preferred, Family(), Family(L"中文")}) {
        Gdiplus::FontFamily family(name);
        if (family.GetLastStatus() != Gdiplus::Ok || !family.IsStyleAvailable(style)) continue;
        auto font = std::make_unique<Gdiplus::Font>(&family, size, style, Gdiplus::UnitPixel);
        if (font->GetLastStatus() == Gdiplus::Ok) return font;
    }
    auto font = std::make_unique<Gdiplus::Font>(Gdiplus::FontFamily::GenericSansSerif(), size,
                                              style, Gdiplus::UnitPixel);
    return font->GetLastStatus() == Gdiplus::Ok ? std::move(font) : nullptr;
}
}
