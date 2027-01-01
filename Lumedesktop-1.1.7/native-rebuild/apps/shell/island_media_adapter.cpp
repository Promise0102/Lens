#include "apps/shell/island_media_adapter.h"
#include "apps/shell/island_settings_ffi.h"
#include "platform/windows/text_util.h"
#include <utility>

namespace lume::shell {
namespace {
using namespace island_settings;
struct Projection {
    std::array<float,16> peaks;
    float energy;
    bool project,available,read;
};
static_assert(sizeof(Projection)==72 && music::kMusicAnalysisBins==32 && static_cast<int>(music::PlaybackStatus::Error)==4);
extern "C" Projection lens_island_project_media(bool,music::PlaybackStatus,bool,double,const double*) noexcept;
extern "C" bool lens_island_cue_key(Bytes,std::size_t,Bytes,Bytes,Writer) noexcept;
}
IslandMediaAdapter::IslandMediaAdapter(ResolveArtwork artwork, ReadLyrics lyrics, ConvertLyrics convert)
    : resolveArtwork_(std::move(artwork)), readLyrics_(std::move(lyrics)), convertLyrics_(std::move(convert)) {}

dynamic_island::Media IslandMediaAdapter::Project(const music::MusicSnapshot& snapshot, bool lyricsEnabled) {
    dynamic_island::Media media;
    const auto plan=lens_island_project_media(snapshot.current.has_value(),snapshot.status,lyricsEnabled,
        snapshot.analysis.energy,snapshot.analysis.bins.data());
    if (!plan.project) return media;
    media.session = snapshot.session; media.id = snapshot.current->id;
    media.artwork = resolveArtwork_(*snapshot.current);
    media.title = text::Wide(snapshot.current->title); media.artist = text::Wide(snapshot.current->artist);
    media.available = plan.available;
    media.playing = snapshot.playing; media.position = snapshot.position;
    media.duration = snapshot.current->duration;
    media.energy = plan.energy;
    media.spectrum = plan.peaks;
    if (plan.read) {
        const auto lines = readLyrics_();
        const auto first=lines.empty()?Bytes{}:Borrow(lines.front().fullText);
        if(lens_island_cue_key(Borrow(media.id),lines.size(),first,Borrow(lyricsKey_),Write(lyricsKey_)))
            lyrics_=convertLyrics_(lines);
        media.lyrics = lyrics_;
    }
    return media;
}
}
