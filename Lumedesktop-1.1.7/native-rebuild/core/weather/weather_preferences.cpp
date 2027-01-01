#include "core/weather/weather_settings_bridge.h"
namespace lume::weather {
using namespace bridge;
using widget::bridge::Port;
using widget::bridge::Files;
extern "C" {
bool lens_weather_preferences_decode(Str,Target);
bool lens_weather_preferences_encode(const Settings*,Sink);
widget::LoadState lens_weather_preferences_load(const Files*,Str,Target);
bool lens_weather_preferences_save(const Files*,Str,const Settings*);
}
bool DecodePreferences(const std::string& text,Preferences& p) {
    return lens_weather_preferences_decode(Text(text),To(p));
}
bool EncodePreferences(const Preferences& p,std::string& out) {
    const auto data=Borrow(p);
    return lens_weather_preferences_encode(&data,To(out));
}
LoadedPreferences PreferencesStore::Load(const std::string& path) const {
    LoadedPreferences loaded;
    const auto io=Port(files_);
    loaded.state=lens_weather_preferences_load(&io,Text(path),To(loaded.value));
    return loaded;
}
bool PreferencesStore::Save(const std::string& path,const Preferences& p) {
    const auto data=Borrow(p);
    const auto io=Port(files_);
    return lens_weather_preferences_save(&io,Text(path),&data);
}
}
