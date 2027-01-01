#include "core/application_settings/bridge.h"
namespace lume::application_settings {
namespace {
using namespace bridge;
struct Manifest {
    Str status,version,error,url,sha;
    std::uint64_t size;
};
extern "C" {
int lens_settings_compare(Str,Str);
bool lens_settings_official(Str);
bool lens_settings_manifest(Str,Str,Str,Str,void*,bool(*)(void*,const Manifest*));
}
}
std::optional<int> CompareVersions(std::string_view left,std::string_view right) noexcept {
    const auto order=lens_settings_compare(Text(left),Text(right));
    if (order==2) return {};
    return order;
}
bool IsOfficialUpdateUrl(std::string_view url) noexcept {
    return lens_settings_official(Text(url));
}
ManifestResult EvaluateManifest(std::string_view body,std::string_view current) noexcept {
    ManifestResult result;
    if (!lens_settings_manifest(Text(body),Text(current),Text(NativeRuntime),Text(NativeChannel),&result,
        [](void* ctx,const Manifest* m) noexcept {
            try {
                *static_cast<ManifestResult*>(ctx)={{m->status.Copy(),m->version.Copy(),0},m->error.Copy(),
                    {m->url.Copy(),m->sha.Copy(),m->size}};
                return true;
            } catch (...) { return false; }
        })) return {{"error",{},0},"update-manifest",{}};
    return result;
}
}
