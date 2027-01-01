#include "core/desktop_icons/desktop_icons_store.h"
#include "core/widget/widget_bridge.h"

namespace lume::desktop_icons {
namespace wire=widget::bridge;
static_assert(sizeof(Preferences)==12 && MaxPreferencesBytes==4096);
extern "C" {
bool lens_icons_encode(const Preferences*,wire::Sink);
bool lens_icons_decode(wire::Str,Preferences*);
LoadState lens_icons_load(const wire::Files*,wire::Str,Preferences*);
bool lens_icons_save(const wire::Files*,wire::Str,const Preferences*);
}
bool Encode(const Preferences& p,std::string& output){
    return lens_icons_encode(&p,wire::To(output));
}
bool Decode(std::string_view text,Preferences& output){
    return lens_icons_decode(wire::Text(text),&output);
}
LoadedPreferences PreferencesStore::Load(const std::string& path)const{
    LoadedPreferences result;
    const auto files=wire::Port(files_);
    result.state=lens_icons_load(&files,wire::Text(path),&result.value);
    return result;
}
bool PreferencesStore::Save(const std::string& path,const Preferences& value){
    const auto files=wire::Port(files_);
    return lens_icons_save(&files,wire::Text(path),&value);
}
}
