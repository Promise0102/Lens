#pragma once
#include "platform/windows/widget_ui/widget_canvas.h"
#include <array>
#include <memory>
#include <string_view>

namespace lume::platform::windows {
namespace island_icon {
using Bitmap=std::shared_ptr<const WidgetBitmap>;
struct Key {const char* data;std::size_t size;};
using Emit=void(*)(void*,const std::uint32_t*,unsigned,unsigned);
extern "C" {
unsigned lens_notice_icon(std::uint32_t*,Key,const wchar_t*,std::size_t,bool,void*,Emit) noexcept;
void lens_compact_icon(std::uint32_t*,unsigned,void*,Emit) noexcept;
}
inline void Copy(void* out,const std::uint32_t* data,unsigned w,unsigned h) noexcept {
    try {
        auto image=std::make_shared<WidgetBitmap>();
        image->width=w; image->height=h;
        image->pixels.assign(data,data+std::size_t(w)*h);
        *static_cast<Bitmap*>(out)=std::move(image);
    } catch (...) {}
}
}
// Rust selects canonical identities and records both successful and missing icons.
// The UI thread keeps shared bitmap handles for in-flight toasts and canvas caches.
class NotificationIconCache final {
public:
    static constexpr std::size_t Capacity=17;
    explicit NotificationIconCache(bool local=true):local_(local){}
    island_icon::Bitmap Load(std::string_view key,std::wstring_view app={}) {
        island_icon::Bitmap image;
        const auto index=island_icon::lens_notice_icon(&attempted_,{key.data(),key.size()},app.data(),app.size(),
            local_,&image,island_icon::Copy);
        if(index>=bitmaps_.size())return {};
        if(image)bitmaps_[index]=std::move(image);
        return bitmaps_[index];
    }
    void Clear(){bitmaps_={};attempted_=0;}
private:
    std::array<island_icon::Bitmap,Capacity> bitmaps_{};
    std::uint32_t attempted_=0;
    bool local_;
};
} // namespace lume::platform::windows
