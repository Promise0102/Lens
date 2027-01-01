#include "apps/shell/island_tools_preferences.h"
#include "apps/shell/island_settings_ffi.h"

namespace lume::shell {
namespace {
using namespace island_settings;
constexpr std::size_t MaxFileBytes=1024;
static_assert(sizeof(IslandToolsSettings)==8);
extern "C" {
bool lens_island_tools_read(Bytes,IslandToolsSettings*) noexcept;
bool lens_island_tools_write(const IslandToolsSettings*,Writer) noexcept;
}
}
IslandToolsPreferences::IslandToolsPreferences(settings::IFileStore& files,const std::string& islandPath)
    :files_(files),path_(islandPath.empty()?std::string{}:islandPath+".tools-settings"){Load();}
void IslandToolsPreferences::Load(){
    if(path_.empty()||!files_.Exists(path_))return;
    std::string data;
    if(!files_.ReadBounded(path_,MaxFileBytes,data)||!lens_island_tools_read(Borrow(data),&preferences_))error_="load";
}
bool IslandToolsPreferences::Commit(const IslandToolsSettings& next){
    std::string data;
    if(!lens_island_tools_write(&next,Write(data))){error_="invalid";return false;}
    if(!Replace(files_,path_,data,MaxFileBytes)){error_="save";return false;}
    preferences_=next;error_.clear();return true;
}
}
