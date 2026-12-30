// The desktop music widget uses Windows media sessions. The retired online
// player and its wallpaper/download pipeline are not part of this build.
#include "apps/shell/music_background_session.h"
namespace lume::shell {
struct MusicBackgroundSession::Impl {};
MusicBackgroundSession::MusicBackgroundSession(MusicBackgroundSessionOptions,settings::IFileStore&) {}
MusicBackgroundSession::~MusicBackgroundSession()=default;
bool MusicBackgroundSession::Restore(){return true;}
std::wstring MusicBackgroundSession::HandlePage(const ui::MusicBackgroundCommand&,HWND){return {};}
std::wstring MusicBackgroundSession::State()const{return {};}
std::wstring MusicBackgroundSession::MediaDirectory()const{return {};}
bool MusicBackgroundSession::HasWork()const noexcept{return false;}
std::vector<std::wstring> MusicBackgroundSession::Drain(){return {};}
std::optional<std::wstring> MusicBackgroundSession::DrainNotification(){return {};}
void MusicBackgroundSession::SetVisible(bool){}
void MusicBackgroundSession::CancelActive(){}
void MusicBackgroundSession::Shutdown(){}
}
