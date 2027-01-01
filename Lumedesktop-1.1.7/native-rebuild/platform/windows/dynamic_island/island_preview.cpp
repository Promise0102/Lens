#include "platform/windows/dynamic_island/island_preview.h"
#include "platform/windows/material/acrylic_background.h"
#include "platform/windows/material/glass_scope.h"
#include "material-shader-bytecode.h"

namespace lume::platform::windows {
namespace {
struct Bytes { const void* data; std::size_t size; };
struct Path { const wchar_t* data; std::size_t size; };
struct Image { const std::uint32_t* data; std::size_t size; unsigned width,height; };
struct Frame { Image image; unsigned material; float radius,mix,offset,scale; AcrylicSettings acrylic; };
using Pixels = void(*)(void*,const std::uint32_t*,unsigned,unsigned);
using Text = void(*)(void*,const char*,std::size_t);
extern "C" {
void* lens_preview_new(const Bytes (*)[3]) noexcept;
void lens_preview_free(void*) noexcept;
void lens_preview_render(void*,const Frame*,Path,void*,Pixels) noexcept;
void lens_preview_artwork(Bytes,void*,Pixels) noexcept;
void lens_preview_url(Image,bool,void*,Text) noexcept;
bool lens_preview_write(Image,Path) noexcept;
void lens_preview_cover(void*,Text) noexcept;
}
void CopyPixels(void* out,const std::uint32_t* pixels,unsigned w,unsigned h) noexcept {
    auto& image=*static_cast<WidgetBitmap*>(out);
    try {
        image.pixels.assign(pixels,pixels+std::size_t(w)*h);
        image.width=w; image.height=h;
    } catch (...) { image={}; }
}
void CopyText(void* out,const char* data,std::size_t size) noexcept {
    try {static_cast<std::string*>(out)->assign(data,size);}catch (...) {}
}
Image Borrow(const WidgetBitmap& image) {return {image.pixels.data(),image.pixels.size(),image.width,image.height};}
}
IslandPreviewRenderer::IslandPreviewRenderer() {
    namespace bytes=lume_material_bytecode;
    const Bytes shaders[]={{bytes::vertex,sizeof(bytes::vertex)},{bytes::liquid,sizeof(bytes::liquid)},
                           {bytes::frosted,sizeof(bytes::frosted)}};
    impl_=lens_preview_new(&shaders);
}
IslandPreviewRenderer::~IslandPreviewRenderer(){lens_preview_free(impl_);}
WidgetBitmap IslandPreviewRenderer::Render(const IslandPreviewFrame& fg,const IslandDisplay& display,const std::wstring& file) {
    const Frame frame{{fg.pixels.pixels.data(),fg.pixels.pixels.size(),fg.width,fg.height},
        static_cast<unsigned>(display.material),fg.cornerRadius,fg.shapeMix,fg.topOffset,fg.contentScale,
        display.material==IslandMaterial::Acrylic?AcrylicSettingsFor(glass_scope::DynamicIsland):AcrylicSettings{}};
    WidgetBitmap output;
    lens_preview_render(impl_,&frame,{file.data(),file.size()},&output,CopyPixels);
    return output;
}
std::shared_ptr<const WidgetBitmap> DecodeMediaArtwork(const std::string& value) {
    WidgetBitmap image;
    lens_preview_artwork({value.data(),value.size()},&image,CopyPixels);
    return image.width?std::make_shared<WidgetBitmap>(std::move(image)):nullptr;
}
std::string IslandPreviewRenderer::SampleCover() {
    std::string data;
    lens_preview_cover(&data,CopyText);
    return data;
}
std::string IslandPreviewRenderer::PngDataUrl(const WidgetBitmap& image) {
    std::string data;
    lens_preview_url(Borrow(image),false,&data,CopyText);
    return data;
}
std::string IslandPreviewRenderer::JpegDataUrl(const WidgetBitmap& image) {
    std::string data;
    lens_preview_url(Borrow(image),true,&data,CopyText);
    return data;
}
bool IslandPreviewRenderer::WritePng(const WidgetBitmap& image,const std::wstring& path) {
    return lens_preview_write(Borrow(image),{path.data(),path.size()});
}
}
