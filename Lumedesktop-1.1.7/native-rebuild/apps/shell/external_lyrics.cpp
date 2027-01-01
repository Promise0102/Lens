#include "apps/shell/external_lyrics.h"
#include "apps/shell/island_playback.h"
#include "apps/shell/brim_lyrics.h"
#include "apps/shell/ypm_netease.h"
#include "platform/windows/music_online_provider.h"
#include "platform/windows/text_util.h"
#include "core/music/music_online_lyrics.h"
#include <windows.h>
#include <algorithm>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <array>
#include <mutex>
#include <optional>

namespace lume::shell {

namespace caption_cache {
using island_settings::Bytes;
struct Cache;
struct Plan {
    const char* status;
    std::size_t slot;
    bool changed,cancel,cancelCover,request,show,cover;
};
enum class Cover : unsigned {Wait,Use,Start};
extern "C" {
bool lens_island_metadata(const island_playback::Track&,Bytes,island_settings::Writer) noexcept;
Cache* lens_island_cache_new() noexcept;
void lens_island_cache_drop(Cache*) noexcept;
bool lens_island_cache_clear(Cache*) noexcept;
std::size_t lens_island_cache_current(const Cache*) noexcept;
std::size_t lens_island_cache_store(Cache*,ULONGLONG,bool,bool) noexcept;
Plan lens_island_cache_select(Cache*,Bytes,ULONGLONG,bool,bool,bool,bool) noexcept;
std::size_t lens_island_cache_begin(Cache*) noexcept;
Cover lens_island_album(bool,bool,bool,ULONGLONG) noexcept;
}
}

namespace {
// Rust borrows timing and blank markers only. The original UTF-8 line and
// word strings stay in the native vector until the presentation is built.
struct LineTime { double start,end; bool blank; };
struct LineSource {
    const void* data;
    std::size_t count;
    LineTime (*read)(const void*,std::size_t) noexcept;
};
struct CueTime { std::size_t index; double end; };
static_assert(sizeof(LineTime)==24&&sizeof(LineSource)==24&&sizeof(CueTime)==16);
extern "C" std::size_t lens_island_line_at(LineSource,double) noexcept;
extern "C" std::size_t lens_island_cue_times(LineSource,CueTime*) noexcept;
LineSource Times(const std::vector<music::LyricLine>& lines) noexcept {
    return {lines.data(),lines.size(),[](const void* data,std::size_t i) noexcept -> LineTime {
        const auto& line=static_cast<const music::LyricLine*>(data)[i];
        return {line.startTime,line.endTime,line.fullText.empty()};
    }};
}
}
std::wstring LyricLineAt(const std::vector<music::LyricLine>& lines,double position) {
    const auto index=lens_island_line_at(Times(lines),position);
    return index<lines.size()?text::Wide(lines[index].fullText):std::wstring{};
}

dynamic_island::LyricCues LyricCuesOf(const std::vector<music::LyricLine>& lines) {
    std::vector<CueTime> times(lines.size());
    const auto count=lens_island_cue_times(Times(lines),times.data());
    if(!count)return nullptr;
    auto cues=std::make_shared<std::vector<dynamic_island::LyricCue>>();
    cues->reserve(count);
    for(std::size_t i=0;i<count;++i) {
        const auto& line=lines[times[i].index];
        dynamic_island::LyricCue cue{line.startTime,times[i].end,text::Wide(line.fullText)};
        cue.words.reserve(line.words.size());
        for(const auto& word:line.words)
            cue.words.push_back({word.startTime,word.endTime,text::Wide(word.text)});
        cues->push_back(std::move(cue));
    }
    return cues;
}

namespace {
using music::auth::Json;
using music::auth::Provider;

using island_settings::Bytes;
using island_settings::Borrow;
using dynamic_island::ffi::Text;
using dynamic_island::ffi::View;
struct Request { std::string key; std::wstring title, artist; double duration = 0; std::uint64_t generation = 0; std::string songId{}; };
struct Candidate { std::string id; double length = 0, score = 0; std::string artwork; };
struct CatalogRow {Bytes id,title,artist; double length;};
struct Pick {std::size_t index; double score;};
struct Step {double duration;bool keepIfEmpty,retryIfEmpty;};
static_assert(sizeof(CatalogRow)==56&&sizeof(Pick)==16&&sizeof(Step)==16);
extern "C" {
void lens_island_catalog_text(Text,bool,island_settings::Writer) noexcept;
Pick lens_island_catalog_match(Text,Text,double,Bytes,const CatalogRow*,std::size_t) noexcept;
Step lens_island_catalog_step(double,double,bool,bool) noexcept;
}
std::wstring CatalogText(std::wstring_view value,bool search){
    std::string result;
    lens_island_catalog_text(View(value),search,island_settings::Write(result));
    return text::Wide(result);
}
[[maybe_unused]] std::wstring Normal(std::wstring_view value){return CatalogText(value,false);}
std::wstring SearchArtists(std::wstring_view value){return CatalogText(value,true);}

// Only lend fields required for scoring. The JSON and artwork stay on this worker.
std::optional<Candidate> Match(const Json& page,const Request& request,std::string_view skip={}){
    const auto tracks=page.find("tracks");
    if(tracks==page.end()||!tracks->is_array())return {};
    std::vector<CatalogRow> rows;
    rows.reserve(tracks->size());
    for(const auto& item:*tracks){
        const auto field=[&](const char* key)->Bytes{
            const auto it=item.find(key);
            return it!=item.end()&&it->is_string()?Borrow(it->get_ref<const std::string&>()):Bytes{};
        };
        const auto d=item.find("duration");
        rows.push_back({field("id"),field("title"),field("artist"),
            d==item.end()?0.0:d->is_number()?d->get<double>():-1.0});
    }
    const auto pick=lens_island_catalog_match(View(request.title),View(request.artist),
        request.duration,Borrow(skip),rows.data(),rows.size());
    if(pick.index>=rows.size())return {};
    const auto& item=(*tracks)[pick.index];
    const auto art=item.find("artwork");
    return Candidate{item.at("id").get<std::string>(),rows[pick.index].length,pick.score,
        art!=item.end()&&art->is_string()?art->get<std::string>():std::string{}};
}

// Production and the isolated transport test share all request construction.
// The injected exchange is the only boundary between catalog code and I/O.
std::vector<music::LyricLine> LookupText(const Request& request,const music::auth::Cancelled& cancelled,
                                         const music::auth::Exchange& exchange,Candidate* selected=nullptr){
    if(!exchange||cancelled()||(request.artist.empty()&&request.duration<=1))return {};
    const auto query=text::Utf8(request.artist.empty()?request.title:request.title+L" "+SearchArtists(request.artist));
    if(query.empty()||query.size()>512)return {};
    const auto page=music::online::Execute(Provider::Netease,"search",{{"query",query},{"limit",10}},nullptr,cancelled,exchange);
    auto match = Match(page, request);
    for(bool second=false;match;second=true){
        if(cancelled())return {};
        const auto payload=ypm::RequestLyrics(match->id,cancelled,exchange);
        if(cancelled())return {};
        const auto step=lens_island_catalog_step(request.duration,match->length,second,
            payload.contains("pureMusic")&&payload["pureMusic"]==true);
        auto lines=ypm::Parse(payload,step.duration).lines;
        if(selected&&(step.keepIfEmpty||!lines.empty()))*selected=*match;
        if(!lines.empty())return lines;
        if(!step.retryIfEmpty)break;
        match=Match(page,request,ypm::CatalogId(match->id));
        if(!match||match->length<=1)break;
    }
    return {};
}
}  // namespace

struct ExternalLyrics::Impl {
    std::mutex mutex;
    std::condition_variable wake;
    std::atomic<bool> stop{false};
    bool done = false;
    std::optional<Request> pending;
    std::atomic<std::uint64_t> generation{0};
    // Results by track, oldest first out. A network failure retries after a minute.
    struct Entry {
        dynamic_island::LyricCues cues;
        bool failed=false;
        ULONGLONG at=0;
        double duration=0;
        std::string thumbnail,artwork;
    };
    std::array<Entry,12> cache;
    std::unique_ptr<caption_cache::Cache,decltype(&caption_cache::lens_island_cache_drop)> lookup{
        caption_cache::lens_island_cache_new(),caption_cache::lens_island_cache_drop};
    Entry* Current(){
        const auto slot=lens_island_cache_current(lookup.get());
        return slot<cache.size()?&cache[slot]:nullptr;
    }
    std::atomic<std::uint64_t> coverGeneration{0};
    bool coverBusy=false;
    struct CoverJob {
        std::shared_ptr<Impl> owner;
        std::string url;
        std::uint64_t token;
    };
    static void CALLBACK ReadCover(PTP_CALLBACK_INSTANCE,void* raw) noexcept{
        std::unique_ptr<CoverJob> job(static_cast<CoverJob*>(raw));
        const auto& state=job->owner;
        const auto cancelled=[&]{return state->stop||state->coverGeneration.load()!=job->token;};
        std::string data;
        try{if(!cancelled())data=ypm::RequestCover(job->url,cancelled);}catch(...){}
        std::lock_guard guard(state->mutex);
        state->coverBusy=false;
        if(cancelled())return;
        auto* entry=state->Current();
        if(!entry||entry->thumbnail!=job->url)return;
        entry->artwork=std::move(data);
        entry->thumbnail.clear(); // No polling loop on missing artwork.
    }
    // Called with mutex held after the lyric result has already been published.
    // One bounded, optional pool job cannot delay text for a later selection.
    void QueueCover(const std::shared_ptr<Impl>& owner,const std::string& url){
        if(coverBusy||url.empty())return;
        auto job=std::make_unique<CoverJob>(CoverJob{owner,url,++coverGeneration});
        if(TrySubmitThreadpoolCallback(ReadCover,job.get(),nullptr)){
            coverBusy=true;
            job.release();
        }
    }

    // Independent from text, including on pause, local LRC and instrumentals.
    struct Album {
        std::string key,art;
        std::atomic<bool> cancelled{false},done{false};
        ULONGLONG completed=0;
    };
    std::shared_ptr<Album> album;

    std::vector<music::LyricLine> Find(const Request& request,Candidate& selected) {
        const auto cancelled = [this, g = request.generation] { return stop || generation.load() != g; };
        if(cancelled())return {};
        const auto lyrics=platform::windows::InvokeBrim({{"op","lookup"},{"songId",request.songId},
            {"title",text::Utf8(request.title)},{"artist",text::Utf8(request.artist)},{"durationMs",request.duration*1000.}});
        if(cancelled()||lyrics.value("instrumental",false))return {};
        auto lines=BrimLines(lyrics,request.duration);
        if(!lines.empty())return lines;
        return LookupText(request,cancelled,music::auth::SendHttp,&selected);
    }
    void Run() {
        for (;;) {
            Request request;
            {
                std::unique_lock lock(mutex);
                wake.wait(lock, [this] { return stop || pending; });
                if (stop) return;
                request = std::move(*pending);
                pending.reset();
            }
            Entry entry;
            Candidate selected;
            try { entry.cues = LyricCuesOf(Find(request,selected)); }
            catch (...) { entry.failed = true; }
            entry.duration=selected.length;
            entry.thumbnail=std::move(selected.artwork);
            // A lookup cut short by a newer track is not a result.
            // A valid no-match is cached separately from a connection failure.
            entry.at = GetTickCount64();
            std::lock_guard lock(mutex);
            if (stop) return;
            if(generation.load()!=request.generation)continue;
            cache[lens_island_cache_store(lookup.get(),entry.at,entry.failed,bool(entry.cues))]=std::move(entry);
        }
    }
};

ExternalLyrics::ExternalLyrics() : impl_(std::make_shared<Impl>()) {}
ExternalLyrics::~ExternalLyrics() {
    if(impl_->album)impl_->album->cancelled=true;
    if (!worker_.joinable()) return;
    std::unique_lock lock(impl_->mutex);
    impl_->stop = true;
    ++impl_->generation;
    impl_->wake.notify_all();
    // A lookup blocked on the network must not stall exit; the worker owns its state.
    const bool finished = impl_->wake.wait_for(lock, std::chrono::milliseconds(1500), [this] { return impl_->done; });
    lock.unlock();
    if (finished) worker_.join();
    else worker_.detach();
}

void ExternalLyrics::ApplyCover(dynamic_island::Media& media) {
    auto& album=impl_->album; // Only the UI thread swaps this pointer.
    if(!media.available||!media.artwork.empty()||ypm::CatalogId(media.neteaseSongId).empty())return;
    const auto key=media.neteaseSongId+"\n"+media.neteaseCover;
    // Only inspect worker-owned payloads after observing completion.
    const bool same=album&&album->key==key,done=same&&album->done;
    const auto plan=caption_cache::lens_island_album(same,done,done&&!album->art.empty(),done?GetTickCount64()-album->completed:0);
    if(plan==caption_cache::Cover::Wait)return;
    if(plan==caption_cache::Cover::Use){media.artwork=album->art;return;}
    if(album)album->cancelled=true;
    album=std::make_shared<Impl::Album>();album->key=key;
    try{
        std::thread([job=album,url=media.neteaseCover,id=media.neteaseSongId]{
            try{
                const auto cancelled=[&]{return job->cancelled.load();};
                if(!url.empty())job->art=ypm::RequestCover(url,cancelled);
                if(!cancelled()&&job->art.empty()){
                    const auto detail=platform::windows::InvokeBrim({{"op","cover"},{"songId",id}});
                    const auto alt=detail.value("artwork","");
                    if(!alt.empty()&&alt!=url&&!cancelled())job->art=ypm::RequestCover(alt,cancelled);
                }
            }catch(...){}
            job->completed=GetTickCount64();
            job->done=true;
        }).detach();
    }catch(...){album.reset();}
}

void ExternalLyrics::Clear(bool keepCover) {
    auto& s = *impl_;
    if(!keepCover&&s.album){s.album->cancelled=true;s.album.reset();}
    std::lock_guard lock(s.mutex);
    if(lens_island_cache_clear(s.lookup.get())){++s.generation;++s.coverGeneration;}
    s.pending.reset();
}

dynamic_island::LyricCues ExternalLyrics::Matched() const{
    std::lock_guard guard(impl_->mutex);
    const auto* entry=impl_->Current();
    return entry?entry->cues:nullptr;
}
double ExternalLyrics::Duration() const{
    std::lock_guard guard(impl_->mutex);
    const auto* entry=impl_->Current();
    return entry?entry->duration:0;
}
const char* ExternalLyrics::Apply(dynamic_island::Media& media) {
    auto& s = *impl_;
    const auto now = GetTickCount64();
    media.lyrics.reset();
    std::string key;
    if(!caption_cache::lens_island_metadata(island_playback::Read(media),
        island_settings::Borrow(media.neteaseSongId),island_settings::Write(key))){
        Clear();return "waiting";
    }
    std::lock_guard guard(s.mutex);
    const auto plan=lens_island_cache_select(s.lookup.get(),island_settings::Borrow(key),now,media.playing,
        media.positionKnown,!media.artwork.empty(),s.coverBusy);
    if(plan.changed){++s.generation;++s.coverGeneration;s.pending.reset();}
    if(plan.cancelCover)++s.coverGeneration;
    if(plan.slot<s.cache.size()){
        const auto& entry=s.cache[plan.slot];
        if(plan.cover){
            if(!entry.artwork.empty())media.artwork=entry.artwork;
            else if(media.playing)s.QueueCover(impl_,entry.thumbnail);
        }
        if(plan.show)media.lyrics=entry.cues;
    }else if(plan.request){
        if (!worker_.joinable()) {
            try {
                worker_ = std::thread([state = impl_] {
                    state->Run();
                    std::lock_guard finished(state->mutex);
                    state->done = true;
                    state->wake.notify_all();
                });
            } catch (...) { return "offline"; }
        }
        const auto evicted=lens_island_cache_begin(s.lookup.get());
        if(evicted<s.cache.size())s.cache[evicted]={};
        s.pending=Request{key,media.title,media.artist,media.duration,++s.generation,media.neteaseSongId};
        s.wake.notify_all();
    }else if(plan.cancel){
        ++s.generation;
        s.pending.reset();
    }
    return plan.status;
}

}  // namespace lume::shell
