#include "core/organizer/organizer_ffi.h"

namespace lume::organizer {
using namespace ffi;
State DesktopDefaults(){State s;Run(Action::Desktop,nullptr,&s);return s;}
bool EnsureDesktopCollections(State& s){return Update(Action::Ensure,s).status==Change::Changed;}
bool RestoreDesktopCollections(State& s){return Update(Action::Restore,s).status==Change::Changed;}
DesktopSync SyncDesktop(State& s,const DesktopSnapshot& snapshot,const TextKey& key,const std::string& id){
    Args a{id};a.snapshot=&snapshot;a.key=&key;
    const auto result=Update(Action::Scan,s,a);
    return {result.status==Change::Changed,result.limited};
}
}
