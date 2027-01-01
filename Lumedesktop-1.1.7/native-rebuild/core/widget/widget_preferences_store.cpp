#include "core/widget/widget_bridge.h"
namespace lume::widget {
using namespace bridge;
extern "C" {
LoadState lens_widget_load(const Files*,Str,Preferences*,Limits);
bool lens_widget_save(const Files*,Str,const Preferences*,Limits);
}
LoadedPreferences PreferencesStore::Load(const std::string& path)const{
    LoadedPreferences result{Defaults(limits_),LoadState::Fresh};
    const auto io=Port(files_);
    result.state=lens_widget_load(&io,Text(path),&result.value,limits_);
    return result;
}
bool PreferencesStore::Save(const std::string& path,const Preferences& p){
    const auto io=Port(files_);
    return lens_widget_save(&io,Text(path),&p,limits_);
}
}
