#pragma once
#include "platform/windows/music_provider_http.h"
#include "core/music/music_lyrics.h"

namespace lume::shell::ypm {
using Json=music::auth::Json;
// Catalog tracks carry a provider prefix, while the text route takes digits.
std::string_view CatalogId(std::string_view id) noexcept;
// Small, in-memory image for the exact matched recording. No redirect, file
// path, login or other image provider is accepted.
std::string RequestCover(const std::string& url,const music::auth::Cancelled& cancel,
                         const music::auth::Exchange& exchange=music::auth::SendHttp);
// NetEase text adapter for the currently playing song only.
Json RequestLyrics(const std::string& id,const music::auth::Cancelled& cancel,
                   const music::auth::Exchange& exchange=music::auth::SendHttp);
music::LocalLyricsResult Parse(const Json& data,double duration);
}
