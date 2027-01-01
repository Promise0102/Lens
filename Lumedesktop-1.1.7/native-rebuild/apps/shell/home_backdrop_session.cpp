#include "apps/shell/home_backdrop_session.h"

extern "C" {
LensBackdrop* lens_backdrop_new(const char* path);
void lens_backdrop_free(LensBackdrop*);
void lens_backdrop_restore(LensBackdrop*);
const char* lens_backdrop_state(const LensBackdrop*);
const char* lens_backdrop_material(const LensBackdrop*);
bool lens_backdrop_receive(LensBackdrop*,const wchar_t* raw,std::size_t length);
}

namespace lume::shell {
HomeBackdropSession::HomeBackdropSession(const std::string& file):host_(lens_backdrop_new(file.c_str())){}
HomeBackdropSession::~HomeBackdropSession(){lens_backdrop_free(host_);}
void HomeBackdropSession::Restore(){lens_backdrop_restore(host_);}
std::string_view HomeBackdropSession::VisibleMaterial()const{return lens_backdrop_material(host_);}
std::wstring HomeBackdropSession::State()const{
    // The protocol only emits ASCII digits, material identifiers and status codes.
    const std::string_view wire=lens_backdrop_state(host_);
    return {wire.begin(),wire.end()};
}
std::optional<std::wstring> HomeBackdropSession::HandleMessage(std::wstring_view raw){
    if(!lens_backdrop_receive(host_,raw.data(),raw.size()))return {};
    return State();
}
} // namespace lume::shell
