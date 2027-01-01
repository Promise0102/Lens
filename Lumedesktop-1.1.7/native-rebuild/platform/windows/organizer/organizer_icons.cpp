#include "platform/windows/organizer/organizer_icons.h"
#include "platform/windows/shell_location.h"
#include "platform/windows/organizer/organizer_icon_client.h"
#include <utility>

namespace lume::platform::windows {
namespace {
using Pixels=std::shared_ptr<const WidgetBitmap>;
using Notify=OrganizerIconCache::Notify;
struct Host {
    OrganizerIconCache::Loader loader;
    std::atomic_bool cancelled{false};
};
struct Cache;
struct Wide {const wchar_t* data;std::size_t length;};
struct Paths {const Wide* data;std::size_t count;};
struct Image {Pixels* handle;unsigned width,height;std::size_t length,capacity;};
struct Api {
    bool (*shell)(Wide) noexcept;
    void (*cancel)(Host*,bool) noexcept;
    OrganizerIconExtractor* (*open)(Host*) noexcept;
    void (*close)(OrganizerIconExtractor*) noexcept;
    Image (*load)(Host*,OrganizerIconExtractor*,Wide,unsigned) noexcept;
    void (*release)(Pixels*) noexcept;
    void (*copy)(const Pixels*,Pixels*) noexcept;
    void (*post)(const Notify*) noexcept;
    void (*forget)(Notify*) noexcept;
};
static_assert(sizeof(Api)==72 && sizeof(Image)==32 && sizeof(Wide)==16 && sizeof(Paths)==16);
static_assert(MaxIconPaths==256);
extern "C" {
unsigned lens_organizer_icon_pixels(unsigned) noexcept;
Cache* lens_organizer_cache_new(const Api*,Host*,bool,std::size_t) noexcept;
void lens_organizer_cache_free(Cache*) noexcept;
bool lens_organizer_cache_set(Cache*,Paths,Notify*,unsigned) noexcept;
bool lens_organizer_cache_retry(Cache*) noexcept;
void lens_organizer_cache_find(const Cache*,Wide,Pixels*) noexcept;
std::size_t lens_organizer_cache_count(const Cache*) noexcept;
void lens_organizer_cache_suspend(Cache*,Paths,bool) noexcept;
unsigned lens_organizer_cache_workers() noexcept;
}
const Api api{
    [](Wide path) noexcept {return IsDockShellTarget({path.data,path.length});},
    [](Host* host,bool value) noexcept {host->cancelled=value;},
    [](Host* host) noexcept -> OrganizerIconExtractor* {
        try {return host->loader ? nullptr : new OrganizerIconExtractor();}
        catch (...) {return nullptr;}
    },
    [](OrganizerIconExtractor* extractor) noexcept {delete extractor;},
    [](Host* host,OrganizerIconExtractor* extractor,Wide path,unsigned size) noexcept -> Image {
        try {
            const std::wstring key(path.data,path.length);
            Pixels pixels;
            if (host->loader) pixels=host->loader(key,host->cancelled,size);
            else if (extractor) pixels=extractor->Read(key,host->cancelled,size);
            if (!pixels) return {};
            return {new Pixels(pixels),pixels->width,pixels->height,pixels->pixels.size(),pixels->pixels.capacity()};
        } catch (...) {return {};}
    },
    [](Pixels* p) noexcept {delete p;},
    [](const Pixels* value,Pixels* out) noexcept {*out=*value;},
    [](const Notify* notify) noexcept {try {(*notify)();} catch (...) {}},
    [](Notify* p) noexcept {delete p;},
};
std::vector<Wide> Borrow(const std::vector<std::wstring>& paths) {
    std::vector<Wide> result;
    result.reserve(paths.size());
    for (const auto& path:paths) result.push_back({path.data(),path.size()});
    return result;
}
}

unsigned OrganizerIconPixelsForDpi(unsigned dpi) {return lens_organizer_icon_pixels(dpi);}
struct OrganizerIconCache::Impl {
    // The cache joins its Rust worker before releasing the native loader.
    Host host;
    std::unique_ptr<Cache,decltype(&lens_organizer_cache_free)> cache;
    Impl(Loader loader,bool keepRecent,std::size_t maxWanted)
        :host{std::move(loader)},cache(lens_organizer_cache_new(&api,&host,keepRecent,maxWanted),lens_organizer_cache_free){}
};
OrganizerIconCache::OrganizerIconCache(Loader loader,bool keepRecent,std::size_t maxWanted)
    :impl_(std::make_unique<Impl>(std::move(loader),keepRecent,maxWanted)){}
OrganizerIconCache::~OrganizerIconCache()=default;
bool OrganizerIconCache::SetPaths(const std::vector<std::wstring>& paths,Notify notify,unsigned pixelSize) {
    const auto view=Borrow(paths);
    return lens_organizer_cache_set(impl_->cache.get(),{view.data(),view.size()},
        notify ? new Notify(std::move(notify)) : nullptr,pixelSize);
}
bool OrganizerIconCache::RetryMissing(){return lens_organizer_cache_retry(impl_->cache.get());}
std::shared_ptr<const WidgetBitmap> OrganizerIconCache::Find(const std::wstring& path)const {
    Pixels result;
    lens_organizer_cache_find(impl_->cache.get(),{path.data(),path.size()},&result);
    return result;
}
std::size_t OrganizerIconCache::CachedPaths()const{return lens_organizer_cache_count(impl_->cache.get());}
void OrganizerIconCache::Suspend(){lens_organizer_cache_suspend(impl_->cache.get(),{},false);}
void OrganizerIconCache::SuspendExcept(const std::vector<std::wstring>& paths) {
    const auto view=Borrow(paths);
    lens_organizer_cache_suspend(impl_->cache.get(),{view.data(),view.size()},true);
}
void OrganizerIconCache::Stop(){lens_organizer_cache_suspend(impl_->cache.get(),{},true);}
unsigned OrganizerIconCache::ActiveWorkers(){return lens_organizer_cache_workers();}
}
