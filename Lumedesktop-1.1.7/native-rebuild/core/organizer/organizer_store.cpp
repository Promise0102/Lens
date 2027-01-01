#include "core/organizer/organizer_ffi.h"

namespace lume::organizer {
using namespace ffi;
bool Encode(const State& s,std::string& output){
    Args a;a.text=&output;return Run(Action::Encode,&s,nullptr,a).status==Change::Changed;
}
bool Decode(std::string_view raw,State& output,const TextKey& key){
    Args a{raw};a.key=&key;return Run(Action::Decode,nullptr,&output,a).status==Change::Changed;
}
LoadedState Store::Load(const std::string& path)const{
    Args a{path};a.key=&pathKey_;a.files=&files_;
    LoadedState result;
    result.state=Run(Action::Load,nullptr,&result.value,a).load;
    if(result.value.collections.empty())result.value=Defaults();
    return result;
}
bool Store::Save(const std::string& path,const State& s){
    Args a{path};a.key=&pathKey_;a.files=&files_;
    return Run(Action::Save,&s,nullptr,a).status==Change::Changed;
}
}
