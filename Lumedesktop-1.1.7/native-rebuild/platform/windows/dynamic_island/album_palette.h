#pragma once
#include "platform/windows/widget_ui/widget_canvas.h"

namespace lume::platform::windows {
inline constexpr std::uint32_t NoCoverAccent=0xd8d8d8;
extern "C" std::uint32_t lens_album_accent(const std::uint32_t*,std::size_t,unsigned,unsigned) noexcept;
inline std::uint32_t AlbumAccent(const std::shared_ptr<const WidgetBitmap>& cover){
    return cover?lens_album_accent(cover->pixels.data(),cover->pixels.size(),cover->width,cover->height):NoCoverAccent;
}
} // namespace lume::platform::windows
